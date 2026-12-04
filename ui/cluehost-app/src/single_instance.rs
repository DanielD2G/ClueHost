//! Instancia única de la app: un mutex con nombre y un evento para pedir "mostrate".
//!
//! La primera instancia crea el mutex `<name>` y espera el evento `<name>.Show`.
//! Las siguientes ven que el mutex ya existe, disparan el evento y salen.

use std::ptr;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE,
};

/// Nombre del mutex de la app; el evento es `<APP_MUTEX>.Show`.
pub const APP_MUTEX: &str = "Local\\ClueHost.App";

/// Nombre de instancia única para un pipe. El pipe por defecto usa [`APP_MUTEX`]; un pipe
/// alternativo (`CLUEHOST_PIPE`, servidor falso de pruebas) es otro host, así que su app
/// es otra instancia y no le pasa la posta a la que ya corre contra el host real.
pub fn instance_name(pipe: Option<&str>) -> String {
    match pipe {
        None => APP_MUTEX.to_owned(),
        // `\` no vale en el nombre después de `Local\`.
        Some(p) => format!("{APP_MUTEX}.{}", p.replace('\\', "_")),
    }
}

pub enum Instance {
    Primary(ShowSignal),
    Secondary,
}

/// Lo tiene la instancia principal mientras viva: el mutex y el evento "mostrate".
pub struct ShowSignal {
    mutex: OwnedHandle,
    event: OwnedHandle,
}

impl ShowSignal {
    /// Bloquea hasta que otra instancia pida mostrar la ventana. Se puede llamar en bucle.
    pub fn wait_blocking(&self) {
        if self.event.0.is_null() {
            // Sin evento nadie puede avisarnos: no volver nunca (y no girar en vacío).
            loop {
                std::thread::park();
            }
        }
        // SAFETY: el handle del evento es válido mientras viva `self`.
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

// SAFETY: los handles de kernel de Win32 se pueden usar desde cualquier hilo.
unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: el handle es nuestro.
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Toma la instancia única `name` (por ejemplo [`APP_MUTEX`]). Si ya hay otra, le pide que
/// se muestre y devuelve `Secondary`. Si Windows no deja crear los objetos, devuelve
/// `Primary` igual: mejor arrancar sin instancia única que no arrancar.
pub fn acquire(name: &str) -> Instance {
    let event_name = wide(&format!("{name}.Show"));
    let mutex_name = wide(name);
    // El evento se crea antes que el mutex: así la segunda instancia nunca encuentra el
    // mutex sin su evento. Auto-reset: cada SetEvent despierta una sola espera.
    // SAFETY: nombres terminados en NUL; atributos de seguridad por defecto.
    let event = unsafe { CreateEventW(ptr::null(), 0, 0, event_name.as_ptr()) };
    let event = OwnedHandle(event);
    // SAFETY: igual que arriba; no tomamos posesión inicial del mutex.
    let mutex = unsafe { CreateMutexW(ptr::null(), 0, mutex_name.as_ptr()) };
    // GetLastError inmediatamente después de CreateMutexW.
    let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let mutex = OwnedHandle(mutex);
    if !mutex.0.is_null() && already {
        if !event.0.is_null() {
            // SAFETY: handle válido.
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
