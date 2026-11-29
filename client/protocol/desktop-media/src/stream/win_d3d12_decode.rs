//! Windows Direct3D 12 Video Decode (`AV_HWDEVICE_TYPE_D3D12VA` / `AV_PIX_FMT_D3D12`) policy,
//! explicit subresource barrier & shared-fence handoff state machine, Windows ARM64 Qualcomm
//! Adreno fallback selection, and sticky Nightjar #112 device-removal fallback latch.
//!
//! `NIGHTJAR_WIN_D3D12_DECODE=0` disables D3D12 Video Decode and uses the safe D3D11VA copy path.
//! On any refusal or `DXGI_ERROR_DEVICE_REMOVED` / `DEVICE_HUNG` / `DEVICE_RESET`, the latch
//! logs the exact `GetDeviceRemovedReason()` `HRESULT` and stickily falls back to `D3d11Copy`
//! for the remainder of the stream.

use std::sync::OnceLock;

/// Environment escape hatch (`=0` disables D3D12 Video Decode).
pub const WIN_D3D12_DECODE_ENV: &str = "NIGHTJAR_WIN_D3D12_DECODE";

/// PCI vendor IDs used for adapter diagnostics and ARM64 Adreno fallback policy.
pub const VENDOR_INTEL: u32 = 0x8086;
pub const VENDOR_AMD: u32 = 0x1002;
pub const VENDOR_NVIDIA: u32 = 0x10DE;
pub const VENDOR_QUALCOMM_PCI: u32 = 0x5143;
pub const VENDOR_QUALCOMM_ACPI: u32 = 0x4D4F;

/// Well-known DXGI device-removal `HRESULT` values logged on #112 fallback.
pub const HRESULT_DXGI_ERROR_DEVICE_HUNG: i32 = 0x887A_0006u32 as i32;
pub const HRESULT_DXGI_ERROR_DEVICE_REMOVED: i32 = 0x887A_0005u32 as i32;
pub const HRESULT_DXGI_ERROR_DEVICE_RESET: i32 = 0x887A_0007u32 as i32;
pub const HRESULT_DXGI_ERROR_DRIVER_INTERNAL_ERROR: i32 = 0x887A_0020u32 as i32;

/// Whether D3D12 Video Decode is permitted (`NIGHTJAR_WIN_D3D12_DECODE=0` disables it).
pub fn d3d12_decode_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED
        .get_or_init(|| d3d12_decode_wanted(std::env::var(WIN_D3D12_DECODE_ENV).ok().as_deref()))
}

/// Pure check for [`WIN_D3D12_DECODE_ENV`].
pub fn d3d12_decode_wanted(setting: Option<&str>) -> bool {
    setting.map(str::trim) != Some("0")
}

/// Active Windows hardware decode/transfer path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeBackend {
    /// D3D12 Video Decode with explicit subresource barrier (`VIDEO_DECODE_WRITE -> COMMON`)
    /// and shared fence handoff to the presenter queue.
    D3d12Video,
    /// Safe D3D11VA decode with GPU copy into SDL's video texture (Nightjar #112 safe default).
    D3d11Copy,
}

/// Adapter and host platform facts used to choose between `D3d12Video` and `D3d11Copy`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterProfile {
    pub vendor_id: u32,
    pub description: String,
    /// Architecture string (`"x86_64"` or `"aarch64"`).
    pub arch: &'static str,
    /// Whether `d3d12.dll` (`D3D12CreateDevice`) and FFmpeg D3D12VA runtime are present.
    pub d3d12_runtime_available: bool,
    /// Whether the adapter advertises D3D12 Video Decode for the requested codec/bit-depth.
    pub d3d12_video_supported: bool,
}

impl AdapterProfile {
    /// Whether this adapter is a Qualcomm Adreno GPU on Windows ARM64.
    pub fn is_windows_arm64_adreno(&self) -> bool {
        if self.arch != "aarch64" {
            return false;
        }
        let lower = self.description.to_ascii_lowercase();
        matches!(self.vendor_id, VENDOR_QUALCOMM_PCI | VENDOR_QUALCOMM_ACPI)
            || lower.contains("adreno")
            || lower.contains("qualcomm")
    }
}

/// Selects the initial Windows hardware decode backend before any runtime fallback occurs.
pub fn select_initial_backend(
    switch_enabled: bool,
    profile: &AdapterProfile,
) -> (DecodeBackend, &'static str) {
    if !switch_enabled {
        return (
            DecodeBackend::D3d11Copy,
            "disabled by NIGHTJAR_WIN_D3D12_DECODE=0",
        );
    }
    if !profile.d3d12_runtime_available {
        return (DecodeBackend::D3d11Copy, "d3d12.dll runtime unavailable");
    }
    if profile.is_windows_arm64_adreno() {
        return (
            DecodeBackend::D3d11Copy,
            "Windows ARM64 Qualcomm Adreno keeps safe D3D11VA copy path",
        );
    }
    if !profile.d3d12_video_supported {
        return (
            DecodeBackend::D3d11Copy,
            "adapter does not advertise D3D12 Video Decode",
        );
    }
    (
        DecodeBackend::D3d12Video,
        "D3D12 Video Decode with explicit fence handoff",
    )
}

/// Human-readable label for a DXGI `GetDeviceRemovedReason()` `HRESULT`.
pub fn describe_device_reason(hr: i32) -> &'static str {
    match hr {
        0 => "S_OK",
        HRESULT_DXGI_ERROR_DEVICE_REMOVED => "DXGI_ERROR_DEVICE_REMOVED",
        HRESULT_DXGI_ERROR_DEVICE_HUNG => "DXGI_ERROR_DEVICE_HUNG",
        HRESULT_DXGI_ERROR_DEVICE_RESET => "DXGI_ERROR_DEVICE_RESET",
        HRESULT_DXGI_ERROR_DRIVER_INTERNAL_ERROR => "DXGI_ERROR_DRIVER_INTERNAL_ERROR",
        _ => "HRESULT_UNKNOWN",
    }
}

/// Sticky Nightjar #112 fallback latch: once D3D12 Video Decode or cross-queue interop refuses a
/// frame or encounters device removal, the stream records the exact `GetDeviceRemovedReason()`
/// `HRESULT` and stays permanently on `D3d11Copy` for the rest of the stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct D3d12FallbackLatch {
    backend: DecodeBackend,
    latched_reason: Option<(String, i32)>,
}

impl D3d12FallbackLatch {
    /// Creates a latch initialized from [`select_initial_backend`].
    pub fn new(switch_enabled: bool, profile: &AdapterProfile) -> Self {
        let (backend, _) = select_initial_backend(switch_enabled, profile);
        Self {
            backend,
            latched_reason: None,
        }
    }

    /// Active decode backend for the next frame.
    pub const fn backend(&self) -> DecodeBackend {
        self.backend
    }

    /// Whether D3D12 Video Decode is currently active.
    pub const fn using_d3d12(&self) -> bool {
        matches!(self.backend, DecodeBackend::D3d12Video)
    }

    /// Latches permanent fallback to `D3d11Copy` after a decode refusal, fence error, or
    /// `DXGI_ERROR_DEVICE_REMOVED`. Returns `Some(log_line)` on the first transition so the
    /// caller emits one actionable diagnostic log entry containing the exact `HRESULT`.
    pub fn latch_fallback(&mut self, context: &str, device_removed_hr: i32) -> Option<String> {
        if self.latched_reason.is_some() && self.backend == DecodeBackend::D3d11Copy {
            return None;
        }
        self.backend = DecodeBackend::D3d11Copy;
        let reason_name = describe_device_reason(device_removed_hr);
        let message = format!(
            "nightjar: d3d12 decode fallback to D3D11VA copy: {context} (GetDeviceRemovedReason={reason_name} 0x{:08X})",
            device_removed_hr as u32
        );
        self.latched_reason = Some((context.to_owned(), device_removed_hr));
        Some(message)
    }

    /// Recorded `(context, hresult)` if fallback was latched.
    pub fn latched_reason(&self) -> Option<(&str, i32)> {
        self.latched_reason
            .as_ref()
            .map(|(ctx, hr)| (ctx.as_str(), *hr))
    }
}

/// D3D12 subresource barrier states for explicit decode-to-render handoff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceState {
    /// Written by the D3D12 Video Decode command queue (`D3D12_RESOURCE_STATE_VIDEO_DECODE_WRITE`).
    VideoDecodeWrite,
    /// Transitioned to `D3D12_RESOURCE_STATE_COMMON` for cross-queue / D3D11 shared-texture read.
    CommonReadable,
}

/// Tracks monotonic shared-fence values and subresource state transitions between the D3D12
/// Video Decode queue and the rendering queue so no surface is read before decode finishes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FenceHandoffTracker {
    next_value: u64,
    last_signaled_decode: u64,
    last_waited_render: u64,
    last_completed_render: u64,
}

impl FenceHandoffTracker {
    /// Signals completion of one decoded surface after transitioning `VideoDecodeWrite -> CommonReadable`.
    pub fn signal_decode(&mut self, state: SurfaceState) -> Result<u64, &'static str> {
        if state != SurfaceState::CommonReadable {
            return Err("D3D12 decode surface must transition to COMMON before signaling handoff");
        }
        let value = self
            .next_value
            .checked_add(1)
            .ok_or("D3D12 fence value overflow")?;
        self.next_value = value;
        self.last_signaled_decode = value;
        Ok(value)
    }

    /// Records the render queue inserting a GPU `Wait(fence, value)` before sampling the surface.
    pub fn wait_render(&mut self, fence_value: u64) -> Result<(), &'static str> {
        if fence_value == 0 || fence_value > self.last_signaled_decode {
            return Err("render wait referenced unsignaled D3D12 decode fence value");
        }
        if fence_value < self.last_waited_render {
            return Err("non-monotonic render fence wait");
        }
        self.last_waited_render = fence_value;
        Ok(())
    }

    /// Marks the render queue finished with `fence_value`, allowing the decode surface to recycle.
    pub fn complete_render(&mut self, fence_value: u64) -> bool {
        if fence_value <= self.last_completed_render || fence_value > self.last_waited_render {
            return false;
        }
        self.last_completed_render = fence_value;
        true
    }

    /// Number of decoded surfaces currently in flight between decode signal and render completion.
    pub const fn in_flight(&self) -> u64 {
        self.last_signaled_decode
            .saturating_sub(self.last_completed_render)
    }
}

/// Windows runtime probes (`d3d12.dll` via `libloading` and `ID3D11Device::GetDeviceRemovedReason`).
#[cfg(windows)]
pub mod native {
    use std::sync::OnceLock;
    use windows::Win32::Graphics::Direct3D11::ID3D11Device;

    /// Checks whether `d3d12.dll` and `D3D12CreateDevice` are available at runtime without adding
    /// a static import that could hinder older Windows configurations.
    pub fn probe_d3d12_runtime() -> bool {
        static AVAILABLE: OnceLock<bool> = OnceLock::new();
        *AVAILABLE.get_or_init(|| {
            // SAFETY: loading system `d3d12.dll` and checking exported `D3D12CreateDevice` symbol.
            unsafe {
                let Ok(lib) = libloading::Library::new("d3d12.dll") else {
                    return false;
                };
                lib.get::<*const std::ffi::c_void>(b"D3D12CreateDevice\0")
                    .is_ok()
            }
        })
    }

    /// Queries the exact `HRESULT` from `ID3D11Device::GetDeviceRemovedReason()` (`0` = `S_OK`).
    pub fn device_removed_reason(device: &ID3D11Device) -> i32 {
        // SAFETY: plain COM query on a live `ID3D11Device`.
        match unsafe { device.GetDeviceRemovedReason() } {
            Ok(()) => 0,
            Err(e) => e.code().0,
        }
    }
}
