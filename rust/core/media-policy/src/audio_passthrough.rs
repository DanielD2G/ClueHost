//! Audio passthrough of the 3.0 audio extension: the codec a client's ANNOUNCE picked, PCM's
//! s16le packets and the RTP pieces of an AC3 or E-AC3 frame. `rubylight_protocol::audio_ext`
//! defines the wire; the AC3 and E-AC3 encoder is FFmpeg's (`butterpollo_win_graphics::ffmpeg`).
//!
//! Hi-Res PCM ([`PcmFormat`]: 16- or 24-bit up to 176.4 kHz, 96 kHz for 7.1 and 7.1.4) only for
//! a client that announced a format the host offered ([`pcm_format_from_announce`]), and the
//! loss-gated audio redundancy policy ([`AudioRedundancy`], [`AudioRedundancyMode::Auto`]) only
//! for a client that takes repeated packets. The formats and the 5 % audio budget follow
//! Punktfunk (`punktfunk-core/src/audio/pcm.rs` and `audio/layout.rs`, Copyright (c) 2026
//! unom - Enrico Bühler, used under MIT; <https://github.com/punktfunk/punktfunk>).
use anyhow::{Result, bail};
use rubylight_protocol::audio_ext::{self, CHUNK_BYTES, ChunkHeader};
use std::time::{Duration, Instant};

pub use rubylight_protocol::audio_ext::PcmFormat;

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

    /// The AC3 or E-AC3 bitrate for `channels`; `None` for Opus and PCM.
    pub fn bitrate(self, channels: u8) -> Option<u32> {
        let table = match self {
            Self::Ac3 => audio_ext::AC3_BITRATES,
            Self::Eac3 => audio_ext::EAC3_BITRATES,
            Self::Opus | Self::Pcm => return None,
        };
        table
            .iter()
            .find(|(count, _)| *count == channels)
            .map(|(_, bitrate)| *bitrate)
    }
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

/// Symmetric 24-bit full scale: the most negative code stays unused, as in [`pcm_s16le`].
const S24_FULL_SCALE: f32 = 8_388_607.0;

/// Interleaved samples as 24-bit little-endian PCM (three bytes a sample), clamped to full
/// scale, written into `out` (emptied first).
pub fn pcm_s24le_into(samples: &[f32], out: &mut Vec<u8>) {
    out.clear();
    out.reserve(samples.len() * 3);
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * S24_FULL_SCALE).round() as i32;
        out.extend_from_slice(&value.to_le_bytes()[..3]);
    }
}

/// Interleaved samples at `format`'s depth, written into `out` (emptied first).
pub fn pcm_into(samples: &[f32], format: PcmFormat, out: &mut Vec<u8>) {
    if format.bits == audio_ext::PCM_BITS_24 {
        pcm_s24le_into(samples, out);
    } else {
        pcm_s16le_into(samples, out);
    }
}

/// The PCM format of a stream whose client picked PCM, from its ANNOUNCE's
/// `x-rl-audio.pcmFormat` (`announced`). Absent keeps legacy 48 kHz s16le (`None`). A format is
/// refused when the host offered no Hi-Res PCM (`offer` is `None`), when it asks more than the
/// offer, or when it cannot carry `channels` (7.1 and 7.1.4 stop at 96 kHz).
pub fn pcm_format_from_announce(
    announced: Option<&str>,
    channels: u8,
    offer: Option<PcmFormat>,
) -> Result<Option<PcmFormat>> {
    let attribute = audio_ext::PCM_FORMAT_ANNOUNCE_ATTRIBUTE;
    let Some(text) = announced else {
        return Ok(None);
    };
    let Some(format) = PcmFormat::parse(text) else {
        bail!("invalid {attribute} {text:?}");
    };
    let Some(offer) = offer else {
        bail!("{attribute} {text} was not offered");
    };
    if !offer.covers(&format) {
        bail!("{attribute} {text} exceeds the offered {}", offer.to_attr());
    }
    if !format.fits(channels) {
        bail!("{attribute} {text} cannot carry {channels} audio channels");
    }
    Ok(Some(format))
}

/// How a PCM stream fills its packets: the sample frames in each and what the RTP timestamp
/// steps by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PcmPacketing {
    /// Sample frames (one sample for each channel) per packet.
    pub frames: usize,
    /// The RTP timestamp step: milliseconds for legacy PCM, sample frames for Hi-Res.
    pub timestamp_step: u32,
}

/// The packets of a PCM stream of `channels`: legacy PCM's [`audio_ext::pcm_packet_ms`] of
/// 48 kHz samples stepping by milliseconds, or a Hi-Res format's
/// [`PcmFormat::frames_per_packet`] stepping by frames.
pub fn pcm_packeting(format: Option<PcmFormat>, channels: u8) -> Result<PcmPacketing> {
    match format {
        None => match audio_ext::pcm_packet_ms(channels) {
            Some(ms) => Ok(PcmPacketing {
                frames: 48 * usize::from(ms),
                timestamp_step: u32::from(ms),
            }),
            None => bail!("PCM cannot carry {channels} audio channels"),
        },
        Some(format) => match format.frames_per_packet(channels) {
            Some(frames) => Ok(PcmPacketing {
                frames,
                timestamp_step: frames as u32,
            }),
            None => bail!(
                "PCM {} cannot carry {channels} audio channels",
                format.to_attr()
            ),
        },
    }
}

/// When a stream repeats its audio packets for a client that takes them
/// (`x-rl-audio.redundancy:1`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioRedundancyMode {
    /// Never: each packet once, as Moonlight sends it.
    #[default]
    Off,
    /// Always, while the client takes repeats.
    On,
    /// While the client reports audio loss and the repeat fits the stream's audio budget.
    Auto,
}

impl AudioRedundancyMode {
    /// A setting's spelling; `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "off" | "false" | "0" => Some(Self::Off),
            "on" | "true" | "1" => Some(Self::On),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }
}

/// Loss-gated audio redundancy: whether the audio packetizer repeats each packet
/// ([`crate::packet::AudioPacketizer::set_redundant`]).
///
/// [`AudioRedundancyMode::Auto`] engages when a [`Self::WINDOW`] of the client's reports lost at
/// least [`Self::ENGAGE_PERMILLE`] of its packets, and lets go after [`Self::RELEASE_AFTER`]
/// without loss. A repeat doubles the audio rate, so Auto stays off unless that fits
/// [`Self::BUDGET_PERCENT`] of the video bitrate: audio rides outside bitrate adaptation.
/// Nothing engages for a client that did not say it takes repeats.
#[derive(Clone, Debug)]
pub struct AudioRedundancy {
    mode: AudioRedundancyMode,
    client_takes_repeats: bool,
    fits_budget: bool,
    active: bool,
    window_start: Option<Instant>,
    received: u64,
    lost: u64,
    last_loss: Option<Instant>,
}

impl AudioRedundancy {
    /// How long loss is counted before Auto decides.
    pub const WINDOW: Duration = Duration::from_secs(2);
    /// Lost packets per thousand in a window that engage Auto: 1 %.
    pub const ENGAGE_PERMILLE: u64 = 10;
    /// How long Auto stays engaged after the last loss.
    pub const RELEASE_AFTER: Duration = Duration::from_secs(30);
    /// The share of the video bitrate audio, repeat included, may take.
    pub const BUDGET_PERCENT: u32 = 5;
    /// The budget's floor in kbit/s, so a low video bitrate still affords a repeated Opus stream.
    pub const BUDGET_FLOOR_KBPS: u32 = 96;

    /// The policy of one stream. `audio_kbps` and `video_kbps` are its bitrates.
    pub fn new(
        mode: AudioRedundancyMode,
        client_takes_repeats: bool,
        audio_kbps: u32,
        video_kbps: u32,
    ) -> Self {
        let budget = (video_kbps / 100 * Self::BUDGET_PERCENT).max(Self::BUDGET_FLOOR_KBPS);
        Self {
            mode,
            client_takes_repeats,
            fits_budget: audio_kbps.saturating_mul(2) <= budget,
            active: false,
            window_start: None,
            received: 0,
            lost: 0,
            last_loss: None,
        }
    }

    /// Whether this stream can repeat packets at all.
    pub fn allowed(&self) -> bool {
        match self.mode {
            AudioRedundancyMode::Off => false,
            AudioRedundancyMode::On => self.client_takes_repeats,
            AudioRedundancyMode::Auto => self.client_takes_repeats && self.fits_budget,
        }
    }

    /// Whether the packetizer repeats packets now.
    pub fn active(&self) -> bool {
        match self.mode {
            AudioRedundancyMode::Auto => self.allowed() && self.active,
            _ => self.allowed(),
        }
    }

    /// One loss report from the client: `received` packets arrived and `lost` did not since
    /// the last. Returns whether the packetizer repeats packets from now on.
    pub fn report(&mut self, now: Instant, received: u32, lost: u32) -> bool {
        if self.mode != AudioRedundancyMode::Auto || !self.allowed() {
            return self.active();
        }
        let start = *self.window_start.get_or_insert(now);
        self.received += u64::from(received);
        self.lost += u64::from(lost);
        if lost > 0 && self.active {
            self.last_loss = Some(now);
        }
        if now.saturating_duration_since(start) >= Self::WINDOW {
            let total = self.received + self.lost;
            if total > 0 && self.lost * 1000 >= Self::ENGAGE_PERMILLE * total {
                self.active = true;
                self.last_loss = Some(now);
            }
            self.window_start = Some(now);
            self.received = 0;
            self.lost = 0;
        }
        if self.active
            && self
                .last_loss
                .is_some_and(|at| now.saturating_duration_since(at) >= Self::RELEASE_AFTER)
        {
            self.active = false;
        }
        self.active()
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
    fn twenty_four_bit_pcm_is_clamped_little_endian_and_round_trips() {
        let mut bytes = Vec::new();
        pcm_s24le_into(&[0.0, 1.0, -1.0, 0.5, 2.0, -2.0, f32::NAN], &mut bytes);
        assert_eq!(bytes.len(), 7 * 3);
        let values: Vec<i32> = bytes
            .chunks(3)
            .map(|c| i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8)
            .collect();
        assert_eq!(
            values,
            [
                0, 8_388_607, -8_388_607, 4_194_304, 8_388_607, -8_388_607, 0
            ]
        );
        // Every code survives samples -> wire -> samples -> wire unchanged.
        let codes: Vec<i32> = (-8_388_607..=8_388_607).step_by(4099).collect();
        let samples: Vec<f32> = codes.iter().map(|&c| c as f32 / S24_FULL_SCALE).collect();
        pcm_into(&samples, PcmFormat::MAX, &mut bytes);
        let back: Vec<i32> = bytes
            .chunks(3)
            .map(|c| i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8)
            .collect();
        assert_eq!(back, codes);
        // 16-bit Hi-Res is legacy PCM's encoding.
        pcm_into(&[0.25, -0.5], PcmFormat::LEGACY, &mut bytes);
        assert_eq!(bytes, pcm_s16le(&[0.25, -0.5]));
    }

    #[test]
    fn a_hires_format_needs_the_offer_and_the_channels() {
        let offer = Some(PcmFormat::MAX);
        assert_eq!(pcm_format_from_announce(None, 2, offer).unwrap(), None);
        assert_eq!(pcm_format_from_announce(None, 2, None).unwrap(), None);
        assert_eq!(
            pcm_format_from_announce(Some("176400,24"), 2, offer).unwrap(),
            Some(PcmFormat::MAX)
        );
        assert_eq!(
            pcm_format_from_announce(Some("96000,24"), 12, offer).unwrap(),
            Some(PcmFormat {
                rate_hz: 96_000,
                bits: 24
            })
        );
        for (text, channels, offer, message) in [
            ("176400,24", 8, offer, "cannot carry 8"),
            ("176400,24", 12, offer, "cannot carry 12"),
            ("96000,24", 2, None, "was not offered"),
            (
                "96000,24",
                2,
                Some(PcmFormat::LEGACY),
                "exceeds the offered 48000,16",
            ),
            ("192000,24", 2, offer, "invalid"),
            ("96000", 2, offer, "invalid"),
        ] {
            let error = pcm_format_from_announce(Some(text), channels, offer)
                .unwrap_err()
                .to_string();
            assert!(error.contains(message), "{text} {channels}: {error}");
            assert!(error.contains(audio_ext::PCM_FORMAT_ANNOUNCE_ATTRIBUTE));
        }
    }

    #[test]
    fn legacy_pcm_keeps_its_packets_and_hires_steps_by_frames() {
        for (channels, ms) in [(2u8, 5u32), (6, 2), (8, 1), (12, 1)] {
            let legacy = pcm_packeting(None, channels).unwrap();
            assert_eq!(legacy.timestamp_step, ms);
            assert_eq!(
                legacy.frames * usize::from(channels) * 2,
                audio_ext::pcm_packet_bytes(channels).unwrap()
            );
            assert_eq!(Codec::Pcm.packet_ms(channels, 5).unwrap(), ms as u8);
        }
        assert_eq!(
            pcm_packeting(Some(PcmFormat::MAX), 2).unwrap(),
            PcmPacketing {
                frames: 200,
                timestamp_step: 200
            }
        );
        let surround = PcmFormat {
            rate_hz: 96_000,
            bits: 24,
        };
        assert_eq!(pcm_packeting(Some(surround), 12).unwrap().frames, 33);
        assert!(pcm_packeting(Some(PcmFormat::MAX), 8).is_err());
        assert!(pcm_packeting(None, 4).is_err());
    }

    #[test]
    fn redundancy_modes_parse_and_need_the_client() {
        assert_eq!(AudioRedundancyMode::default(), AudioRedundancyMode::Off);
        for (text, mode) in [
            ("off", AudioRedundancyMode::Off),
            ("false", AudioRedundancyMode::Off),
            ("ON", AudioRedundancyMode::On),
            ("1", AudioRedundancyMode::On),
            (" auto ", AudioRedundancyMode::Auto),
        ] {
            assert_eq!(AudioRedundancyMode::parse(text), Some(mode), "{text}");
        }
        assert_eq!(AudioRedundancyMode::parse("sometimes"), None);
        // Nothing repeats for a client that did not say it takes repeats.
        for mode in [
            AudioRedundancyMode::Off,
            AudioRedundancyMode::On,
            AudioRedundancyMode::Auto,
        ] {
            let mut policy = AudioRedundancy::new(mode, false, 128, 50_000);
            assert!(!policy.allowed() && !policy.active());
            let now = Instant::now();
            assert!(!policy.report(now, 0, 100));
            assert!(!policy.report(now + Duration::from_secs(3), 0, 100));
        }
        assert!(AudioRedundancy::new(AudioRedundancyMode::On, true, 128, 50_000).active());
        assert!(!AudioRedundancy::new(AudioRedundancyMode::Off, true, 128, 50_000).active());
    }

    #[test]
    fn auto_redundancy_engages_on_loss_and_lets_go_after_a_clean_spell() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut policy = AudioRedundancy::new(AudioRedundancyMode::Auto, true, 128, 50_000);
        assert!(policy.allowed());
        assert!(!policy.active(), "a clean stream sends each packet once");
        // 0.5 % loss over a window: below the 1 % line.
        assert!(!policy.report(at(0), 995, 5));
        assert!(!policy.report(at(2_000), 0, 0));
        // 2 % loss: engaged once the window closes, not before.
        assert!(!policy.report(at(2_500), 980, 20));
        assert!(policy.report(at(4_000), 0, 0));
        // Loss while engaged keeps it engaged; 30 s clean after the last lets go.
        assert!(policy.report(at(20_000), 999, 1));
        assert!(policy.report(at(49_999), 1_000, 0));
        assert!(!policy.report(at(50_000), 1_000, 0));
        assert!(!policy.report(at(52_000), 1_000, 0));
    }

    #[test]
    fn auto_redundancy_stays_within_the_audio_budget() {
        // A repeat doubles the audio: 1536 kbps PCM needs 61.4 Mbps of video for 5 %.
        let pcm = |video| AudioRedundancy::new(AudioRedundancyMode::Auto, true, 1_536, video);
        assert!(!pcm(50_000).allowed());
        assert!(pcm(61_500).allowed());
        // A low video bitrate still affords a repeated 48 kbps stream (96 kbps floor).
        assert!(AudioRedundancy::new(AudioRedundancyMode::Auto, true, 48, 500).allowed());
        assert!(!AudioRedundancy::new(AudioRedundancyMode::Auto, true, 128, 1_000).allowed());
        // On is the user's choice and is not held to the budget.
        assert!(AudioRedundancy::new(AudioRedundancyMode::On, true, 1_536, 1_000).active());
        let mut policy = pcm(10_000);
        assert!(!policy.report(Instant::now(), 0, 1_000));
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
}
