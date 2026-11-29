//! Direct VideoToolbox hardware decode path for macOS: Annex-B to AVCC/HVCC/AV1 framing,
//! parameter-set extraction, zero-reorder output queue (`depth <= 1`), pixel-format selection
//! (4:2:0 and 4:4:4, 8-bit and 10-bit), and the `VTDecompressionSession` FFI bridge.
//!
//! `NIGHTJAR_MACOS_VT_DIRECT=0` disables the direct VideoToolbox bridge and falls back to FFmpeg's
//! VideoToolbox decoder without restarting the session.

use std::sync::OnceLock;

/// Environment switch to disable the direct VideoToolbox decode path (`=0`).
pub const VT_DIRECT_ENV: &str = "NIGHTJAR_MACOS_VT_DIRECT";

/// Whether the direct VideoToolbox path is enabled (`NIGHTJAR_MACOS_VT_DIRECT=0` disables it).
pub fn vt_direct_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| vt_direct_wanted(std::env::var(VT_DIRECT_ENV).ok().as_deref()))
}

/// Pure policy check for [`VT_DIRECT_ENV`].
pub fn vt_direct_wanted(setting: Option<&str>) -> bool {
    setting.map(str::trim) != Some("0")
}

/// Codec family handled by the direct VideoToolbox path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VtCodec {
    H264,
    Hevc,
    Av1,
}

/// CoreVideo pixel format (`OSType` FourCC) requested from `VTDecompressionSession`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VtPixelFormat {
    /// `kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange` (`'420v'`).
    Nv12Video,
    /// `kCVPixelFormatType_420YpCbCr8BiPlanarFullRange` (`'420f'`).
    Nv12Full,
    /// `kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange` (`'x420'`).
    P010Video,
    /// `kCVPixelFormatType_420YpCbCr10BiPlanarFullRange` (`'xf20'`).
    P010Full,
    /// `kCVPixelFormatType_444YpCbCr8BiPlanarVideoRange` (`'444v'`).
    Yuv444_8Video,
    /// `kCVPixelFormatType_444YpCbCr8BiPlanarFullRange` (`'444f'`).
    Yuv444_8Full,
    /// `kCVPixelFormatType_444YpCbCr10BiPlanarVideoRange` (`'x444'`).
    Yuv444_10Video,
    /// `kCVPixelFormatType_444YpCbCr10BiPlanarFullRange` (`'xf44'`).
    Yuv444_10Full,
}

impl VtPixelFormat {
    /// Four-character CoreVideo `OSType` code passed to `kCVPixelBufferPixelFormatTypeKey`.
    pub const fn fourcc(self) -> u32 {
        match self {
            Self::Nv12Video => u32::from_be_bytes(*b"420v"),
            Self::Nv12Full => u32::from_be_bytes(*b"420f"),
            Self::P010Video => u32::from_be_bytes(*b"x420"),
            Self::P010Full => u32::from_be_bytes(*b"xf20"),
            Self::Yuv444_8Video => u32::from_be_bytes(*b"444v"),
            Self::Yuv444_8Full => u32::from_be_bytes(*b"444f"),
            Self::Yuv444_10Video => u32::from_be_bytes(*b"x444"),
            Self::Yuv444_10Full => u32::from_be_bytes(*b"xf44"),
        }
    }

    /// Whether the surface carries 10-bit components.
    pub const fn is_ten_bit(self) -> bool {
        matches!(
            self,
            Self::P010Video | Self::P010Full | Self::Yuv444_10Video | Self::Yuv444_10Full
        )
    }

    /// Whether the surface carries 4:4:4 chroma subsampling.
    pub const fn is_yuv444(self) -> bool {
        matches!(
            self,
            Self::Yuv444_8Video | Self::Yuv444_8Full | Self::Yuv444_10Video | Self::Yuv444_10Full
        )
    }
}

/// Selects the CoreVideo pixel format matching the negotiated bit depth, chroma subsampling,
/// and color range.
pub const fn select_pixel_format(ten_bit: bool, yuv444: bool, full_range: bool) -> VtPixelFormat {
    match (yuv444, ten_bit, full_range) {
        (false, false, false) => VtPixelFormat::Nv12Video,
        (false, false, true) => VtPixelFormat::Nv12Full,
        (false, true, false) => VtPixelFormat::P010Video,
        (false, true, true) => VtPixelFormat::P010Full,
        (true, false, false) => VtPixelFormat::Yuv444_8Video,
        (true, false, true) => VtPixelFormat::Yuv444_8Full,
        (true, true, false) => VtPixelFormat::Yuv444_10Video,
        (true, true, true) => VtPixelFormat::Yuv444_10Full,
    }
}

/// One NAL unit slice extracted from an Annex-B bitstream (start code stripped).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnnexBUnit<'a> {
    pub payload: &'a [u8],
}

/// Splits an Annex-B H.264/HEVC bitstream (`0x000001` or `0x00000001` start codes) into raw NAL
/// payloads with start codes stripped and empty units ignored.
pub fn split_annex_b(bitstream: &[u8]) -> Vec<AnnexBUnit<'_>> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 2 < bitstream.len() {
        if bitstream[i] == 0 && bitstream[i + 1] == 0 {
            if bitstream[i + 2] == 1 {
                starts.push((i, i + 3));
                i += 3;
                continue;
            }
            if i + 3 < bitstream.len() && bitstream[i + 2] == 0 && bitstream[i + 3] == 1 {
                starts.push((i, i + 4));
                i += 4;
                continue;
            }
        }
        i += 1;
    }
    if starts.is_empty() {
        return Vec::new();
    }
    let mut units = Vec::with_capacity(starts.len());
    for idx in 0..starts.len() {
        let payload_start = starts[idx].1;
        let payload_end = starts.get(idx + 1).map_or(bitstream.len(), |&(sc, _)| sc);
        if payload_start < payload_end {
            units.push(AnnexBUnit {
                payload: &bitstream[payload_start..payload_end],
            });
        }
    }
    units
}

/// Extracted H.264 parameter sets (`SPS` = NAL type 7, `PPS` = NAL type 8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct H264ParameterSets {
    pub sps: Vec<Vec<u8>>,
    pub pps: Vec<Vec<u8>>,
}

impl H264ParameterSets {
    /// Whether both SPS and PPS are present so a `CMVideoFormatDescription` can be created.
    pub fn is_complete(&self) -> bool {
        !self.sps.is_empty() && !self.pps.is_empty()
    }
}

/// Extracts H.264 SPS (7) and PPS (8) NAL units from an Annex-B access unit.
pub fn extract_h264_parameter_sets(bitstream: &[u8]) -> H264ParameterSets {
    let mut sets = H264ParameterSets::default();
    for unit in split_annex_b(bitstream) {
        match unit.payload[0] & 0x1F {
            7 => sets.sps.push(unit.payload.to_vec()),
            8 => sets.pps.push(unit.payload.to_vec()),
            _ => {}
        }
    }
    sets
}

/// Extracted HEVC parameter sets (`VPS` = 32, `SPS` = 33, `PPS` = 34).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HevcParameterSets {
    pub vps: Vec<Vec<u8>>,
    pub sps: Vec<Vec<u8>>,
    pub pps: Vec<Vec<u8>>,
}

impl HevcParameterSets {
    /// Whether VPS, SPS, and PPS are all present for `CMVideoFormatDescriptionCreateFromHEVCParameterSets`.
    pub fn is_complete(&self) -> bool {
        !self.vps.is_empty() && !self.sps.is_empty() && !self.pps.is_empty()
    }
}

/// Extracts HEVC VPS (32), SPS (33), and PPS (34) NAL units from an Annex-B access unit.
pub fn extract_hevc_parameter_sets(bitstream: &[u8]) -> HevcParameterSets {
    let mut sets = HevcParameterSets::default();
    for unit in split_annex_b(bitstream) {
        let nal_type = (unit.payload[0] >> 1) & 0x3F;
        match nal_type {
            32 => sets.vps.push(unit.payload.to_vec()),
            33 => sets.sps.push(unit.payload.to_vec()),
            34 => sets.pps.push(unit.payload.to_vec()),
            _ => {}
        }
    }
    sets
}

/// Converts an Annex-B H.264 or HEVC access unit into 4-byte big-endian length-prefixed AVCC/HVCC
/// sample data, stripping in-band parameter sets and AUD/SEI prefixes when `strip_param_sets` is
/// set so `VTDecompressionSessionDecodeFrame` sees clean VCL slices.
pub fn annex_b_to_length_prefixed(
    codec: VtCodec,
    bitstream: &[u8],
    strip_param_sets: bool,
) -> Result<Vec<u8>, &'static str> {
    if codec == VtCodec::Av1 {
        return Err("AV1 uses raw OBU framing rather than 4-byte length-prefixed NAL units");
    }
    let units = split_annex_b(bitstream);
    if units.is_empty() {
        return Err("no Annex-B NAL start codes in access unit");
    }
    let mut out = Vec::with_capacity(bitstream.len());
    for unit in units {
        let is_param = match codec {
            VtCodec::H264 => matches!(unit.payload[0] & 0x1F, 7..=9),
            VtCodec::Hevc => matches!((unit.payload[0] >> 1) & 0x3F, 32..=35),
            VtCodec::Av1 => false,
        };
        if strip_param_sets && is_param {
            continue;
        }
        let len =
            u32::try_from(unit.payload.len()).map_err(|_| "NAL unit exceeds u32::MAX bytes")?;
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(unit.payload);
    }
    if out.is_empty() {
        return Err("access unit contained only stripped parameter sets");
    }
    Ok(out)
}

/// Minimal ISO BMFF `av1C` codec configuration record built from an AV1 temporal unit's Sequence
/// Header OBU (`obu_type == 1`), used to construct `CMVideoFormatDescription` for `'av01'`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Av1ConfigRecord {
    pub seq_profile: u8,
    pub seq_level_idx_0: u8,
    pub seq_tier_0: u8,
    pub high_bitdepth: bool,
    pub twelve_bit: bool,
    pub monochrome: bool,
    pub chroma_subsampling_x: bool,
    pub chroma_subsampling_y: bool,
    pub chroma_sample_position: u8,
    pub bytes: Vec<u8>,
}

/// Reads an unsigned LEB128 integer from `data` (at most 8 bytes, per AV1 spec §4.10.5).
fn read_leb128(data: &[u8]) -> Option<(usize, usize)> {
    let mut value: u64 = 0;
    for (i, &byte) in data.iter().take(8).enumerate() {
        value |= u64::from(byte & 0x7F) << (i * 7);
        if byte & 0x80 == 0 {
            return usize::try_from(value).ok().map(|v| (v, i + 1));
        }
    }
    None
}

/// MSB-first bounds-checked bit reader for AV1 Sequence Header OBUs (§5.5.1 / §5.5.2).
struct BitReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    const fn new(data: &'a [u8]) -> Self {
        Self { data, bit_pos: 0 }
    }

    fn read_bit(&mut self) -> Option<bool> {
        let byte_idx = self.bit_pos / 8;
        let byte = *self.data.get(byte_idx)?;
        let shift = 7 - (self.bit_pos % 8);
        self.bit_pos += 1;
        Some(((byte >> shift) & 1) != 0)
    }

    fn read_bits(&mut self, count: usize) -> Option<u32> {
        debug_assert!(count <= 32);
        let mut value = 0u32;
        for _ in 0..count {
            value = (value << 1) | u32::from(self.read_bit()?);
        }
        Some(value)
    }

    fn skip_bits(&mut self, count: usize) -> Option<()> {
        let end = self.bit_pos.checked_add(count)?;
        if end > self.data.len().saturating_mul(8) {
            return None;
        }
        self.bit_pos = end;
        Some(())
    }

    /// Reads an AV1 unsigned variable-length code `uvlc()` (§4.10.3).
    fn read_uvlc(&mut self) -> Option<u32> {
        let mut leading_zeros = 0usize;
        while !self.read_bit()? {
            leading_zeros += 1;
        }
        if leading_zeros >= 32 {
            return Some(u32::MAX);
        }
        let value = self.read_bits(leading_zeros)?;
        Some(value.wrapping_add((1u32 << leading_zeros) - 1))
    }
}

struct ParsedSeqHeader {
    seq_profile: u8,
    seq_level_idx_0: u8,
    seq_tier_0: u8,
    high_bitdepth: bool,
    twelve_bit: bool,
    monochrome: bool,
    chroma_subsampling_x: bool,
    chroma_subsampling_y: bool,
    chroma_sample_position: u8,
}

/// Parses an AV1 Sequence Header OBU payload per AV1 Bitstream Specification §5.5.1–§5.5.5.
fn parse_av1_sequence_header(payload: &[u8]) -> Option<ParsedSeqHeader> {
    let mut br = BitReader::new(payload);
    let seq_profile = br.read_bits(3)? as u8;
    if seq_profile > 2 {
        return None;
    }
    let _still_picture = br.read_bit()?;
    let reduced_still = br.read_bit()?;

    let (seq_level_idx_0, seq_tier_0) = if reduced_still {
        (br.read_bits(5)? as u8, 0u8)
    } else {
        let timing_info_present = br.read_bit()?;
        let mut decoder_model_info_present = false;
        let mut buffer_delay_length_minus_1 = 0usize;
        if timing_info_present {
            br.skip_bits(64)?; // num_units_in_display_tick(32) + time_scale(32)
            if br.read_bit()? {
                // equal_picture_interval -> num_ticks_per_picture_minus_1
                let _ = br.read_uvlc()?;
            }
            decoder_model_info_present = br.read_bit()?;
            if decoder_model_info_present {
                buffer_delay_length_minus_1 = br.read_bits(5)? as usize;
                br.skip_bits(32 + 5 + 5)?;
            }
        }
        let initial_display_delay_present = br.read_bit()?;
        let operating_points_cnt_minus_1 = br.read_bits(5)? as usize;
        let mut level_0 = 0u8;
        let mut tier_0 = 0u8;
        for i in 0..=operating_points_cnt_minus_1 {
            br.skip_bits(12)?; // operating_point_idc
            let level = br.read_bits(5)? as u8;
            let tier = if level > 7 { br.read_bits(1)? as u8 } else { 0 };
            if i == 0 {
                level_0 = level;
                tier_0 = tier;
            }
            if decoder_model_info_present && br.read_bit()? {
                let n = buffer_delay_length_minus_1 + 1;
                br.skip_bits(n * 2 + 1)?;
            }
            if initial_display_delay_present && br.read_bit()? {
                br.skip_bits(4)?; // initial_display_delay_minus_1
            }
        }
        (level_0, tier_0)
    };

    let frame_width_bits_minus_1 = br.read_bits(4)? as usize;
    let frame_height_bits_minus_1 = br.read_bits(4)? as usize;
    br.skip_bits((frame_width_bits_minus_1 + 1) + (frame_height_bits_minus_1 + 1))?;

    let frame_id_numbers_present = if reduced_still { false } else { br.read_bit()? };
    if frame_id_numbers_present {
        br.skip_bits(4 + 3)?; // delta_frame_id_length_minus_2 + additional_frame_id_length_minus_1
    }
    // use_128x128_superblock(1) + enable_filter_intra(1) + enable_intra_edge_filter(1)
    br.skip_bits(3)?;

    if !reduced_still {
        // enable_interintra_compound, enable_masked_compound, enable_warped_motion, enable_dual_filter
        br.skip_bits(4)?;
        let enable_order_hint = br.read_bit()?;
        if enable_order_hint {
            br.skip_bits(2)?; // enable_jnt_comp, enable_ref_frame_mvs
        }
        let seq_force_screen_content_tools = if br.read_bit()? { 2 } else { br.read_bits(1)? };
        if seq_force_screen_content_tools > 0 && !br.read_bit()? {
            // seq_choose_integer_mv == 0 -> seq_force_integer_mv
            br.skip_bits(1)?;
        }
        if enable_order_hint {
            br.skip_bits(3)?; // order_hint_bits_minus_1
        }
    }
    // enable_superres(1) + enable_cdef(1) + enable_restoration(1)
    br.skip_bits(3)?;

    // color_config() (§5.5.2)
    let high_bitdepth = br.read_bit()?;
    let twelve_bit = if seq_profile == 2 && high_bitdepth {
        br.read_bit()?
    } else {
        false
    };
    let monochrome = if seq_profile == 1 {
        false
    } else {
        br.read_bit()?
    };
    let (color_primaries, transfer_characteristics, matrix_coefficients) = if br.read_bit()? {
        (
            br.read_bits(8)? as u8,
            br.read_bits(8)? as u8,
            br.read_bits(8)? as u8,
        )
    } else {
        (2, 2, 2)
    };

    let (chroma_subsampling_x, chroma_subsampling_y, chroma_sample_position) = if monochrome {
        br.skip_bits(1)?; // color_range
        (true, true, 0u8)
    } else if color_primaries == 1 && transfer_characteristics == 13 && matrix_coefficients == 0 {
        (false, false, 0u8)
    } else {
        br.skip_bits(1)?; // color_range
        let (sub_x, sub_y) = match seq_profile {
            0 => (true, true),
            1 => (false, false),
            _ if twelve_bit => {
                let sx = br.read_bit()?;
                let sy = if sx { br.read_bit()? } else { false };
                (sx, sy)
            }
            _ => (true, false),
        };
        let csp = if sub_x && sub_y {
            br.read_bits(2)? as u8
        } else {
            0u8
        };
        (sub_x, sub_y, csp)
    };
    if !monochrome {
        br.skip_bits(1)?; // separate_uv_delta_q
    }
    br.skip_bits(1)?; // film_grain_params_present

    Some(ParsedSeqHeader {
        seq_profile,
        seq_level_idx_0,
        seq_tier_0,
        high_bitdepth,
        twelve_bit,
        monochrome,
        chroma_subsampling_x,
        chroma_subsampling_y,
        chroma_sample_position,
    })
}

/// Extracts the Sequence Header OBU from an AV1 OBU stream and encodes a standard 4-byte + OBU
/// `av1C` box payload for CoreMedia (`kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms`).
pub fn extract_av1c_config(obu_stream: &[u8]) -> Option<Av1ConfigRecord> {
    let mut offset = 0usize;
    while offset < obu_stream.len() {
        let header = obu_stream[offset];
        // Forbidden bit (bit 7) must be zero.
        if header & 0x80 != 0 {
            return None;
        }
        let obu_type = (header >> 3) & 0x0F;
        let has_extension = (header & 0x04) != 0;
        let has_size = (header & 0x02) != 0;
        let mut cursor = offset + 1;
        if has_extension {
            if cursor >= obu_stream.len() {
                return None;
            }
            cursor += 1;
        }
        let payload_len = if has_size {
            let (len, used) = read_leb128(&obu_stream[cursor..])?;
            cursor += used;
            len
        } else {
            obu_stream.len().checked_sub(cursor)?
        };
        let end = cursor.checked_add(payload_len)?;
        if end > obu_stream.len() {
            return None;
        }
        if obu_type == 1 {
            let parsed = parse_av1_sequence_header(&obu_stream[cursor..end])?;
            let mut bytes = Vec::with_capacity(4 + (end - offset));
            // marker=1 (1b) | version=1 (7b)
            bytes.push(0x81);
            // seq_profile(3b) | seq_level_idx_0(5b)
            bytes.push((parsed.seq_profile << 5) | (parsed.seq_level_idx_0 & 0x1F));
            // seq_tier_0(1b) | high_bitdepth(1b) | twelve_bit(1b) | monochrome(1b) |
            // chroma_subsampling_x(1b) | chroma_subsampling_y(1b) | chroma_sample_position(2b)
            bytes.push(
                ((parsed.seq_tier_0 & 1) << 7)
                    | (u8::from(parsed.high_bitdepth) << 6)
                    | (u8::from(parsed.twelve_bit) << 5)
                    | (u8::from(parsed.monochrome) << 4)
                    | (u8::from(parsed.chroma_subsampling_x) << 3)
                    | (u8::from(parsed.chroma_subsampling_y) << 2)
                    | (parsed.chroma_sample_position & 0x03),
            );
            // reserved(3b)=0 | initial_presentation_delay_present(1b)=0 | reserved(4b)=0
            bytes.push(0x00);
            // Exact Sequence Header OBU bytes as `configOBUs`.
            bytes.extend_from_slice(&obu_stream[offset..end]);
            return Some(Av1ConfigRecord {
                seq_profile: parsed.seq_profile,
                seq_level_idx_0: parsed.seq_level_idx_0,
                seq_tier_0: parsed.seq_tier_0,
                high_bitdepth: parsed.high_bitdepth,
                twelve_bit: parsed.twelve_bit,
                monochrome: parsed.monochrome,
                chroma_subsampling_x: parsed.chroma_subsampling_x,
                chroma_subsampling_y: parsed.chroma_subsampling_y,
                chroma_sample_position: parsed.chroma_sample_position,
                bytes,
            });
        }
        offset = end;
    }
    None
}

/// Zero-reorder single-slot output queue (`depth <= 1`): pushing a newly decoded picture evicts
/// any unconsumed stale picture immediately so decode-to-present latency never builds a multi-frame
/// backlog.
#[derive(Debug)]
pub struct ZeroReorderQueue<T> {
    slot: Option<(u64, T)>,
    dropped: u64,
}

impl<T> Default for ZeroReorderQueue<T> {
    fn default() -> Self {
        Self {
            slot: None,
            dropped: 0,
        }
    }
}

impl<T> ZeroReorderQueue<T> {
    /// Stores `frame` stamped with `pts_us`, dropping any older unread frame in the slot and
    /// returning `true` when a stale frame was evicted. Frames strictly older than the currently
    /// queued `pts_us` are discarded immediately so out-of-order callbacks never step backward.
    pub fn push(&mut self, pts_us: u64, frame: T) -> bool {
        if let Some((queued_pts, _)) = &self.slot {
            if pts_us < *queued_pts {
                self.dropped = self.dropped.saturating_add(1);
                return true;
            }
            self.slot = Some((pts_us, frame));
            self.dropped = self.dropped.saturating_add(1);
            return true;
        }
        self.slot = Some((pts_us, frame));
        false
    }

    /// Takes the newest decoded frame, leaving the queue empty.
    pub fn take(&mut self) -> Option<(u64, T)> {
        self.slot.take()
    }

    /// Current occupancy (`0` or `1`).
    pub fn len(&self) -> usize {
        usize::from(self.slot.is_some())
    }

    /// Whether no frame is currently queued.
    pub fn is_empty(&self) -> bool {
        self.slot.is_none()
    }

    /// Total frames dropped due to stale eviction or out-of-order arrival.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

/// macOS `VTDecompressionSession` FFI wrapper (`src/stream/macos_vt.m`).
#[cfg(target_os = "macos")]
pub mod native {
    use std::ffi::c_void;
    use std::sync::{Arc, Mutex};

    use super::{
        VtCodec, VtPixelFormat, ZeroReorderQueue, annex_b_to_length_prefixed, extract_av1c_config,
        extract_h264_parameter_sets, extract_hevc_parameter_sets,
    };

    type VtOutputCallback =
        unsafe extern "C" fn(ctx: *mut c_void, pixel_buffer: *mut c_void, pts_us: u64, status: i32);

    unsafe extern "C" {
        fn nj_vt_create_h264(
            sps: *const *const u8,
            sps_sizes: *const usize,
            sps_count: usize,
            pps: *const *const u8,
            pps_sizes: *const usize,
            pps_count: usize,
            pixel_format: u32,
            require_hw: bool,
            cb: VtOutputCallback,
            cb_ctx: *mut c_void,
        ) -> *mut c_void;

        fn nj_vt_create_hevc(
            vps: *const *const u8,
            vps_sizes: *const usize,
            vps_count: usize,
            sps: *const *const u8,
            sps_sizes: *const usize,
            sps_count: usize,
            pps: *const *const u8,
            pps_sizes: *const usize,
            pps_count: usize,
            pixel_format: u32,
            require_hw: bool,
            cb: VtOutputCallback,
            cb_ctx: *mut c_void,
        ) -> *mut c_void;

        fn nj_vt_create_av1(
            width: i32,
            height: i32,
            av1c: *const u8,
            av1c_len: usize,
            pixel_format: u32,
            require_hw: bool,
            cb: VtOutputCallback,
            cb_ctx: *mut c_void,
        ) -> *mut c_void;

        fn nj_vt_decode(session: *mut c_void, data: *const u8, len: usize, pts_us: u64) -> i32;
        fn nj_vt_release_pixel_buffer(pixel_buffer: *mut c_void);
        fn nj_vt_destroy(session: *mut c_void);
    }

    /// Retained `CVPixelBufferRef` owned by Rust; releases via `CFRelease` on drop.
    pub struct RetainedPixelBuffer {
        raw: *mut c_void,
    }

    // SAFETY: CoreVideo `CVPixelBufferRef` is thread-safe for ownership transfer and `CFRelease`.
    unsafe impl Send for RetainedPixelBuffer {}

    impl RetainedPixelBuffer {
        /// Returns the raw `CVPixelBufferRef` pointer for Metal/AVSampleBufferDisplayLayer handoff.
        pub fn as_ptr(&self) -> *mut c_void {
            self.raw
        }
    }

    impl Drop for RetainedPixelBuffer {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                // SAFETY: `raw` was retained by `nj_vt_*` output callback for this owner.
                unsafe { nj_vt_release_pixel_buffer(self.raw) };
                self.raw = std::ptr::null_mut();
            }
        }
    }

    struct CallbackState {
        queue: Mutex<ZeroReorderQueue<RetainedPixelBuffer>>,
        last_error: Mutex<Option<i32>>,
    }

    unsafe extern "C" fn on_vt_output(
        ctx: *mut c_void,
        pixel_buffer: *mut c_void,
        pts_us: u64,
        status: i32,
    ) {
        if ctx.is_null() {
            if !pixel_buffer.is_null() {
                // SAFETY: release unmatched retained buffer.
                unsafe { nj_vt_release_pixel_buffer(pixel_buffer) };
            }
            return;
        }
        // SAFETY: `ctx` is an `Arc::as_ptr` kept alive by `VtSession` until `nj_vt_destroy`
        // completes `VTDecompressionSessionWaitForAsynchronousFrames` and invalidates the session.
        let state = unsafe { &*(ctx as *const CallbackState) };
        if status != 0 || pixel_buffer.is_null() {
            if let Ok(mut err) = state.last_error.lock() {
                *err = Some(status);
            }
            if !pixel_buffer.is_null() {
                // SAFETY: release buffer on error status.
                unsafe { nj_vt_release_pixel_buffer(pixel_buffer) };
            }
            return;
        }
        let retained = RetainedPixelBuffer { raw: pixel_buffer };
        if let Ok(mut queue) = state.queue.lock() {
            let _ = queue.push(pts_us, retained);
        }
    }

    /// Live `VTDecompressionSession` handle paired with a depth-1 zero-reorder output slot.
    pub struct VtSession {
        raw: *mut c_void,
        codec: VtCodec,
        state: Arc<CallbackState>,
    }

    // SAFETY: `VtSession` serializes calls on the decoder thread; the async callback only locks
    // `state`.
    unsafe impl Send for VtSession {}

    impl VtSession {
        /// Creates a direct VideoToolbox session from an initial IDR/keyframe bitstream.
        pub fn from_keyframe(
            codec: VtCodec,
            width: i32,
            height: i32,
            bitstream: &[u8],
            pixel_format: VtPixelFormat,
            require_hw: bool,
        ) -> Result<Self, String> {
            let state = Arc::new(CallbackState {
                queue: Mutex::new(ZeroReorderQueue::default()),
                last_error: Mutex::new(None),
            });
            let ctx = Arc::as_ptr(&state) as *mut c_void;
            let fourcc = pixel_format.fourcc();
            let raw = match codec {
                VtCodec::H264 => {
                    let sets = extract_h264_parameter_sets(bitstream);
                    if !sets.is_complete() {
                        return Err("H.264 keyframe missing SPS/PPS parameter sets".into());
                    }
                    let sps_ptrs: Vec<*const u8> = sets.sps.iter().map(|v| v.as_ptr()).collect();
                    let sps_lens: Vec<usize> = sets.sps.iter().map(Vec::len).collect();
                    let pps_ptrs: Vec<*const u8> = sets.pps.iter().map(|v| v.as_ptr()).collect();
                    let pps_lens: Vec<usize> = sets.pps.iter().map(Vec::len).collect();
                    // SAFETY: pointer slices remain valid for the duration of `nj_vt_create_h264`;
                    // `state` outlives `raw` because `Drop` destroys `raw` first.
                    unsafe {
                        nj_vt_create_h264(
                            sps_ptrs.as_ptr(),
                            sps_lens.as_ptr(),
                            sps_ptrs.len(),
                            pps_ptrs.as_ptr(),
                            pps_lens.as_ptr(),
                            pps_ptrs.len(),
                            fourcc,
                            require_hw,
                            on_vt_output,
                            ctx,
                        )
                    }
                }
                VtCodec::Hevc => {
                    let sets = extract_hevc_parameter_sets(bitstream);
                    if !sets.is_complete() {
                        return Err("HEVC keyframe missing VPS/SPS/PPS parameter sets".into());
                    }
                    let vps_ptrs: Vec<*const u8> = sets.vps.iter().map(|v| v.as_ptr()).collect();
                    let vps_lens: Vec<usize> = sets.vps.iter().map(Vec::len).collect();
                    let sps_ptrs: Vec<*const u8> = sets.sps.iter().map(|v| v.as_ptr()).collect();
                    let sps_lens: Vec<usize> = sets.sps.iter().map(Vec::len).collect();
                    let pps_ptrs: Vec<*const u8> = sets.pps.iter().map(|v| v.as_ptr()).collect();
                    let pps_lens: Vec<usize> = sets.pps.iter().map(Vec::len).collect();
                    // SAFETY: pointer slices remain valid during session creation; `state` outlives `raw`.
                    unsafe {
                        nj_vt_create_hevc(
                            vps_ptrs.as_ptr(),
                            vps_lens.as_ptr(),
                            vps_ptrs.len(),
                            sps_ptrs.as_ptr(),
                            sps_lens.as_ptr(),
                            sps_ptrs.len(),
                            pps_ptrs.as_ptr(),
                            pps_lens.as_ptr(),
                            pps_ptrs.len(),
                            fourcc,
                            require_hw,
                            on_vt_output,
                            ctx,
                        )
                    }
                }
                VtCodec::Av1 => {
                    let av1c = extract_av1c_config(bitstream)
                        .ok_or_else(|| "AV1 keyframe missing Sequence Header OBU".to_owned())?;
                    // SAFETY: `av1c.bytes` stays alive across `nj_vt_create_av1`; `state` outlives `raw`.
                    unsafe {
                        nj_vt_create_av1(
                            width,
                            height,
                            av1c.bytes.as_ptr(),
                            av1c.bytes.len(),
                            fourcc,
                            require_hw,
                            on_vt_output,
                            ctx,
                        )
                    }
                }
            };
            if raw.is_null() {
                return Err(format!("VTDecompressionSessionCreate failed for {codec:?}"));
            }
            Ok(Self { raw, codec, state })
        }

        /// Submits one Annex-B (H.264/HEVC) or OBU (AV1) access unit for real-time hardware decode.
        pub fn decode(&mut self, bitstream: &[u8], pts_us: u64) -> Result<(), String> {
            let owned;
            let payload = match self.codec {
                VtCodec::Av1 => bitstream,
                VtCodec::H264 | VtCodec::Hevc => {
                    owned = annex_b_to_length_prefixed(self.codec, bitstream, true)
                        .map_err(str::to_owned)?;
                    owned.as_slice()
                }
            };
            // SAFETY: `self.raw` is a live session and `payload` is valid for the duration of the call.
            let status = unsafe { nj_vt_decode(self.raw, payload.as_ptr(), payload.len(), pts_us) };
            if status != 0 {
                return Err(format!("VTDecompressionSessionDecodeFrame status {status}"));
            }
            Ok(())
        }

        /// Takes the latest decoded `CVPixelBufferRef` from the zero-reorder queue.
        pub fn take_latest(&self) -> Option<(u64, RetainedPixelBuffer)> {
            self.state.queue.lock().ok()?.take()
        }

        /// Returns and clears the most recent asynchronous decode error status, if any.
        pub fn take_last_error(&self) -> Option<i32> {
            self.state.last_error.lock().ok()?.take()
        }
    }

    impl Drop for VtSession {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                // SAFETY: `nj_vt_destroy` waits for pending async callbacks and invalidates the
                // session before `self.state` is dropped.
                unsafe { nj_vt_destroy(self.raw) };
                self.raw = std::ptr::null_mut();
            }
        }
    }
}
