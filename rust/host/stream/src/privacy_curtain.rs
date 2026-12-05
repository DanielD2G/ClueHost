//! Host runtime coordinator for physical monitor privacy curtains.
//!
//! Bridges the pure state machine (`butterpollo_session::privacy_curtain::CurtainState`),
//! WIC poster image decoding (`butterpollo_win_graphics::image::decode_bgra`), and Win32
//! `WDA_EXCLUDEFROMCAPTURE` curtain windows (`butterpollo_win_display::privacy_curtain`).
//!
//! Lock discipline: never drop [`CurtainHandle`] while holding the internal mutex, because
//! `CurtainHandle::drop` joins the curtain thread whose emergency-dismiss callback also
//! locks the mutex.

use butterpollo_config::config::{Config, PrivacyCurtainMode};
use butterpollo_session::privacy_curtain::{
    CurtainState, DesiredCurtain, Journal, MAX_IMAGE_DIMENSION, validate_image_file,
};
use butterpollo_win_display::privacy_curtain::{CurtainHandle, CurtainSpec, PosterBitmap};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

/// Live snapshot reported to the Web Console and Native API.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CurtainSnapshot {
    pub mode: PrivacyCurtainMode,
    pub active: bool,
    pub emergency_dismissed: bool,
    pub can_toggle: bool,
    pub monitors_covered: u32,
}

type Key = (PrivacyCurtainMode, Option<String>, Option<String>);

trait Backend: Send + Sync {
    fn raise(
        &self,
        desired: &DesiredCurtain,
        on_emergency: Arc<dyn Fn() + Send + Sync>,
    ) -> anyhow::Result<ActiveCurtain>;
}

enum ActiveCurtain {
    Win32(CurtainHandle),
    #[cfg(test)]
    Fake(u32),
}

impl ActiveCurtain {
    fn monitors_covered(&self) -> u32 {
        match self {
            Self::Win32(h) => h.monitors_covered(),
            #[cfg(test)]
            Self::Fake(n) => *n,
        }
    }
}

struct Win32Backend;

impl Backend for Win32Backend {
    fn raise(
        &self,
        desired: &DesiredCurtain,
        on_emergency: Arc<dyn Fn() + Send + Sync>,
    ) -> anyhow::Result<ActiveCurtain> {
        let poster = if desired.mode == PrivacyCurtainMode::Poster {
            load_poster(desired.image_path.as_deref())
        } else {
            None
        };
        let handle = CurtainHandle::show(
            CurtainSpec {
                mode: desired.mode,
                captured_output: desired.captured_output.clone(),
                poster,
            },
            move || on_emergency(),
        )?;
        Ok(ActiveCurtain::Win32(handle))
    }
}

fn load_poster(raw: Option<&str>) -> Option<PosterBitmap> {
    let raw = raw?;
    let path = match validate_image_file(raw) {
        Ok(Some(path)) => path,
        Ok(None) => return None,
        Err(error) => {
            tracing::warn!(%error, "privacy poster image rejected; falling back to built-in dark poster");
            return None;
        }
    };
    match butterpollo_win_graphics::image::decode_bgra(&path, MAX_IMAGE_DIMENSION) {
        Ok((width, height, bgra)) => Some(PosterBitmap {
            width,
            height,
            bgra,
        }),
        Err(error) => {
            tracing::warn!(
                %error,
                path = %path.display(),
                "privacy poster image could not be decoded; falling back to built-in dark poster"
            );
            None
        }
    }
}

struct Inner {
    state: CurtainState,
    active_key: Option<Key>,
    handle: Option<ActiveCurtain>,
}

/// Host-owned coordinator for physical monitor privacy curtains across concurrent streams.
pub struct PrivacyCurtain {
    inner: Arc<Mutex<Inner>>,
    backend: Arc<dyn Backend>,
}

impl Default for PrivacyCurtain {
    fn default() -> Self {
        Self::with_backend(Arc::new(Win32Backend))
    }
}

impl PrivacyCurtain {
    fn with_backend(backend: Arc<dyn Backend>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                state: CurtainState::default(),
                active_key: None,
                handle: None,
            })),
            backend,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Startup crash recovery: clear any stale journal left by an earlier crashed host process.
    /// Windows already destroyed the dead process's curtain HWNDs immediately upon exit.
    pub fn recover_on_startup(profile_dir: &Path) {
        if let Some(journal) = Journal::read(profile_dir) {
            tracing::info!(
                mode = ?journal.mode,
                sessions = journal.active_sessions,
                "cleared stale privacy curtain journal after previous host exit"
            );
            let _ = Journal::clear(profile_dir);
        }
    }

    /// Register a stream with the privacy curtain coordinator and return an RAII guard that
    /// removes the stream and tears down the curtain automatically when dropped.
    pub fn begin_stream(
        &self,
        session_id: String,
        config: &Config,
        captured_output: Option<String>,
        profile_dir: &Path,
    ) -> StreamCurtainGuard {
        let mode = config.privacy_curtain_mode();
        let image_path = config.get("privacy_curtain_image", "").to_owned();
        let desired = {
            let mut inner = self.lock();
            inner
                .state
                .begin_stream(session_id.clone(), mode, image_path, captured_output)
        };
        self.apply_desired(&desired, profile_dir);
        StreamCurtainGuard {
            coordinator: self.clone_handle(),
            session_id,
            profile_dir: profile_dir.to_path_buf(),
        }
    }

    /// Live mode toggle (`off` / `blank` / `poster`) for active streams.
    pub fn set_mode(&self, mode: PrivacyCurtainMode, profile_dir: &Path) -> CurtainSnapshot {
        let desired = {
            let mut inner = self.lock();
            inner.state.set_override(mode)
        };
        self.apply_desired(&desired, profile_dir);
        self.snapshot(true)
    }

    /// Fail-safe emergency dismiss (`Ctrl+Alt+Esc`, display restore hotkey, or console button).
    pub fn emergency_dismiss(&self, profile_dir: &Path) {
        let (was_active, old_handle) = {
            let mut inner = self.lock();
            let (was_active, _) = inner.state.emergency_dismiss();
            inner.active_key = None;
            (was_active, inner.handle.take())
        };
        drop(old_handle);
        let _ = Journal::clear(profile_dir);
        if was_active {
            tracing::info!("physical monitor privacy curtain dismissed");
        }
    }

    /// Current status snapshot for Web Console or Native API.
    pub fn snapshot(&self, can_toggle: bool) -> CurtainSnapshot {
        let inner = self.lock();
        let desired = inner.state.desired();
        let raw_covered = inner
            .handle
            .as_ref()
            .map_or(0, ActiveCurtain::monitors_covered);
        let active = desired.active && raw_covered > 0;
        let monitors_covered = if active { raw_covered } else { 0 };
        CurtainSnapshot {
            mode: if desired.active {
                desired.mode
            } else {
                PrivacyCurtainMode::Off
            },
            active,
            emergency_dismissed: desired.emergency_dismissed,
            can_toggle: can_toggle && inner.state.active_session_count() > 0,
            monitors_covered,
        }
    }

    fn end_stream(&self, session_id: &str, profile_dir: &Path) {
        let desired = {
            let mut inner = self.lock();
            inner.state.end_stream(session_id)
        };
        self.apply_desired(&desired, profile_dir);
    }

    fn clone_handle(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            backend: Arc::clone(&self.backend),
        }
    }

    fn apply_desired(&self, desired: &DesiredCurtain, profile_dir: &Path) {
        if !desired.active {
            let old = {
                let mut inner = self.lock();
                inner.active_key = None;
                inner.handle.take()
            };
            drop(old);
            let _ = Journal::clear(profile_dir);
            return;
        }

        let key: Key = (
            desired.mode,
            desired.image_path.clone(),
            desired.captured_output.clone(),
        );
        let old = {
            let mut inner = self.lock();
            if inner.active_key.as_ref() == Some(&key) && inner.handle.is_some() {
                return;
            }
            inner.active_key = None;
            inner.handle.take()
        };
        // Drop previous window handle outside the lock before spawning the replacement.
        drop(old);

        let inner_weak = Arc::downgrade(&self.inner);
        let dismiss_dir = profile_dir.to_path_buf();
        let on_emergency: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if let Some(inner_arc) = inner_weak.upgrade() {
                let mut inner = inner_arc.lock().unwrap_or_else(PoisonError::into_inner);
                let _ = inner.state.emergency_dismiss();
                inner.active_key = None;
                // Do not take/drop handle here — we are executing on the curtain thread itself.
            }
            let _ = Journal::clear(&dismiss_dir);
        });

        match self.backend.raise(desired, on_emergency) {
            Ok(handle) => {
                let covered = handle.monitors_covered();
                let mut installed = false;
                let discard = {
                    let mut inner = self.lock();
                    // Re-check state in case stream ended or emergency-dismissed while raising.
                    let latest = inner.state.desired();
                    if latest.active && latest.mode == desired.mode && covered > 0 {
                        let count = inner.state.active_session_count();
                        inner.active_key = Some(key);
                        inner.handle = Some(handle);
                        installed = true;
                        let now_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(0, |d| d.as_millis() as u64);
                        let _ = Journal {
                            mode: latest.mode,
                            active_sessions: count,
                            updated_at_ms: now_ms,
                        }
                        .write(profile_dir);
                        None
                    } else {
                        Some(handle)
                    }
                };
                drop(discard);
                if installed {
                    tracing::info!(
                        mode = ?desired.mode,
                        monitors_covered = covered,
                        "physical monitor privacy curtain active"
                    );
                }
            }
            Err(error) => {
                tracing::warn!(%error, "could not raise physical monitor privacy curtain");
                let _ = Journal::clear(profile_dir);
            }
        }
    }
}

/// RAII stream lease for the physical monitor privacy curtain.
pub struct StreamCurtainGuard {
    coordinator: PrivacyCurtain,
    session_id: String,
    profile_dir: PathBuf,
}

impl Drop for StreamCurtainGuard {
    fn drop(&mut self) {
        self.coordinator
            .end_stream(&self.session_id, &self.profile_dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FakeBackend {
        raises: AtomicUsize,
        monitors: u32,
        last_emergency: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    }

    impl Backend for FakeBackend {
        fn raise(
            &self,
            _desired: &DesiredCurtain,
            on_emergency: Arc<dyn Fn() + Send + Sync>,
        ) -> anyhow::Result<ActiveCurtain> {
            self.raises.fetch_add(1, Ordering::SeqCst);
            *self.last_emergency.lock().unwrap() = Some(on_emergency);
            Ok(ActiveCurtain::Fake(self.monitors))
        }
    }

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "rubylight-privacy-curtain-{tag}-{}-{}",
                std::process::id(),
                uuid::Uuid::new_v4()
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn guard_raises_curtain_writes_journal_and_tears_down_on_drop() {
        let dir = TempDir::new("guard");
        let backend = Arc::new(FakeBackend {
            raises: AtomicUsize::new(0),
            monitors: 2,
            last_emergency: Mutex::new(None),
        });
        let curtain = PrivacyCurtain::with_backend(backend.clone());
        let config = Config::parse("privacy_curtain_mode = blank\n").unwrap();

        {
            let _guard = curtain.begin_stream("s1".into(), &config, None, dir.path());
            let snap = curtain.snapshot(true);
            assert!(snap.active);
            assert_eq!(snap.mode, PrivacyCurtainMode::Blank);
            assert_eq!(snap.monitors_covered, 2);
            assert!(Journal::read(dir.path()).is_some());
        }

        // Guard dropped -> torn down and journal cleared.
        let snap = curtain.snapshot(true);
        assert!(!snap.active);
        assert_eq!(snap.mode, PrivacyCurtainMode::Off);
        assert_eq!(snap.monitors_covered, 0);
        assert!(Journal::read(dir.path()).is_none());
        assert_eq!(backend.raises.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn emergency_dismiss_and_live_toggle_work_safely() {
        let dir = TempDir::new("dismiss");
        let backend = Arc::new(FakeBackend {
            raises: AtomicUsize::new(0),
            monitors: 1,
            last_emergency: Mutex::new(None),
        });
        let curtain = PrivacyCurtain::with_backend(backend.clone());
        let config = Config::parse("privacy_curtain_mode = blank\n").unwrap();
        let _guard = curtain.begin_stream("s1".into(), &config, None, dir.path());

        // Simulate local emergency callback firing from the curtain thread (handle still in slot).
        let cb = backend.last_emergency.lock().unwrap().clone().unwrap();
        cb();
        let snap = curtain.snapshot(true);
        assert!(!snap.active);
        assert!(snap.emergency_dismissed);
        assert_eq!(snap.monitors_covered, 0);
        assert!(Journal::read(dir.path()).is_none());

        let snap = curtain.set_mode(PrivacyCurtainMode::Poster, dir.path());
        assert!(snap.active);
        assert_eq!(snap.mode, PrivacyCurtainMode::Poster);
        assert_eq!(snap.monitors_covered, 1);
        assert!(!snap.emergency_dismissed);
        assert!(Journal::read(dir.path()).is_some());

        curtain.emergency_dismiss(dir.path());
        let snap = curtain.snapshot(true);
        assert!(!snap.active);
        assert!(snap.emergency_dismissed);
        assert_eq!(snap.monitors_covered, 0);
        assert!(Journal::read(dir.path()).is_none());
    }
}
