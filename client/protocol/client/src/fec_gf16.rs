//! GF(2^16) Leopard-RS video FEC on the receive side, for a stream that negotiated it
//! (`rubylight_protocol::fec_gf16`): a block's lost data shards rebuilt from its parity
//! ([`Gf16Decoder`]), and a frame put back together from its blocks ([`Gf16FrameAssembler`]).
//!
//! A stream that did not ask keeps Moonlight's GF(2^8) code ([`crate::fec::ReedSolomon`]) and
//! never reaches this module. Each packet carries its block's shape in a
//! [`BlockHeader`], parity covers the payload only, and the frame index, the frame header and the
//! last packet's length are as Moonlight frames them.
//!
//! The decoder is `reed-solomon-simd`, driven as Punktfunk's GF(2^16) coder drives it
//! (`punktfunk-core/src/fec/gf16.rs`: a cached decoder reset per block, restored shards copied
//! into the caller's slots), Copyright (c) 2026 unom - Enrico Bühler, used under MIT
//! (<https://github.com/punktfunk/punktfunk>).

use reed_solomon_simd::ReedSolomonDecoder;
use rubylight_protocol::fec_gf16::{self, BlockHeader};

use crate::fec::FecError;

/// Rebuilds lost data shards, keeping one decoder across blocks and reshaping it for each.
#[derive(Default)]
pub struct Gf16Decoder {
    decoder: Option<ReedSolomonDecoder>,
}

impl Gf16Decoder {
    /// Fills the data shards `have` marks missing, from those present and the parity shards in
    /// `recovery` (`(parity index, bytes)`, each index below `parity_count`). Every shard is
    /// `data[0].len()` bytes, an even number. Present shards are left as they are.
    pub fn reconstruct(
        &mut self,
        parity_count: usize,
        data: &mut [&mut [u8]],
        have: &[bool],
        recovery: &[(usize, &[u8])],
    ) -> Result<(), FecError> {
        let len = data.first().map_or(0, |shard| shard.len());
        if data.is_empty()
            || have.len() != data.len()
            || !fec_gf16::shard_bytes_ok(len)
            || data.iter().any(|shard| shard.len() != len)
            || recovery
                .iter()
                .any(|&(j, bytes)| j >= parity_count || bytes.len() != len)
        {
            return Err(FecError::BadShards);
        }
        let missing = have.iter().filter(|present| !**present).count();
        if missing == 0 {
            return Ok(());
        }
        if missing > recovery.len() {
            return Err(FecError::TooFewShards);
        }
        let failed = |_| FecError::BadShards;
        let decoder = match self.decoder.as_mut() {
            Some(decoder) => {
                decoder
                    .reset(data.len(), parity_count, len)
                    .map_err(failed)?;
                decoder
            }
            None => self
                .decoder
                .insert(ReedSolomonDecoder::new(data.len(), parity_count, len).map_err(failed)?),
        };
        for (index, shard) in data.iter().enumerate().filter(|&(index, _)| have[index]) {
            decoder
                .add_original_shard(index, &**shard)
                .map_err(failed)?;
        }
        for &(index, bytes) in recovery {
            decoder.add_recovery_shard(index, bytes).map_err(failed)?;
        }
        let restored = decoder.decode().map_err(|_| FecError::TooFewShards)?;
        for (index, shard) in data
            .iter_mut()
            .enumerate()
            .filter(|(index, _)| !have[*index])
        {
            shard.copy_from_slice(
                restored
                    .restored_original(index)
                    .ok_or(FecError::TooFewShards)?,
            );
        }
        Ok(())
    }
}

/// One block's shards as they arrive: data in place in one buffer, parity held aside.
struct Block {
    data_shards: usize,
    parity_shards: usize,
    shard_bytes: usize,
    data: Vec<u8>,
    have: Vec<bool>,
    data_received: usize,
    parity: Vec<Option<Vec<u8>>>,
    parity_received: usize,
}

impl Block {
    fn new(header: &BlockHeader, shard_bytes: usize) -> Self {
        let data_shards = usize::from(header.data_shards);
        let parity_shards = usize::from(header.parity_shards);
        Self {
            data_shards,
            parity_shards,
            shard_bytes,
            data: vec![0; data_shards * shard_bytes],
            have: vec![false; data_shards],
            data_received: 0,
            parity: vec![None; parity_shards],
            parity_received: 0,
        }
    }

    /// Places a shard; a duplicate is dropped, and one of another shape refused.
    fn add(&mut self, header: &BlockHeader, payload: &[u8]) -> Result<(), FecError> {
        if usize::from(header.data_shards) != self.data_shards
            || usize::from(header.parity_shards) != self.parity_shards
            || payload.len() != self.shard_bytes
        {
            return Err(FecError::BadShards);
        }
        let index = usize::from(header.shard_index);
        if let Some(j) = index.checked_sub(self.data_shards) {
            if self.parity[j].is_none() {
                self.parity[j] = Some(payload.to_vec());
                self.parity_received += 1;
            }
        } else if !self.have[index] {
            self.data[index * self.shard_bytes..(index + 1) * self.shard_bytes]
                .copy_from_slice(payload);
            self.have[index] = true;
            self.data_received += 1;
        }
        Ok(())
    }

    /// Every data shard is here, or enough parity to rebuild the rest.
    fn ready(&self) -> bool {
        self.data_received + self.parity_received >= self.data_shards
    }

    /// Rebuilds the missing data shards, returning how many.
    fn finish(&mut self, decoder: &mut Gf16Decoder) -> Result<usize, FecError> {
        let missing = self.data_shards - self.data_received;
        if missing == 0 {
            return Ok(0);
        }
        let recovery: Vec<(usize, &[u8])> = self
            .parity
            .iter()
            .enumerate()
            .filter_map(|(j, shard)| shard.as_deref().map(|bytes| (j, bytes)))
            .collect();
        let mut slots: Vec<&mut [u8]> = self.data.chunks_mut(self.shard_bytes).collect();
        decoder.reconstruct(self.parity_shards, &mut slots, &self.have, &recovery)?;
        Ok(missing)
    }
}

/// A frame rebuilt from its GF(2^16) packets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gf16Frame {
    /// The frame index of Moonlight's video header.
    pub frame_index: u32,
    /// The frame header's type byte: 1 a P frame, 2 a key frame, 5 the first after an
    /// invalidation.
    pub frame_type: u8,
    /// Host processing latency in tenths of a millisecond.
    pub host_latency: u16,
    /// Host-monotonic capture-start timestamp in microseconds when capture timing was negotiated
    /// (`x-ml-video.captureTiming:1`), or 0 otherwise.
    pub capture_start_host_us: u64,
    /// The encoded picture, without the frame header or the last packet's padding.
    pub data: Vec<u8>,
    /// Data shards rebuilt from parity.
    pub recovered: usize,
}

/// Puts GF(2^16) frames back together, one at a time: the packets of a newer frame drop the
/// one in progress, and packets of an older or finished frame are ignored.
#[derive(Default)]
pub struct Gf16FrameAssembler {
    frame: Option<u32>,
    blocks: Vec<Option<Block>>,
    finished: bool,
    decoder: Gf16Decoder,
    capture_timing: bool,
    /// Frames dropped incomplete because a newer one began.
    pub frames_dropped: u64,
}

/// Whether frame index `a` comes before `b`, across the wrap.
fn is_before(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) < 0
}

impl Gf16FrameAssembler {
    /// Configures whether assembled frames carry the 8-byte capture-start timestamp suffix after
    /// the 8-byte Moonlight frame header (`x-ml-video.captureTiming:1`).
    pub fn set_capture_timing(&mut self, enabled: bool) {
        self.capture_timing = enabled;
    }

    /// Takes one decrypted video packet; the frame once its last block can be rebuilt. A packet
    /// that is not GF(2^16) framed, or does not match its frame's shape, is refused with
    /// [`FecError::BadShards`]; a block with too little left to rebuild with
    /// [`FecError::TooFewShards`] once its frame is given up.
    pub fn push(&mut self, packet: &[u8]) -> Result<Option<Gf16Frame>, FecError> {
        let (header, payload) = fec_gf16::parse_packet(packet).ok_or(FecError::BadShards)?;
        let index = u32::from_le_bytes(packet[20..24].try_into().map_err(|_| FecError::BadShards)?);
        match self.frame {
            Some(current) if index == current => {
                if self.finished {
                    return Ok(None);
                }
            }
            Some(current) if is_before(index, current) => return Ok(None),
            _ => {
                if self.frame.is_some() && !self.finished {
                    self.frames_dropped += 1;
                }
                self.frame = Some(index);
                self.finished = false;
                self.blocks.clear();
                self.blocks
                    .resize_with(usize::from(header.block_count), || None);
            }
        }
        if self.blocks.len() != usize::from(header.block_count)
            || self
                .blocks
                .iter()
                .flatten()
                .any(|block| block.shard_bytes != payload.len())
        {
            return Err(FecError::BadShards);
        }
        let slot = &mut self.blocks[usize::from(header.block_index)];
        slot.get_or_insert_with(|| Block::new(&header, payload.len()))
            .add(&header, payload)?;
        if !self
            .blocks
            .iter()
            .all(|block| block.as_ref().is_some_and(Block::ready))
        {
            return Ok(None);
        }
        self.finished = true;
        let mut recovered = 0;
        let mut bytes = Vec::new();
        for block in self.blocks.iter_mut().flatten() {
            recovered += block.finish(&mut self.decoder)?;
            bytes.append(&mut block.data);
        }
        let slice = payload.len();
        let header_len = if self.capture_timing {
            8 + rubylight_protocol::capture_latency::CAPTURE_TIMING_BYTES
        } else {
            8
        };
        let header_bytes = bytes.get(..header_len).ok_or(FecError::BadShards)?;
        let last = usize::from(u16::from_le_bytes([header_bytes[4], header_bytes[5]]));
        if header_bytes[0] != 1 || last == 0 || last > slice {
            return Err(FecError::BadShards);
        }
        let total = bytes.len() - slice + last;
        if total < header_len {
            return Err(FecError::BadShards);
        }
        let (frame_type, host_latency) = (
            header_bytes[3],
            u16::from_le_bytes([header_bytes[1], header_bytes[2]]),
        );
        let capture_start_host_us = if self.capture_timing {
            u64::from_le_bytes(header_bytes[8..16].try_into().map_err(|_| FecError::BadShards)?)
        } else {
            0
        };
        bytes.truncate(total);
        bytes.drain(..header_len);
        Ok(Some(Gf16Frame {
            frame_index: index,
            frame_type,
            host_latency,
            capture_start_host_us,
            data: bytes,
            recovered,
        }))
    }
}

#[cfg(test)]
mod tests;
