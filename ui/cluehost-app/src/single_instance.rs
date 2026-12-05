//! Single instance of the app: a named mutex and an event to ask for "show yourself".
//!
//! The first instance creates the mutex `<name>` and waits on the event `<name>.Show`.
//! Later ones see that the mutex already exists, fire the event and exit.

use std::ptr;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE,
};

/// Name of the app's mutex; the event is `<APP_MUTEX>.Show`.
pub const APP_MUTEX: &str = "Local\\ClueHost.App";

/// Single-instance name for a pipe. The default pipe uses [`APP_MUTEX`]; an alternate
/// pipe (`CLUEHOST_PIPE`, the fake test server) is another host, so its app is another
/// instance and doesn't hand off to the one already running against the real host.
pub fn instance_name(pipe: Option<&str>) -> String {
    match pipe {
        None => APP_MUTEX.to_owned(),
        // `\` isn't allowed in the name after `Local\`.
        Some(p) => format!("{APP_MUTEX}.{}", p.replace('\\', "_")),
    }
}

pub enum Instance {
    Primary(ShowSignal),
    Secondary,
}

/// Held by the main instance while it lives: the mutex and the "show yourself" event.
pub struct ShowSignal {
    mutex: OwnedHandle,
    event: OwnedHandle,
}

impl ShowSignal {
    /// Blocks until another instance asks to show the window. Can be called in a loop.
    pub fn wait_blocking(&self) {
        if self.event.0.is_null() {
            // Without an event nobody can notify us: never return (and don't spin idle).
            loop {
                std::thread::park();
            }
        }
        // SAFETY: the event handle is valid while `self` lives.
        unsafe { WaitForSingleObject(self.event.0, INFINITE) };
    }
}

impl std::fmt::Debug for ShowSignal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShowSignal")
            .field("mutex", &self.mutex.0)
            .finish_non_exhaustive()
    }
}

struct OwnedHandle(HANDLE);

// SAFETY: Win32 kernel handles can be used from any thread.
unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the handle is ours.
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Takes the single instance `name` (for example [`APP_MUTEX`]). If another one exists, asks
/// it to show itself and returns `Secondary`. If Windows won't create the objects, returns
/// `Primary` anyway: better to start without a single instance than not to start.
pub fn acquire(name: &str) -> Instance {
    let event_name = wide(&format!("{name}.Show"));
    let mutex_name = wide(name);
    // The event is created before the mutex: that way the second instance never finds the
    // mutex without its event. Auto-reset: each SetEvent wakes a single wait.
    // SAFETY: NUL-terminated names; default security attributes.
    let event = unsafe { CreateEventW(ptr::null(), 0, 0, event_name.as_ptr()) };
    let event = OwnedHandle(event);
    // SAFETY: same as above; we don't take initial ownership of the mutex.
    let mutex = unsafe { CreateMutexW(ptr::null(), 0, mutex_name.as_ptr()) };
    // GetLastError right after CreateMutexW.
    let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let mutex = OwnedHandle(mutex);
    if !mutex.0.is_null() && already {
        if !event.0.is_null() {
            // SAFETY: valid handle.
            unsafe { SetEvent(event.0) };
        }
        return Instance::Secondary;
    }
    Instance::Primary(ShowSignal { mutex, event })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn alternate_pipe_is_its_own_instance() {
        assert_eq!(instance_name(None), APP_MUTEX);
        let alt = instance_name(Some(r"\\.\pipe\ClueHost.Test"));
        assert_eq!(alt, r"Local\ClueHost.App.__._pipe_ClueHost.Test");
        assert!(!alt[r"Local\".len()..].contains('\\'));
        assert_ne!(instance_name(Some("ClueHost.Test")), APP_MUTEX);
    }

    #[test]
    fn second_instance_signals_first() {
        let name = format!("Local\\ClueHost.App.Test.{}", std::process::id());
        let Instance::Primary(signal) = acquire(&name) else {
            panic!("first acquire must be Primary");
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            signal.wait_blocking();
            tx.send(()).unwrap();
        });
        assert!(matches!(acquire(&name), Instance::Secondary));
        rx.recv_timeout(Duration::from_secs(1))
            .expect("Primary's ShowSignal must fire after the Secondary acquire");
    }
}
