//! Audio passthrough of the 3.0 audio extension: the codec a client's ANNOUNCE picked, PCM's
//! s16le packets and the RTP pieces of an AC3 or E-AC3 frame. `rubylight_protocol::audio_ext`
//! defines the wire; the AC3 and E-AC3 encoder is FFmpeg's (`butterpollo_win_graphics::ffmpeg`).
//!
//! Also implements Vibeshine PR #430 / Vibepollo `x-ss-audio-codec-offer`/`accept` negotiation
//! and client-selected Dolby AC-3 / E-AC-3 quality bitrates and CBC packet sizing bounds.
use anyhow::{Result, bail};
use rubylight_protocol::audio_ext::{self, CHUNK_BYTES, ChunkHeader};

/// Maximum plaintext byte size of a single unchunked Dolby AC-3 / E-AC-3 audio frame
/// (`audio_transport_policy.h`, Vibeshine PR #430): 640 kbps 32 ms AC-3 is 2,560 bytes.
pub const MAX_DOLBY_PACKET_SIZE: usize = 2560;

/// AES-CBC PKCS#7 ciphertext length for a `plain_size`-byte audio payload (`((n / 16) + 1) * 16`).
pub const fn audio_cbc_ciphertext_size(plain_size: usize) -> usize {
    ((plain_size / 16) + 1) * 16
}

/// Largest encrypted unchunked Dolby payload buffer (`2560 + 16 = 2576` bytes).
pub const MAX_AUDIO_PACKET_BUFFER_SIZE: usize = audio_cbc_ciphertext_size(MAX_DOLBY_PACKET_SIZE);

/// Whether an unchunked Dolby frame fits within [`MAX_DOLBY_PACKET_SIZE`].
pub const fn audio_packet_fits(plain_size: usize) -> bool {
    plain_size > 0 && plain_size <= MAX_DOLBY_PACKET_SIZE
}

/// `a=x-ss-audio-codec-offer` attribute name for Vibepollo / Vibeshine Dolby negotiation.
pub const SS_OFFER_ATTRIBUTE: &str = "x-ss-audio-codec-offer";
/// `a=x-ss-audio-codec-accept` attribute name sent by clients in RTSP ANNOUNCE.
pub const SS_ACCEPT_ATTRIBUTE: &str = "x-ss-audio-codec-accept";
/// RTSP ANNOUNCE response header naming the host-confirmed audio codec (`AC3`, `EAC3`, or `Opus`).
pub const SS_CONFIRM_HEADER: &str = "X-SS-Audio-Codec";
/// RTSP ANNOUNCE attribute & confirmation header for client-selected audio quality (`0` or `1`).
pub const AUDIO_QUALITY_HEADER: &str = "x-nv-audio.surround.AudioQuality";

/// What a stream's audio thread sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Opus,
    Pcm,
    Ac3,
    Eac3,
}

impl Codec {
    /// The codec of an ANNOUNCE's `x-rl-audio.codec` (0 or Opus keeps stock Opus), refused
    /// when it can't carry `channels`.
    pub fn from_announce(bits: u8, channels: u8) -> Result<Self> {
        let codec = match bits {
            0 | audio_ext::CODEC_OPUS => Self::Opus,
            audio_ext::CODEC_PCM => Self::Pcm,
            audio_ext::CODEC_AC3 => Self::Ac3,
            audio_ext::CODEC_EAC3 => Self::Eac3,
            other => bail!("the client picked unknown audio codec {other}"),
        };
        if !audio_ext::channels_fit(bits, channels) {
            bail!("{} cannot carry {channels} audio channels", codec.name());
        }
        Ok(codec)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Opus => "Opus",
            Self::Pcm => "PCM",
            Self::Ac3 => "Dolby Digital (AC3)",
            Self::Eac3 => "Dolby Digital Plus (E-AC3)",
        }
    }

    /// Wire token for `X-SS-Audio-Codec` confirmation headers (`"AC3"`, `"EAC3"`, `"Opus"`, `"PCM"`).
    pub fn ss_wire_name(self) -> &'static str {
        match self {
            Self::Opus => "Opus",
            Self::Pcm => "PCM",
            Self::Ac3 => "AC3",
            Self::Eac3 => "EAC3",
        }
    }

    /// True for Dolby AC-3 or E-AC-3 passthrough.
    pub fn is_dolby(self) -> bool {
        matches!(self, Self::Ac3 | Self::Eac3)
    }

    /// Milliseconds of audio each RTP timestamp step covers: the packet duration Opus
    /// negotiated, PCM's fixed packet for `channels`, or one 32 ms AC3 frame.
    pub fn packet_ms(self, channels: u8, opus_ms: u8) -> Result<u8> {
        Ok(match self {
            Self::Opus => opus_ms,
            Self::Pcm => match audio_ext::pcm_packet_ms(channels) {
                Some(ms) => ms,
                None => bail!("PCM cannot carry {channels} audio channels"),
            },
            Self::Ac3 | Self::Eac3 => (audio_ext::AC3_FRAME_SAMPLES / 48) as u8,
        })
    }

    /// The AC3 or E-AC3 high-quality bitrate for `channels`; `None` for Opus and PCM.
    pub fn bitrate(self, channels: u8) -> Option<u32> {
        self.bitrate_for_quality(channels, true, false)
    }

    /// The AC3 or E-AC3 bitrate for `channels` and client-selected `high_quality`
    /// (`x-nv-audio.surround.AudioQuality`), accounting for Vibeshine PR #430's unchunked
    /// `x-ss-audio` single-packet budget (`384k` / `192k` for 5.1 E-AC-3) vs Rubylight's chunked
    /// passthrough (`768k` / `384k` for 5.1 E-AC-3).
    pub fn bitrate_for_quality(
        self,
        channels: u8,
        high_quality: bool,
        unchunked: bool,
    ) -> Option<u32> {
        match (self, channels) {
            (Self::Ac3, 2) => Some(if high_quality { 192_000 } else { 128_000 }),
            (Self::Ac3, 6) => Some(if high_quality { 640_000 } else { 384_000 }),
            (Self::Eac3, 2) => Some(if high_quality { 192_000 } else { 128_000 }),
            (Self::Eac3, 6) if unchunked => Some(if high_quality { 384_000 } else { 192_000 }),
            (Self::Eac3, 6) => Some(if high_quality { 768_000 } else { 384_000 }),
            (Self::Eac3, 8) if !unchunked => Some(if high_quality { 1_024_000 } else { 512_000 }),
            _ => None,
        }
    }
}

/// Formats `a=x-ss-audio-codec-offer` for probed `dolby_bits` and `channels` (stereo or 5.1 only).
pub fn ss_audio_codec_offer(dolby_bits: u8, channels: u8) -> Option<&'static str> {
    if !matches!(channels, 2 | 6) {
        return None;
    }
    let ac3 = dolby_bits & audio_ext::CODEC_AC3 != 0;
    let eac3 = dolby_bits & audio_ext::CODEC_EAC3 != 0;
    match (eac3, ac3) {
        (true, true) => Some("EAC3|AC3"),
        (true, false) => Some("EAC3"),
        (false, true) => Some("AC3"),
        (false, false) => None,
    }
}

/// Picks the best mutually supported Dolby codec bit from a client's `x-ss-audio-codec-accept`
/// value (single token or `|`/` `,`-separated list, case-insensitive; E-AC-3 preferred when both
/// are accepted and probed) for stereo or 5.1 launches.
pub fn pick_ss_accept(accept: &str, offered_dolby_bits: u8, channels: u8) -> Option<u8> {
    if !matches!(channels, 2 | 6) || accept.len() > 256 {
        return None;
    }
    let mut accepted = 0u8;
    for token in accept
        .split(['|', ',', ' ', '\t'])
        .filter(|t| !t.is_empty())
        .take(16)
    {
        if token.eq_ignore_ascii_case("EAC3") {
            accepted |= audio_ext::CODEC_EAC3;
        } else if token.eq_ignore_ascii_case("AC3") {
            accepted |= audio_ext::CODEC_AC3;
        }
    }
    let common = accepted & offered_dolby_bits;
    if common & audio_ext::CODEC_EAC3 != 0 {
        Some(audio_ext::CODEC_EAC3)
    } else if common & audio_ext::CODEC_AC3 != 0 {
        Some(audio_ext::CODEC_AC3)
    } else {
        None
    }
}

/// Applies third-party `x-ss-audio-codec-accept` negotiation and the legacy stereo-Opus
/// `Host: 0.0.0.0` quality heuristic to `n`, preserving client-selected Dolby `AudioQuality`
/// (Vibeshine PR #430).
pub fn apply_announce_audio(
    n: &mut crate::rtsp::Negotiated,
    offered_dolby_bits: u8,
    launch_channels: u8,
    host_header: Option<&str>,
) {
    if n.audio_codec == 0
        && n.audio_channels == launch_channels
        && let Some(accept) = n.ss_audio_codec_accept.as_deref()
        && let Some(bit) = pick_ss_accept(accept, offered_dolby_bits, n.audio_channels)
    {
        n.audio_codec = bit;
        n.audio_unchunked = true;
    }
    let is_opus = n.audio_codec == 0 || n.audio_codec == audio_ext::CODEC_OPUS;
    if is_opus
        && n.audio_channels == 2
        && let Some(host) = host_header
    {
        n.audio_quality = !host.contains("0.0.0.0");
    }
}

/// Returns RTSP `ANNOUNCE` confirmation headers for `n`: emits `x-nv-audio.surround.AudioQuality`
/// and `X-SS-Audio-Codec` for negotiated Dolby (and `X-SS-Audio-Codec: Opus` on `x-ss-audio`
/// fallback), and zero extra headers for legacy Opus/PCM streams.
pub fn announce_response_headers(n: &crate::rtsp::Negotiated) -> Vec<(&'static str, String)> {
    let mut headers = Vec::new();
    if let Ok(codec) = Codec::from_announce(n.audio_codec, n.audio_channels) {
        if codec.is_dolby() {
            headers.push((
                AUDIO_QUALITY_HEADER,
                if n.audio_quality { "1" } else { "0" }.to_owned(),
            ));
            if n.audio_unchunked || n.ss_audio_codec_accept.is_some() {
                headers.push((SS_CONFIRM_HEADER, codec.ss_wire_name().to_owned()));
            }
        } else if n.ss_audio_codec_accept.is_some() {
            headers.push((SS_CONFIRM_HEADER, "Opus".to_owned()));
        }
    }
    headers
}

/// Interleaved samples as PCM's s16le, clamped to full scale.
pub fn pcm_s16le(samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    pcm_s16le_into(samples, &mut out);
    out
}

/// [`pcm_s16le`] writing into `out` (emptied first), reusing its buffer across packets.
pub fn pcm_s16le_into(samples: &[f32], out: &mut Vec<u8>) {
    out.clear();
    out.reserve(samples.len() * 2);
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
}

/// The RTP payloads of one AC3 or E-AC3 frame: [`CHUNK_BYTES`] of it behind each
/// [`ChunkHeader`], the last zero-padded to the same size.
pub fn chunks(frame: &[u8], frame_index: u16) -> Vec<Vec<u8>> {
    let mut out = Vec::with_capacity(audio_ext::chunks_for(frame.len()));
    let count = chunks_into(frame, frame_index, &mut out);
    out.truncate(count);
    out
}

/// [`chunks`] reusing the chunk buffers in `out` and returning how many chunks were filled.
pub fn chunks_into(frame: &[u8], frame_index: u16, out: &mut Vec<Vec<u8>>) -> usize {
    let count = audio_ext::chunks_for(frame.len());
    if out.len() < count {
        out.resize_with(count, || Vec::with_capacity(audio_ext::CHUNK_PAYLOAD_BYTES));
    }
    for (index, (piece, payload)) in frame.chunks(CHUNK_BYTES).zip(out.iter_mut()).enumerate() {
        let header = ChunkHeader {
            first: index == 0,
            last: index + 1 == count,
            frame_index,
        };
        payload.clear();
        payload.extend_from_slice(&header.encode());
        payload.extend_from_slice(piece);
        payload.resize(audio_ext::CHUNK_PAYLOAD_BYTES, 0);
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announce_picks_a_codec_only_for_channels_it_carries() {
        assert_eq!(Codec::from_announce(0, 12).unwrap(), Codec::Opus);
        assert_eq!(Codec::from_announce(1, 2).unwrap(), Codec::Opus);
        assert_eq!(Codec::from_announce(2, 12).unwrap(), Codec::Pcm);
        assert_eq!(Codec::from_announce(4, 6).unwrap(), Codec::Ac3);
        assert_eq!(Codec::from_announce(8, 8).unwrap(), Codec::Eac3);
        for (bits, channels) in [(4, 8), (8, 12), (2, 4), (3, 2), (16, 2)] {
            assert!(
                Codec::from_announce(bits, channels).is_err(),
                "{bits} {channels}"
            );
        }
    }

    #[test]
    fn each_codec_steps_the_timestamp_by_its_own_packet() {
        assert_eq!(Codec::Opus.packet_ms(6, 10).unwrap(), 10);
        for (channels, ms) in [(2, 5), (6, 2), (8, 1), (12, 1)] {
            assert_eq!(Codec::Pcm.packet_ms(channels, 5).unwrap(), ms);
        }
        assert_eq!(Codec::Ac3.packet_ms(6, 5).unwrap(), 32);
        assert_eq!(Codec::Eac3.packet_ms(2, 20).unwrap(), 32);
        assert_eq!(Codec::Ac3.bitrate(6), Some(640_000));
        assert_eq!(Codec::Eac3.bitrate(8), Some(1_024_000));
        assert_eq!(Codec::Ac3.bitrate(8), None);
        assert_eq!(Codec::Pcm.bitrate(2), None);
    }

    #[test]
    fn pcm_is_clamped_little_endian_s16() {
        let bytes = pcm_s16le(&[0.0, 1.0, -1.0, 2.0, -2.0, 0.5, f32::NAN]);
        let values: Vec<i16> = bytes
            .chunks(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        assert_eq!(values, [0, 32767, -32767, 32767, -32767, 16384, 0]);
        let packet = vec![0.25; 48 * 2 * 6];
        assert_eq!(
            pcm_s16le(&packet).len(),
            audio_ext::pcm_packet_bytes(6).unwrap()
        );
    }

    #[test]
    fn a_frame_splits_into_equal_chunks_that_reassemble_it() {
        let frame: Vec<u8> = (0..2560u32).map(|byte| byte as u8).collect();
        let pieces = chunks(&frame, 0xFFFF);
        assert_eq!(pieces.len(), 3);
        let mut joined = Vec::new();
        for (index, piece) in pieces.iter().enumerate() {
            assert_eq!(piece.len(), audio_ext::CHUNK_PAYLOAD_BYTES);
            let header = ChunkHeader::decode(piece).unwrap();
            assert_eq!(
                (header.first, header.last, header.frame_index),
                (index == 0, index == 2, 0xFFFF)
            );
            joined.extend_from_slice(&piece[audio_ext::CHUNK_HEADER_BYTES..]);
        }
        assert_eq!(&joined[..frame.len()], &frame[..]);
        assert!(joined[frame.len()..].iter().all(|&byte| byte == 0));
        let single = chunks(&frame[..1024], 7);
        let header = ChunkHeader::decode(&single[0]).unwrap();
        assert!(single.len() == 1 && header.first && header.last);
    }

    #[test]
    fn dolby_quality_bitrates_and_transport_bounds_match_vibeshine_pr430() {
        assert_eq!(MAX_DOLBY_PACKET_SIZE, 2560);
        assert_eq!(audio_cbc_ciphertext_size(2560), 2576);
        assert_eq!(MAX_AUDIO_PACKET_BUFFER_SIZE, 2576);
        assert_eq!(audio_cbc_ciphertext_size(0), 16);
        assert_eq!(audio_cbc_ciphertext_size(15), 16);
        assert_eq!(audio_cbc_ciphertext_size(16), 32);
        assert!(!audio_packet_fits(0));
        assert!(audio_packet_fits(2560));
        assert!(!audio_packet_fits(2561));

        // Stereo AC3 / E-AC3: 192k HQ / 128k std.
        assert_eq!(
            Codec::Ac3.bitrate_for_quality(2, true, false),
            Some(192_000)
        );
        assert_eq!(
            Codec::Ac3.bitrate_for_quality(2, false, false),
            Some(128_000)
        );
        assert_eq!(
            Codec::Eac3.bitrate_for_quality(2, true, true),
            Some(192_000)
        );
        assert_eq!(
            Codec::Eac3.bitrate_for_quality(2, false, true),
            Some(128_000)
        );
        // 5.1 AC3: 640k HQ / 384k std.
        assert_eq!(Codec::Ac3.bitrate_for_quality(6, true, true), Some(640_000));
        assert_eq!(
            Codec::Ac3.bitrate_for_quality(6, false, true),
            Some(384_000)
        );
        // 5.1 E-AC3: 384k/192k unchunked (Vibeshine PR #430), 768k/384k chunked (Rubylight).
        assert_eq!(
            Codec::Eac3.bitrate_for_quality(6, true, true),
            Some(384_000)
        );
        assert_eq!(
            Codec::Eac3.bitrate_for_quality(6, false, true),
            Some(192_000)
        );
        assert_eq!(
            Codec::Eac3.bitrate_for_quality(6, true, false),
            Some(768_000)
        );
        assert_eq!(
            Codec::Eac3.bitrate_for_quality(6, false, false),
            Some(384_000)
        );
        // 7.1 E-AC3 only over Rubylight chunked transport.
        assert_eq!(
            Codec::Eac3.bitrate_for_quality(8, true, false),
            Some(1_024_000)
        );
        assert_eq!(
            Codec::Eac3.bitrate_for_quality(8, false, false),
            Some(512_000)
        );
        assert_eq!(Codec::Eac3.bitrate_for_quality(8, true, true), None);
    }

    #[test]
    fn announce_audio_preserves_dolby_quality_and_confirms_headers() {
        let both = audio_ext::CODEC_AC3 | audio_ext::CODEC_EAC3;
        assert_eq!(ss_audio_codec_offer(both, 6), Some("EAC3|AC3"));
        assert_eq!(ss_audio_codec_offer(audio_ext::CODEC_AC3, 2), Some("AC3"));
        assert_eq!(ss_audio_codec_offer(both, 8), None);
        assert_eq!(
            pick_ss_accept("ac3|eac3", both, 6),
            Some(audio_ext::CODEC_EAC3)
        );
        assert_eq!(
            pick_ss_accept("AC3", audio_ext::CODEC_AC3, 2),
            Some(audio_ext::CODEC_AC3)
        );
        assert_eq!(pick_ss_accept("EAC3", audio_ext::CODEC_AC3, 6), None);

        // Stereo Dolby with Host: 0.0.0.0 must preserve explicit AudioQuality:1.
        let mut dolby_ss = crate::rtsp::Negotiated {
            audio_channels: 2,
            audio_quality: true,
            ss_audio_codec_accept: Some("AC3".into()),
            ..Default::default()
        };
        apply_announce_audio(&mut dolby_ss, both, 2, Some("0.0.0.0"));
        assert_eq!(dolby_ss.audio_codec, audio_ext::CODEC_AC3);
        assert!(dolby_ss.audio_unchunked);
        assert!(dolby_ss.audio_quality);
        assert_eq!(
            announce_response_headers(&dolby_ss),
            vec![
                (AUDIO_QUALITY_HEADER, "1".into()),
                (SS_CONFIRM_HEADER, "AC3".into()),
            ]
        );

        // Stereo Dolby with explicit AudioQuality:0 stays 0 even with normal Host header.
        let mut dolby_std = crate::rtsp::Negotiated {
            audio_channels: 2,
            audio_quality: false,
            audio_codec: audio_ext::CODEC_EAC3,
            ..Default::default()
        };
        apply_announce_audio(&mut dolby_std, both, 2, Some("192.168.1.5"));
        assert!(!dolby_std.audio_quality);
        assert_eq!(
            announce_response_headers(&dolby_std),
            vec![(AUDIO_QUALITY_HEADER, "0".into())]
        );

        // Fallback to Opus when x-ss-audio-codec-accept is unavailable emits X-SS-Audio-Codec: Opus only.
        let mut fallback = crate::rtsp::Negotiated {
            audio_channels: 6,
            audio_quality: true,
            ss_audio_codec_accept: Some("EAC3".into()),
            ..Default::default()
        };
        apply_announce_audio(&mut fallback, 0, 6, Some("192.168.1.5"));
        assert_eq!(fallback.audio_codec, 0);
        assert!(!fallback.audio_unchunked);
        assert_eq!(
            announce_response_headers(&fallback),
            vec![(SS_CONFIRM_HEADER, "Opus".into())]
        );

        // Legacy Opus keeps Host: 0.0.0.0 heuristic and emits zero extra headers.
        let mut opus = crate::rtsp::Negotiated {
            audio_channels: 2,
            audio_quality: false,
            ..Default::default()
        };
        apply_announce_audio(&mut opus, both, 2, Some("192.168.1.5"));
        assert!(opus.audio_quality);
        assert!(announce_response_headers(&opus).is_empty());
    }
}
