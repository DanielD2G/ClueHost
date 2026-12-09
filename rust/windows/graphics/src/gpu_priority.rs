//! WDDM scheduling applies to this process only; no system HAGS setting changes.

use anyhow::{Context, Result, bail};
use libloading::Library;
use windows::Win32::{Foundation::LUID, System::Threading::GetCurrentProcess};
use windows::{
    Win32::Graphics::Dxgi::{IDXGIDevice, IDXGIDevice1},
    core::Interface,
};
#[repr(C)]
struct Open {
    luid: LUID,
    adapter: u32,
}
#[repr(C)]
struct Query {
    adapter: u32,
    kind: u32,
    data: *mut std::ffi::c_void,
    size: u32,
}
#[repr(C)]
struct Close {
    adapter: u32,
}
/// High GPU scheduling fallback when realtime is unavailable or disabled.
const HIGH: i32 = 4;
/// Realtime GPU scheduling, for AMD and NVIDIA capture/encode pipelines.
const REALTIME: i32 = 5;
/// `KMTQAITYPE_WDDM_2_7_CAPS`, whose bit 1 says hardware-accelerated GPU
/// scheduling is on.
const WDDM_2_7_CAPS: u32 = 70;
/// The process's GPU scheduling class. AMD adapters always request realtime
/// (class 5) so capture, compute conversion, and hardware encoding stay ahead
/// of a GPU-saturating game. NVIDIA adapters also request realtime by default
/// (including under Windows Hardware-Accelerated GPU Scheduling, where class 4
/// lets GPU-heavy games and frame generation stall NVENC on every other frame,
/// #255). Setting `nvenc_realtime_hags = false` lowers NVIDIA+HAGS to high
/// (class 4) for setups where realtime WDDM priority starves 3D game contexts
/// (e.g. virtualized GPUs, #249). Unelevated processes fall back cleanly to
/// high (4).
fn priority(vendor: u32, hags: bool, realtime_hags: bool) -> i32 {
    if butterpollo_media_policy::encoder_gpu::is_amd(vendor)
        || (butterpollo_media_policy::encoder_gpu::is_nvidia(vendor) && (!hags || realtime_hags))
    {
        REALTIME
    } else {
        HIGH
    }
}

/// Default process GPU scheduling class for `vendor` and HAGS state.
#[cfg(test)]
fn default_priority(vendor: u32, hags: bool) -> i32 {
    priority(vendor, hags, true)
}
/// Whether hardware-accelerated GPU scheduling is on for the adapter `luid`.
///
/// # Safety
/// The symbols are gdi32's D3DKMT exports with these signatures.
unsafe fn hags(
    luid: LUID,
    open: unsafe extern "system" fn(*mut Open) -> i32,
    query: unsafe extern "system" fn(*mut Query) -> i32,
    close: unsafe extern "system" fn(*mut Close) -> i32,
) -> bool {
    let mut adapter = Open { luid, adapter: 0 };
    // SAFETY: Per the contract; every pointer is a live local, and the adapter handle is closed
    // once after the query.
    unsafe {
        if open(&mut adapter) < 0 {
            return false;
        }
        let mut caps = 0u32;
        let mut info = Query {
            adapter: adapter.adapter,
            kind: WDDM_2_7_CAPS,
            data: (&mut caps as *mut u32).cast(),
            size: 4,
        };
        let result = query(&mut info);
        close(&mut Close {
            adapter: adapter.adapter,
        });
        result >= 0 && caps & 2 != 0
    }
}
struct ProcessPriority {
    previous: Option<i32>,
    configured: Option<i32>,
    /// A denied realtime class has been warned about.
    realtime_warned: bool,
}
static PROCESS_PRIORITY: std::sync::Mutex<ProcessPriority> =
    std::sync::Mutex::new(ProcessPriority {
        previous: None,
        configured: None,
        realtime_warned: false,
    });
/// Set the scheduling class `wanted` through `set`, which returns an
/// NTSTATUS. Realtime needs administrator rights, which the capture helper in
/// the user's session lacks: a denied realtime falls back to high, the next
/// best rather than the default, and warns once per process (`warned`) with
/// the status. Returns the class set.
fn apply_priority(mut set: impl FnMut(i32) -> i32, wanted: i32, warned: &mut bool) -> Result<i32> {
    let code = set(wanted);
    if code >= 0 {
        return Ok(wanted);
    }
    if wanted <= HIGH {
        bail!("GPU process scheduling priority was denied ({code:#x})");
    }
    let fallback = set(HIGH);
    if fallback < 0 {
        bail!("GPU process scheduling priority was denied ({fallback:#x})");
    }
    if !std::mem::replace(warned, true) {
        tracing::warn!(
            status = format!("{code:#x}"),
            "realtime GPU scheduling for NVENC was denied (it needs administrator rights), so the host runs at high, where NVENC can fall behind a game that fills the GPU"
        );
    }
    Ok(HIGH)
}

pub(crate) fn resume() -> Result<()> {
    let mut state = PROCESS_PRIORITY.lock().unwrap();
    let Some(priority) = state.configured else {
        return Ok(());
    };
    let directory = std::env::var_os("SystemRoot").context("Windows directory missing")?;
    // SAFETY: The exports have the documented D3DKMT signatures, the output is live, and the
    // library outlives the calls.
    unsafe {
        let library = Library::new(std::path::PathBuf::from(directory).join("System32/gdi32.dll"))?;
        let set = library.get::<unsafe extern "system" fn(*mut std::ffi::c_void, i32) -> i32>(
            b"D3DKMTSetProcessSchedulingPriorityClass\0",
        )?;
        let mut original = 2;
        if state.previous.is_none()
            && let Ok(get) =
                library.get::<unsafe extern "system" fn(*mut std::ffi::c_void, *mut i32) -> i32>(
                    b"D3DKMTGetProcessSchedulingPriorityClass\0",
                )
        {
            let _ = get(GetCurrentProcess().0, &mut original);
        }
        let code = set(GetCurrentProcess().0, priority);
        if code < 0 {
            bail!("resuming GPU process scheduling priority was denied ({code:#x})");
        }
        state.previous.get_or_insert(original);
    }
    Ok(())
}

pub(crate) fn restore() -> Result<()> {
    let mut state = PROCESS_PRIORITY.lock().unwrap();
    let Some(priority) = state.previous else {
        return Ok(());
    };
    let directory = std::env::var_os("SystemRoot").context("Windows directory missing")?;
    // SAFETY: The export has the documented D3DKMT signature and the library outlives the call.
    unsafe {
        let library = Library::new(std::path::PathBuf::from(directory).join("System32/gdi32.dll"))?;
        let set = library.get::<unsafe extern "system" fn(*mut std::ffi::c_void, i32) -> i32>(
            b"D3DKMTSetProcessSchedulingPriorityClass\0",
        )?;
        let code = set(GetCurrentProcess().0, priority);
        if code < 0 {
            bail!("restoring GPU process scheduling priority was denied ({code:#x})");
        }
    }
    state.previous = None;
    Ok(())
}
pub fn configure(
    gpu: &crate::capture::Device,
    config: &butterpollo_config::config::Config,
) -> Result<()> {
    // SAFETY: the symbol types and repr(C) structs match the D3DKMT exports (the test checks their
    // layout), every pointer passed is a live local, and `library` outlives each symbol.
    unsafe {
        let device = gpu.device.cast::<IDXGIDevice>()?;
        // These device settings are independent of the privileged process
        // scheduling class. Preserve them even if that later request is denied.
        if let Err(error) = device.SetGPUThreadPriority(7) {
            tracing::debug!(%error, "capture GPU thread priority remains at its default");
        }
        if let Err(error) = gpu.device.cast::<IDXGIDevice1>()?.SetMaximumFrameLatency(1) {
            tracing::debug!(%error, "capture GPU frame latency remains at its default");
        }
        let directory = std::env::var_os("SystemRoot").context("Windows directory missing")?;
        let library = Library::new(std::path::PathBuf::from(directory).join("System32/gdi32.dll"))?;
        let set = library.get::<unsafe extern "system" fn(*mut std::ffi::c_void, i32) -> i32>(
            b"D3DKMTSetProcessSchedulingPriorityClass\0",
        )?;
        let hags = if butterpollo_media_policy::encoder_gpu::is_nvidia(gpu.vendor) {
            let open = library.get::<unsafe extern "system" fn(*mut Open) -> i32>(
                b"D3DKMTOpenAdapterFromLuid\0",
            )?;
            let query = library
                .get::<unsafe extern "system" fn(*mut Query) -> i32>(b"D3DKMTQueryAdapterInfo\0")?;
            let close = library
                .get::<unsafe extern "system" fn(*mut Close) -> i32>(b"D3DKMTCloseAdapter\0")?;
            hags(
                device.GetAdapter()?.GetDesc()?.AdapterLuid,
                *open,
                *query,
                *close,
            )
        } else {
            false
        };
        let mut state = PROCESS_PRIORITY.lock().unwrap();
        let mut original = 2;
        if state.previous.is_none()
            && let Ok(get) =
                library.get::<unsafe extern "system" fn(*mut std::ffi::c_void, *mut i32) -> i32>(
                    b"D3DKMTGetProcessSchedulingPriorityClass\0",
                )
        {
            let _ = get(GetCurrentProcess().0, &mut original);
        }
        let realtime_hags = config.boolean("nvenc_realtime_hags", true);
        let wanted = priority(gpu.vendor, hags, realtime_hags);
        let priority = apply_priority(
            |class| set(GetCurrentProcess().0, class),
            wanted,
            &mut state.realtime_warned,
        )?;
        state.previous.get_or_insert(original);
        state.configured = Some(priority);
        tracing::info!(
            vendor = format!("{:#x}", gpu.vendor),
            hags,
            realtime_hags,
            wanted,
            priority,
            "GPU process scheduling configured"
        );
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn amd_requests_realtime_and_other_adapters_stay_high() {
        assert_eq!(HIGH, 4);
        assert_eq!(REALTIME, 5);
        for hags in [false, true] {
            for realtime_hags in [false, true] {
                assert_eq!(priority(0x1002, hags, realtime_hags), REALTIME);
            }
        }
        for vendor in [0x8086, 0] {
            for hags in [false, true] {
                for realtime_hags in [false, true] {
                    assert_eq!(priority(vendor, hags, realtime_hags), HIGH);
                }
            }
        }
    }
    #[test]
    fn nvidia_requests_realtime_under_hags_by_default_and_high_when_disabled() {
        assert_eq!(REALTIME, 5);
        assert!(butterpollo_config::config::Config::default().boolean("nvenc_realtime_hags", true));
        assert_eq!(default_priority(0x10de, false), REALTIME);
        assert_eq!(default_priority(0x10de, true), REALTIME);
        assert_eq!(default_priority(0x1002, true), REALTIME);
        assert_eq!(default_priority(0x1002, false), REALTIME);
        assert_eq!(priority(0x10de, false, true), REALTIME);
        assert_eq!(priority(0x10de, false, false), REALTIME);
        assert_eq!(priority(0x10de, true, true), REALTIME);
        assert_eq!(priority(0x10de, true, false), HIGH);
    }
    #[test]
    fn denied_realtime_falls_back_to_high_and_warns_once() -> Result<()> {
        const ACCESS_DENIED: i32 = 0xc000_0022_u32 as i32;
        let deny_realtime = |class| if class == REALTIME { ACCESS_DENIED } else { 0 };
        let mut warned = false;
        let mut calls = Vec::new();
        let class = apply_priority(
            |class| {
                calls.push(class);
                deny_realtime(class)
            },
            REALTIME,
            &mut warned,
        )?;
        assert_eq!((class, warned), (HIGH, true));
        assert_eq!(calls, [REALTIME, HIGH]);
        // Later denials keep high without a second warning.
        assert_eq!(apply_priority(deny_realtime, REALTIME, &mut warned)?, HIGH);
        assert!(warned);
        // Realtime allowed, or high wanted: one call and no warning.
        let mut fresh = false;
        assert_eq!(apply_priority(|_| 0, REALTIME, &mut fresh)?, REALTIME);
        assert_eq!(apply_priority(|_| 0, HIGH, &mut fresh)?, HIGH);
        assert!(!fresh);
        // High denied too fails loudly with the status.
        for wanted in [HIGH, REALTIME] {
            let error = apply_priority(|_| ACCESS_DENIED, wanted, &mut fresh).unwrap_err();
            assert!(format!("{error}").contains("0xc0000022"), "{error}");
        }
        assert!(!fresh);
        Ok(())
    }
    #[test]
    fn d3dkmt_structs_match_the_kernel_layout() {
        assert_eq!(std::mem::size_of::<Open>(), 12);
        assert_eq!(std::mem::size_of::<Query>(), 24);
        assert_eq!(std::mem::offset_of!(Query, data), 8);
        assert_eq!(std::mem::offset_of!(Query, size), 16);
        assert_eq!(std::mem::size_of::<Close>(), 4);
    }
}
