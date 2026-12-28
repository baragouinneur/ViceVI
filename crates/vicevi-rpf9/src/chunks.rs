//! RPF9 chunk descriptor codecs (formats 2, 3, and 4) and `RSC8` loose resource headers.

use crate::{RpfError, RpfResult};
use serde::{Deserialize, Serialize};

pub const CHUNK_CODEC_STORED: u8 = 0;
pub const CHUNK_CODEC_ZLIB: u8 = 3;

/// Resource lead padding present before chunks on all 1,153,560 retail resources.
pub const RESOURCE_LEAD_BYTES: usize = 16;

/// Decoded chunk descriptor entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkDesc {
    /// Stored (compressed or raw) payload length, excluding trailing alignment pad.
    pub stored_size: u32,
    /// Trailing zero padding bytes rounding the chunk to a 16-byte boundary (0..=15).
    pub pad: u8,
    /// Decoded (uncompressed) byte length.
    pub decoded_size: u32,
    /// Compression codec: `0` = stored, `3` = zlib.
    pub codec: u8,
    /// Relative offset within chunk stream (explicitly stored in format 3, computed otherwise).
    pub offset: u64,
}

impl ChunkDesc {
    /// Decode a 64-bit chunk word for format 2, 3, or 4 per verified `FORMAT.md`.
    pub fn decode(format: u8, word: u64, running_offset: u64) -> RpfResult<Self> {
        match format {
            2 => {
                // pad = (d >> 58) & 0xF
                // total = (d >> 28) & 0xFFFFFF0   (= ((d >> 32) & 0xFFFFFF) << 4)
                // size = (d & 0xFFFFFF) << 4
                // codec = d >> 62
                let codec = (word >> 62) as u8;
                let pad = ((word >> 58) & 0xF) as u8;
                let total = ((word >> 28) & 0x0FFF_FFF0) as u32;
                let decoded_size = ((word & 0x00FF_FFFF) as u32) << 4;
                if (pad as u32) > total {
                    return Err(RpfError::CorruptChunk(format!(
                        "format-2 chunk pad {pad} exceeds total {total}"
                    )));
                }
                let stored_size = total - pad as u32;
                Ok(Self {
                    stored_size,
                    pad,
                    decoded_size,
                    codec,
                    offset: running_offset,
                })
            }
            3 => {
                // stored = 0x10000 - ((d >> 16) & 0xFFFF)
                // pad = (d >> 16) & 0xF
                // size = 0x10000 - (d & 0xFFFF)
                // codec = (d >> 60) & 3
                // offset = ((d >> 32) & 0xFFFFFFF) << 4
                let codec = ((word >> 60) & 3) as u8;
                let offset = ((word >> 32) & 0x0FFF_FFFF) << 4;
                let stored_field = ((word >> 16) & 0xFFFF) as u32;
                let size_field = (word & 0xFFFF) as u32;
                let stored_size = 0x1_0000u32.wrapping_sub(stored_field) & 0x1_FFFF;
                let decoded_size = 0x1_0000u32.wrapping_sub(size_field) & 0x1_FFFF;
                // Wait: when stored_field == 0, 0x10000 - 0 == 0x10000 (full 64 KiB chunk).
                // Pad is stored in the low 4 bits of stored_field (`(d >> 16) & 0xF`) ONLY when
                // stored is rounded down modulo 16; wait: FORMAT.md says:
                //   stored = 0x10000 - (d >> 16 & 0xFFFF), pad = d >> 16 & 0xF
                // Verify: total is stored rounded up to 16 bytes! If stored_size = 0x10000 - sf,
                // then total_bytes = (stored_size + pad), and (stored_size + pad) & 0xF == 0!
                // Wait: (0x10000 - sf) + (sf & 0xF) ≡ -sf + (sf & 0xF) ≡ 0 (mod 16)! Exact!
                let pad = (stored_field & 0xF) as u8;
                let actual_stored = if stored_field == 0 {
                    0x1_0000
                } else {
                    stored_size
                };
                let actual_decoded = if size_field == 0 {
                    0x1_0000
                } else {
                    decoded_size
                };
                Ok(Self {
                    stored_size: actual_stored,
                    pad,
                    decoded_size: actual_decoded,
                    codec,
                    offset,
                })
            }
            4 => {
                // pad = (d >> 52) & 0xF
                // total = (d >> 24) & 0xFFFFFF0
                // size = d & 0xFFFFFFF
                // codec = (d >> 56) & 3
                let codec = ((word >> 56) & 3) as u8;
                let pad = ((word >> 52) & 0xF) as u8;
                let total = ((word >> 24) & 0x0FFF_FFF0) as u32;
                let decoded_size = (word & 0x0FFF_FFFF) as u32;
                if (pad as u32) > total {
                    return Err(RpfError::CorruptChunk(format!(
                        "format-4 chunk pad {pad} exceeds total {total}"
                    )));
                }
                let stored_size = total - pad as u32;
                Ok(Self {
                    stored_size,
                    pad,
                    decoded_size,
                    codec,
                    offset: running_offset,
                })
            }
            other => Err(RpfError::CorruptChunk(format!(
                "unsupported chunk table format {other}"
            ))),
        }
    }

    /// Encode this descriptor back to a 64-bit chunk word for format 2, 3, or 4.
    pub fn encode(&self, format: u8) -> RpfResult<u64> {
        let total = self
            .stored_size
            .checked_add(self.pad as u32)
            .ok_or_else(|| RpfError::CorruptChunk("chunk total overflow".into()))?;
        if !total.is_multiple_of(16) {
            return Err(RpfError::CorruptChunk(format!(
                "chunk total ({total}) must be 16-byte aligned"
            )));
        }
        match format {
            2 => {
                if !self.decoded_size.is_multiple_of(16) {
                    return Err(RpfError::CorruptChunk(format!(
                        "format-2 decoded_size ({}) must be 16-byte aligned",
                        self.decoded_size
                    )));
                }
                let size_units = (self.decoded_size >> 4) as u64;
                if size_units > 0x00FF_FFFF || (total >> 4) > 0x00FF_FFFF {
                    return Err(RpfError::CorruptChunk(
                        "format-2 chunk exceeds 256 MiB".into(),
                    ));
                }
                Ok(((self.codec as u64 & 3) << 62)
                    | ((self.pad as u64 & 0xF) << 58)
                    | (((total >> 4) as u64) << 32)
                    | size_units)
            }
            3 => {
                if self.stored_size > 0x1_0000 || self.decoded_size > 0x1_0000 {
                    return Err(RpfError::CorruptChunk(format!(
                        "format-3 chunk exceeds 64 KiB (stored={}, decoded={})",
                        self.stored_size, self.decoded_size
                    )));
                }
                if !self.offset.is_multiple_of(16) {
                    return Err(RpfError::CorruptChunk(
                        "format-3 chunk offset must be 16-byte aligned".into(),
                    ));
                }
                let stored_field = 0x1_0000u32.wrapping_sub(self.stored_size) & 0xFFFF;
                let size_field = 0x1_0000u32.wrapping_sub(self.decoded_size) & 0xFFFF;
                Ok(((self.codec as u64 & 3) << 60)
                    | (((self.offset >> 4) & 0x0FFF_FFFF) << 32)
                    | ((stored_field as u64) << 16)
                    | (size_field as u64))
            }
            4 => {
                if self.decoded_size > 0x0FFF_FFFF || (total >> 4) > 0x00FF_FFFF {
                    return Err(RpfError::CorruptChunk(
                        "format-4 chunk field overflow".into(),
                    ));
                }
                Ok(((self.codec as u64 & 3) << 56)
                    | ((self.pad as u64 & 0xF) << 52)
                    | (((total >> 4) as u64) << 28)
                    | (self.decoded_size as u64))
            }
            other => Err(RpfError::CorruptChunk(format!(
                "unsupported chunk table format {other}"
            ))),
        }
    }

    pub fn aligned_total(&self) -> u64 {
        self.stored_size as u64 + self.pad as u64
    }
}

/// Loose resource header (`RSC8`) per verified `FORMAT.md` ("Loose resources").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LooseResourceHeader {
    pub version: u8,
    pub virtual_word: u32,
    pub physical_word: u32,
}

impl LooseResourceHeader {
    pub fn from_location_words(virtual_word: u32, physical_word: u32) -> Self {
        let version = (((virtual_word & 0xF) << 4) | (physical_word & 0xF)) as u8;
        Self {
            version,
            virtual_word,
            physical_word,
        }
    }

    pub fn virtual_size(&self) -> u32 {
        self.virtual_word & 0x7FFF_FFF0
    }

    pub fn physical_size(&self) -> u32 {
        self.physical_word & 0xFFFF_FFF0
    }

    pub fn to_bytes(&self) -> [u8; 16] {
        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(b"RSC8");
        out[4] = self.version;
        out[5] = 0x1F;
        out[6..8].copy_from_slice(&0u16.to_le_bytes());
        out[8..12].copy_from_slice(&self.virtual_word.to_le_bytes());
        out[12..16].copy_from_slice(&self.physical_word.to_le_bytes());
        out
    }

    pub fn parse(bytes: &[u8]) -> RpfResult<Self> {
        if bytes.len() < 16 || &bytes[0..4] != b"RSC8" || bytes[4] == 0 {
            return Err(RpfError::InvalidHeader(
                "not a valid RSC8 loose resource header".into(),
            ));
        }
        Ok(Self {
            version: bytes[4],
            virtual_word: u32::from_le_bytes(bytes[8..12].try_into().unwrap()),
            physical_word: u32::from_le_bytes(bytes[12..16].try_into().unwrap()),
        })
    }
}

/// Resource memory map blocks simulated as the game loader places chunks.
/// Up to four blocks: `virtual & 0x7FFF0000`, `virtual & 0xFFF0`, `physical & 0xFFFF0000`, `physical & 0xFFF0`.
pub fn resource_memory_blocks(virtual_word: u32, physical_word: u32) -> Vec<(u64, u32)> {
    let mut blocks = Vec::with_capacity(4);
    let v_big = virtual_word & 0x7FFF_0000;
    let v_rem = virtual_word & 0x0000_FFF0;
    let p_big = physical_word & 0xFFFF_0000;
    let p_rem = physical_word & 0x0000_FFF0;

    let mut v_cursor = 0x5000_0000u64;
    if v_big > 0 {
        blocks.push((v_cursor, v_big));
        v_cursor += v_big as u64;
    }
    if v_rem > 0 {
        blocks.push((v_cursor, v_rem));
    }

    let mut p_cursor = 0x6000_0000u64;
    if p_big > 0 {
        blocks.push((p_cursor, p_big));
        p_cursor += p_big as u64;
    }
    if p_rem > 0 {
        blocks.push((p_cursor, p_rem));
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_formats_round_trip() {
        // Format 2: resource chunk (16-aligned sizes)
        let c2 = ChunkDesc {
            stored_size: 4083,
            pad: 13,
            decoded_size: 65536,
            codec: CHUNK_CODEC_ZLIB,
            offset: 0,
        };
        let w2 = c2.encode(2).unwrap();
        assert_eq!(ChunkDesc::decode(2, w2, 0).unwrap(), c2);

        // Format 3: chunked file (64 KiB max)
        let c3 = ChunkDesc {
            stored_size: 12345,
            pad: 7,
            decoded_size: 65536,
            codec: CHUNK_CODEC_ZLIB,
            offset: 0x2000,
        };
        let w3 = c3.encode(3).unwrap();
        assert_eq!(ChunkDesc::decode(3, w3, 0x2000).unwrap(), c3);

        // Full 64 KiB stored format-3 chunk
        let c3_full = ChunkDesc {
            stored_size: 65536,
            pad: 0,
            decoded_size: 65536,
            codec: CHUNK_CODEC_STORED,
            offset: 0,
        };
        assert_eq!(
            ChunkDesc::decode(3, c3_full.encode(3).unwrap(), 0).unwrap(),
            c3_full
        );

        // Format 4: unaligned decoded size up to 8 MiB
        let c4 = ChunkDesc {
            stored_size: 1000,
            pad: 8,
            decoded_size: 1234,
            codec: CHUNK_CODEC_ZLIB,
            offset: 0,
        };
        let w4 = c4.encode(4).unwrap();
        assert_eq!(ChunkDesc::decode(4, w4, 0).unwrap(), c4);
    }

    #[test]
    fn loose_resource_spec_vector() {
        // Exact example from FORMAT.md: (0x000013AB, 0x00000B01) -> 52 53 43 38 B1 1F 00 00 AB 13 00 00 01 0B 00 00
        let h = LooseResourceHeader::from_location_words(0x0000_13AB, 0x0000_0B01);
        assert_eq!(
            h.to_bytes(),
            [
                0x52, 0x53, 0x43, 0x38, 0xB1, 0x1F, 0x00, 0x00, 0xAB, 0x13, 0x00, 0x00, 0x01, 0x0B,
                0x00, 0x00
            ]
        );
        assert_eq!(LooseResourceHeader::parse(&h.to_bytes()).unwrap(), h);
    }
}
