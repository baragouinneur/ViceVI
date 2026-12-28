//! 64-byte cleartext RPF9 header (`9FPR`).

use crate::{RpfError, RpfResult};
use serde::{Deserialize, Serialize};

pub const RPF9_MAGIC: [u8; 4] = *b"9FPR";
pub const HEADER_SIZE: usize = 0x40;

/// Verified 64-byte RPF9 header layout per `FORMAT.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    /// `+0x04`: Header + TOC + trailer size (total upfront read length).
    pub front_size: u32,
    /// `+0x08`: TOC end offset (start of the trailer region).
    pub toc_end: u32,
    /// `+0x0C`: Length of trailing encrypted block after last entry (unused by loader; 0 on rebuild).
    pub trailing_block_len: u32,
    /// `+0x10`: 64-bit archive id (excluded from RSA signature).
    pub archive_id: u64,
    /// `+0x18`: Platform tag (0x7A00 for Xbox Series `'z'`).
    pub platform_tag: u16,
    /// `+0x1A`: Section A chunk directory entry count.
    pub chunk_dir_count: u16,
    /// `+0x1C`: Section B total byte size.
    pub section_b_size: u32,
    /// `+0x20`: Total column count (main + trailer).
    pub column_count: u16,
    /// `+0x22`: Trailer column count (the trailing subset of columns).
    pub trailer_column_count: u16,
    /// `+0x24`: Entry count.
    pub entry_count: u32,
    /// `+0x28`: Hash (CityHash32 mask) of entry types indicating sorted TOC binary search.
    pub type_set_hash: u32,
    /// `+0x2C`: Index width in bytes (1, 2, or 4).
    pub index_width: u8,
    /// `+0x2D`: Flags (bit 0 = 16-aligned sections, bit 3 = check +0x28 sort hash).
    pub flags: u8,
    /// `+0x2E`: TOC cipher byte (`>> 1` = descriptor id, bit 0 = A and B share one CBC stream).
    /// Zero means cleartext TOC.
    pub toc_cipher: u8,
    /// `+0x2F`: Reserved byte.
    pub reserved_2f: u8,
    /// `+0x30`: Bytes of section B left out of the A+B CBC stream (decrypted by stream 2).
    pub section_b_tail_len: u32,
    /// `+0x34..+0x40`: Trailing 12 header bytes preserved verbatim.
    pub reserved_tail: [u8; 12],
}

impl Header {
    pub fn parse(bytes: &[u8]) -> RpfResult<Self> {
        if bytes.len() < HEADER_SIZE {
            return Err(RpfError::InvalidHeader(format!(
                "expected {HEADER_SIZE} bytes, got {}",
                bytes.len()
            )));
        }
        if bytes[0..4] != RPF9_MAGIC {
            return Err(RpfError::InvalidMagic);
        }
        let u16le = |o: usize| u16::from_le_bytes([bytes[o], bytes[o + 1]]);
        let u32le =
            |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        let u64le = |o: usize| u64::from_le_bytes(bytes[o..o + 8].try_into().unwrap());

        let front_size = u32le(0x04);
        let toc_end = u32le(0x08);
        let index_width = bytes[0x2C];
        let column_count = u16le(0x20);
        let trailer_column_count = u16le(0x22);

        if toc_end < HEADER_SIZE as u32 || front_size < toc_end {
            return Err(RpfError::InvalidHeader(format!(
                "invalid TOC bounds: toc_end=0x{toc_end:X}, front_size=0x{front_size:X}"
            )));
        }
        if !matches!(index_width, 1 | 2 | 4) {
            return Err(RpfError::InvalidHeader(format!(
                "invalid index width {index_width} (expected 1, 2, or 4)"
            )));
        }
        if trailer_column_count > column_count {
            return Err(RpfError::InvalidHeader(format!(
                "trailer column count {trailer_column_count} > total {column_count}"
            )));
        }

        let mut reserved_tail = [0u8; 12];
        reserved_tail.copy_from_slice(&bytes[0x34..0x40]);

        Ok(Self {
            front_size,
            toc_end,
            trailing_block_len: u32le(0x0C),
            archive_id: u64le(0x10),
            platform_tag: u16le(0x18),
            chunk_dir_count: u16le(0x1A),
            section_b_size: u32le(0x1C),
            column_count,
            trailer_column_count,
            entry_count: u32le(0x24),
            type_set_hash: u32le(0x28),
            index_width,
            flags: bytes[0x2D],
            toc_cipher: bytes[0x2E],
            reserved_2f: bytes[0x2F],
            section_b_tail_len: u32le(0x30),
            reserved_tail,
        })
    }

    pub fn to_bytes(&self) -> [u8; HEADER_SIZE] {
        let mut out = [0u8; HEADER_SIZE];
        out[0x00..0x04].copy_from_slice(&RPF9_MAGIC);
        out[0x04..0x08].copy_from_slice(&self.front_size.to_le_bytes());
        out[0x08..0x0C].copy_from_slice(&self.toc_end.to_le_bytes());
        out[0x0C..0x10].copy_from_slice(&self.trailing_block_len.to_le_bytes());
        out[0x10..0x18].copy_from_slice(&self.archive_id.to_le_bytes());
        out[0x18..0x1A].copy_from_slice(&self.platform_tag.to_le_bytes());
        out[0x1A..0x1C].copy_from_slice(&self.chunk_dir_count.to_le_bytes());
        out[0x1C..0x20].copy_from_slice(&self.section_b_size.to_le_bytes());
        out[0x20..0x22].copy_from_slice(&self.column_count.to_le_bytes());
        out[0x22..0x24].copy_from_slice(&self.trailer_column_count.to_le_bytes());
        out[0x24..0x28].copy_from_slice(&self.entry_count.to_le_bytes());
        out[0x28..0x2C].copy_from_slice(&self.type_set_hash.to_le_bytes());
        out[0x2C] = self.index_width;
        out[0x2D] = self.flags;
        out[0x2E] = self.toc_cipher;
        out[0x2F] = self.reserved_2f;
        out[0x30..0x34].copy_from_slice(&self.section_b_tail_len.to_le_bytes());
        out[0x34..0x40].copy_from_slice(&self.reserved_tail);
        out
    }

    /// True if TOC encryption is active.
    pub fn is_toc_encrypted(&self) -> bool {
        self.toc_cipher != 0
    }

    /// Descriptor id (`toc_cipher >> 1`).
    pub fn cipher_descriptor(&self) -> u8 {
        self.toc_cipher >> 1
    }

    /// Bit 0 of `toc_cipher`: A and B are encrypted together as one CBC stream.
    pub fn stream1_includes_b(&self) -> bool {
        (self.toc_cipher & 1) != 0
    }
}
