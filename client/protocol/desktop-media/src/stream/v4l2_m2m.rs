//! V4L2 stateful M2M hardware decode capability probe and 10-bit HDR (`P010` / `P010M`) DMA-BUF
//! format negotiation for Linux ARM64 SBCs and handhelds (Rockchip, Qualcomm Venus, Raspberry Pi).
//!
//! On x86 Intel/AMD/NVIDIA desktops without `/dev/video*` M2M decode nodes, probing returns no
//! devices cleanly with zero streaming-path overhead.

use crate::media::Codec;

/// Standard V4L2 four-character pixel format codes (`<linux/videodev2.h>`).
pub const V4L2_PIX_FMT_H264: u32 = u32::from_le_bytes(*b"H264");
pub const V4L2_PIX_FMT_HEVC: u32 = u32::from_le_bytes(*b"HEVC");
pub const V4L2_PIX_FMT_AV1_FRAME: u32 = u32::from_le_bytes(*b"AV1F");
pub const V4L2_PIX_FMT_NV12: u32 = u32::from_le_bytes(*b"NV12");
pub const V4L2_PIX_FMT_NV12M: u32 = u32::from_le_bytes(*b"NM12");
/// 10-bit semi-planar YUV 4:2:0 (`V4L2_PIX_FMT_P010`, Linux 6.1+).
pub const V4L2_PIX_FMT_P010: u32 = u32::from_le_bytes(*b"P010");
/// Multi-planar 10-bit semi-planar YUV 4:2:0 (`V4L2_PIX_FMT_P010M`).
pub const V4L2_PIX_FMT_P010M: u32 = u32::from_le_bytes(*b"PM10");

/// Decoded capture pixel format chosen for V4L2 M2M zero-copy DMA-BUF export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum V4l2CaptureFormat {
    Nv12,
    Nv12M,
    P010,
    P010M,
}

impl V4l2CaptureFormat {
    /// V4L2 fourcc corresponding to this capture format.
    pub const fn fourcc(self) -> u32 {
        match self {
            Self::Nv12 => V4L2_PIX_FMT_NV12,
            Self::Nv12M => V4L2_PIX_FMT_NV12M,
            Self::P010 => V4L2_PIX_FMT_P010,
            Self::P010M => V4L2_PIX_FMT_P010M,
        }
    }

    /// Whether this capture format preserves 10-bit HDR precision.
    pub const fn is_ten_bit(self) -> bool {
        matches!(self, Self::P010 | Self::P010M)
    }

    /// Human-readable label for startup capability logs.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Nv12 => "NV12",
            Self::Nv12M => "NV12M",
            Self::P010 => "P010",
            Self::P010M => "P010M",
        }
    }
}

/// Capabilities reported by a single `/dev/videoN` V4L2 stateful M2M decoder node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V4l2M2mDevice {
    pub path: String,
    pub driver: String,
    pub card: String,
    pub mplane: bool,
    pub dmabuf_export: bool,
    /// Supported compressed OUTPUT fourccs (`H264`, `HEVC`, `AV1F`).
    pub output_formats: Vec<u32>,
    /// Supported raw CAPTURE fourccs (`NV12`, `NM12`, `P010`, `PM10`).
    pub capture_formats: Vec<u32>,
}

impl V4l2M2mDevice {
    /// Whether this node accepts `codec` on its compressed OUTPUT queue.
    pub fn supports_codec(&self, codec: Codec) -> bool {
        let wanted = match codec {
            Codec::H264 => V4L2_PIX_FMT_H264,
            Codec::Hevc => V4L2_PIX_FMT_HEVC,
            Codec::Av1 => V4L2_PIX_FMT_AV1_FRAME,
        };
        self.output_formats.contains(&wanted)
    }

    /// Selects the preferred zero-copy capture format for `ten_bit` output:
    /// prefers `P010` then `P010M` for 10-bit HDR streams, and `NV12` then `NV12M` for 8-bit.
    pub fn select_capture_format(&self, ten_bit: bool) -> Option<V4l2CaptureFormat> {
        if !self.dmabuf_export {
            return None;
        }
        let order: &[V4l2CaptureFormat] = if ten_bit {
            &[V4l2CaptureFormat::P010, V4l2CaptureFormat::P010M]
        } else {
            &[V4l2CaptureFormat::Nv12, V4l2CaptureFormat::Nv12M]
        };
        order
            .iter()
            .copied()
            .find(|fmt| self.capture_formats.contains(&fmt.fourcc()))
    }
}

/// Selected V4L2 M2M decoder node and capture format for a stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V4l2Selection {
    pub path: String,
    pub driver: String,
    pub capture_format: V4l2CaptureFormat,
}

/// Picks the first V4L2 M2M device capable of decoding `codec` with DMA-BUF export at the
/// requested bit depth (`ten_bit`). Returns `None` cleanly when no matching node exists (for
/// example on x86 Intel/AMD/NVIDIA hosts).
pub fn select_m2m_device(
    devices: &[V4l2M2mDevice],
    codec: Codec,
    ten_bit: bool,
) -> Option<V4l2Selection> {
    devices.iter().find_map(|dev| {
        if !dev.supports_codec(codec) {
            return None;
        }
        let capture_format = dev.select_capture_format(ten_bit)?;
        Some(V4l2Selection {
            path: dev.path.clone(),
            driver: dev.driver.clone(),
            capture_format,
        })
    })
}

/// Linux `/dev/video*` V4L2 M2M hardware probe (`VIDIOC_QUERYCAP` + `VIDIOC_ENUM_FMT`).
#[cfg(target_os = "linux")]
pub mod probe {
    use std::ffi::CStr;
    use std::fs::OpenOptions;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    use super::{
        V4L2_PIX_FMT_AV1_FRAME, V4L2_PIX_FMT_H264, V4L2_PIX_FMT_HEVC, V4L2_PIX_FMT_NV12,
        V4L2_PIX_FMT_NV12M, V4L2_PIX_FMT_P010, V4L2_PIX_FMT_P010M, V4l2M2mDevice,
    };

    const V4L2_CAP_VIDEO_M2M_MPLANE: u32 = 0x0000_4000;
    const V4L2_CAP_VIDEO_M2M: u32 = 0x0000_8000;
    const V4L2_CAP_STREAMING: u32 = 0x0400_0000;
    const V4L2_CAP_DEVICE_CAPS: u32 = 0x8000_0000;

    const V4L2_BUF_TYPE_VIDEO_CAPTURE: u32 = 1;
    const V4L2_BUF_TYPE_VIDEO_OUTPUT: u32 = 2;
    const V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE: u32 = 9;
    const V4L2_BUF_TYPE_VIDEO_OUTPUT_MPLANE: u32 = 10;

    /// `_IOR('V', 0, struct v4l2_capability)` (104 bytes).
    const VIDIOC_QUERYCAP: libc::c_ulong = 0x8068_5600;
    /// `_IOWR('V', 2, struct v4l2_fmtdesc)` (64 bytes).
    const VIDIOC_ENUM_FMT: libc::c_ulong = 0xC040_5602;

    #[repr(C)]
    struct V4l2Capability {
        driver: [u8; 16],
        card: [u8; 32],
        bus_info: [u8; 32],
        version: u32,
        capabilities: u32,
        device_caps: u32,
        reserved: [u32; 3],
    }

    #[repr(C)]
    struct V4l2FmtDesc {
        index: u32,
        buf_type: u32,
        flags: u32,
        description: [u8; 32],
        pixelformat: u32,
        mbus_code: u32,
        reserved: [u32; 3],
    }

    fn cstr_bytes(buf: &[u8]) -> String {
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        CStr::from_bytes_with_nul(&buf[..=end.min(buf.len() - 1)])
            .map(|c| c.to_string_lossy().into_owned())
            .unwrap_or_else(|_| String::from_utf8_lossy(&buf[..end]).into_owned())
    }

    fn enum_formats(fd: libc::c_int, buf_type: u32) -> Vec<u32> {
        let mut formats = Vec::new();
        for index in 0..64u32 {
            let mut desc: V4l2FmtDesc = unsafe { std::mem::zeroed() };
            desc.index = index;
            desc.buf_type = buf_type;
            // SAFETY: valid `v4l2_fmtdesc` out-struct matching the Linux kernel ABI.
            if unsafe { libc::ioctl(fd, VIDIOC_ENUM_FMT as _, &mut desc as *mut V4l2FmtDesc) } != 0
            {
                break;
            }
            formats.push(desc.pixelformat);
        }
        formats
    }

    /// Scans `/dev/video0..64` for stateful V4L2 M2M video decoders supporting compressed H.264 /
    /// HEVC / AV1 input and NV12 / P010 DMA-BUF capture. Returns an empty list cleanly on x86
    /// hosts without M2M video nodes.
    pub fn probe_m2m_devices() -> Vec<V4l2M2mDevice> {
        let mut found = Vec::new();
        for n in 0..64u32 {
            let path = format!("/dev/video{n}");
            let Ok(file) = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                .open(&path)
            else {
                continue;
            };
            let fd = file.as_raw_fd();
            let mut cap: V4l2Capability = unsafe { std::mem::zeroed() };
            // SAFETY: valid `v4l2_capability` out-struct matching the Linux kernel ABI.
            if unsafe { libc::ioctl(fd, VIDIOC_QUERYCAP as _, &mut cap as *mut V4l2Capability) }
                != 0
            {
                continue;
            }
            let caps = if cap.capabilities & V4L2_CAP_DEVICE_CAPS != 0 {
                cap.device_caps
            } else {
                cap.capabilities
            };
            let mplane = (caps & V4L2_CAP_VIDEO_M2M_MPLANE) != 0;
            let splane = (caps & V4L2_CAP_VIDEO_M2M) != 0;
            if (!mplane && !splane) || (caps & V4L2_CAP_STREAMING) == 0 {
                continue;
            }
            let (out_type, cap_type) = if mplane {
                (
                    V4L2_BUF_TYPE_VIDEO_OUTPUT_MPLANE,
                    V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE,
                )
            } else {
                (V4L2_BUF_TYPE_VIDEO_OUTPUT, V4L2_BUF_TYPE_VIDEO_CAPTURE)
            };
            let output_formats: Vec<u32> = enum_formats(fd, out_type)
                .into_iter()
                .filter(|f| {
                    matches!(
                        *f,
                        V4L2_PIX_FMT_H264 | V4L2_PIX_FMT_HEVC | V4L2_PIX_FMT_AV1_FRAME
                    )
                })
                .collect();
            if output_formats.is_empty() {
                continue;
            }
            let capture_formats: Vec<u32> = enum_formats(fd, cap_type)
                .into_iter()
                .filter(|f| {
                    matches!(
                        *f,
                        V4L2_PIX_FMT_NV12
                            | V4L2_PIX_FMT_NV12M
                            | V4L2_PIX_FMT_P010
                            | V4L2_PIX_FMT_P010M
                    )
                })
                .collect();
            if capture_formats.is_empty() {
                continue;
            }
            found.push(V4l2M2mDevice {
                path,
                driver: cstr_bytes(&cap.driver),
                card: cstr_bytes(&cap.card),
                mplane,
                // Streaming M2M video decoders export CAPTURE buffers via VIDIOC_EXPBUF.
                dmabuf_export: true,
                output_formats,
                capture_formats,
            });
        }
        found
    }
}
