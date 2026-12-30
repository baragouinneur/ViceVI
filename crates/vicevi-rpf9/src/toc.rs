//! RPF9 columnar table of contents (sections A, B, C, D, E + trailer).

use crate::chunks::ChunkDesc;
use crate::header::{Header, HEADER_SIZE};
use crate::{RpfError, RpfResult};
use serde::{Deserialize, Serialize};
use vicevi_crypto::{cbc_decrypt, FileCipherParams, KeyProvider, TOC_KEY_ALT, TOC_KEY_DEFAULT};

// Verified column name hashes per `FORMAT.md`.
pub const COL_NAME64: u64 = 0x73BC_B72D_CE74_F11F;
pub const COL_JOAAT: u64 = 0xB707_6B62_45D3_5FB5;
pub const COL_LOC_24: u64 = 0x33F7_0DFA_F2C5_0989;
pub const COL_LOC_RESOURCE: u64 = 0xBA18_0AFB_232D_1B4B;
pub const COL_LOC_16: u64 = 0x4EAA_16DD_8299_95BC;
pub const COL_CIPHER: u64 = 0x2860_30A3_58A7_89FB;
pub const COL_CHUNKS: u64 = 0xE0C1_2D7A_5D48_84C5;
pub const COL_GROUP_TAG: u64 = 0x9045_6C0F_BC4D_5746;
pub const COL_DIGEST: u64 = 0xB6F5_BDB2_C66D_A2E9;

// Known out-of-line array / map metadata columns (carried verbatim if preserved, refused on structural mismatch).
pub const KNOWN_ARRAY_COLS: [u64; 9] = [
    0x97C2_7D97_4803_FFEC,
    0xD07A_10F0_4686_160D,
    0x14DC_DA11_3546_FB3E,
    0x14BB_5EE5_D9F2_9CA6,
    0x2455_5172_AC4A_2929,
    0xF87F_70B4_5142_A585,
    0xEA2E_6490_2A50_E4B8,
    0x5A9C_2ED4_8D5E_0959,
    0x2B55_1F38_BCA3_8F34,
];

pub const KNOWN_EXTRA_INLINE_COLS: [u64; 4] = [
    0x354D_34A2_F990_40D1, // collision box (28 B)
    0xEACD_FB5A_68C9_9445, // zmap parent joaat (4 B)
    0x658E_1EF6_E7B6_29CA, // unused trailer (80 B)
    0x938F_A71D_A04C_F30D, // unused trailer (96 B)
];

pub fn is_known_column(hash: u64) -> bool {
    matches!(
        hash,
        COL_NAME64
            | COL_JOAAT
            | COL_LOC_24
            | COL_LOC_RESOURCE
            | COL_LOC_16
            | COL_CIPHER
            | COL_CHUNKS
            | COL_GROUP_TAG
            | COL_DIGEST
    ) || KNOWN_ARRAY_COLS.contains(&hash)
        || KNOWN_EXTRA_INLINE_COLS.contains(&hash)
}

// Section B chunk IDs.
pub const CHUNK_ID_TOC_KEY: u16 = 1;
pub const CHUNK_ID_LINKED: u16 = 3;
pub const CHUNK_ID_TEX_HASHES: u16 = 4;
pub const CHUNK_ID_TRAILING_KEY: u16 = 5;
pub const CHUNK_ID_SIGNATURE: u16 = 6;
pub const CHUNK_ID_TYPES: u16 = 9;
pub const CHUNK_ID_MAP_KINDS: u16 = 11;

#[inline]
pub fn align_up(value: usize, align: usize) -> usize {
    if align <= 1 {
        return value;
    }
    let rem = value % align;
    if rem == 0 {
        value
    } else {
        value + (align - rem)
    }
}

#[inline]
pub fn align_up_u64(value: u64, align: u64) -> u64 {
    if align <= 1 {
        return value;
    }
    let rem = value % align;
    if rem == 0 {
        value
    } else {
        value + (align - rem)
    }
}

/// Which storage form an entry uses in the archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageForm {
    /// Paged resource: 16 zero lead bytes followed by chunk table (formats 2 or 4).
    Resource,
    /// Chunked regular file: no lead bytes, 64 KiB chunks (formats 3 or 4).
    ChunkedFile,
    /// Raw file stored verbatim (nested `.rpf`, `.awc`, `.bk2`, etc.).
    RawFile,
    /// Single raw deflate stream (deflate flag = 1, no chunk table).
    RawDeflate,
}

/// Entry location descriptor normalized across the 16-, 20-, and 24-byte column layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryLocation {
    pub offset: u64,
    pub stored_size: u64,
    pub decoded_size: u64,
    pub type_id: u8,
    pub deflate_flag: u8,
    /// Raw resource location words when stored in column `COL_LOC_RESOURCE`.
    pub virtual_word: Option<u32>,
    pub physical_word: Option<u32>,
}

/// Fully parsed entry record inside an RPF9 archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub index: u32,
    pub name64: u64,
    pub joaat: Option<u32>,
    pub location: EntryLocation,
    pub cipher: Option<FileCipherParams>,
    pub chunk_format: Option<u8>,
    pub chunks: Vec<ChunkDesc>,
    pub digest: Option<u64>,
    pub group_tag: Option<u64>,
    /// True if stored in the 20-byte resource location column.
    pub is_resource: bool,
}

impl Entry {
    pub fn storage_form(&self) -> StorageForm {
        if self.is_resource {
            StorageForm::Resource
        } else if !self.chunks.is_empty() || self.chunk_format.is_some() {
            StorageForm::ChunkedFile
        } else if self.location.deflate_flag == 1 {
            StorageForm::RawDeflate
        } else {
            StorageForm::RawFile
        }
    }

    pub fn is_nested_rpf(&self) -> bool {
        self.location.type_id == 0 && !self.is_resource
    }
}

/// Parsed signature chunk (chunk id 6).
#[derive(Debug, Clone)]
pub struct SignatureChunk {
    pub scheme: u8,
    pub key_id: u16,
    pub sig_file_offset: usize,
    pub sig_bytes: [u8; 256],
}

/// Parsed TOC chunk 1 (per-archive AES-256-CBC key reference and IV).
#[derive(Debug, Clone, Copy)]
pub struct TocKeyChunk {
    pub key_id: u32,
    pub alg: u16,
    pub iv: [u8; 16],
}

#[derive(Debug, Clone)]
pub struct ColumnDesc {
    pub hash: u64,
    pub value_count: u32,
    pub data_offset: u32,
    pub stride: u16,
    pub is_trailer: bool,
    pub extra: u32,
}

/// Raw decrypted bytes of a preserved Section B chunk (`3`, `4`, `11`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreservedSectionBChunk {
    pub id: u16,
    pub raw_bytes: Vec<u8>,
}

/// Summary metadata for a Section B chunk surfaced in archive inspection & Research Mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionBChunkSummary {
    pub id: u16,
    pub offset: usize,
    pub size: usize,
    pub preserved: bool,
    pub hex_sample: String,
}

/// Verbatim preserved fixed-stride inline TOC column from `KNOWN_EXTRA_INLINE_COLS`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreservedInlineColumn {
    pub hash: u64,
    pub stride: u16,
    pub is_trailer: bool,
    pub extra: u32,
    pub values: Vec<Vec<u8>>,
    pub entry_indices: Vec<Option<u32>>,
}

/// Descriptor + raw element buffer for one slot of an out-of-line array TOC column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreservedArraySlot {
    pub elem_size: u8,
    pub meta_byte: u8,
    pub raw_elements: Vec<u8>,
}

/// Verbatim preserved out-of-line array TOC column from `KNOWN_ARRAY_COLS`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreservedArrayColumn {
    pub hash: u64,
    pub is_trailer: bool,
    pub extra: u32,
    pub slots: Vec<PreservedArraySlot>,
    pub entry_indices: Vec<Option<u32>>,
}

/// Raw bounded sample of an unknown TOC column for Research Mode diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawColumnSample {
    pub hash: u64,
    pub value_count: u32,
    pub stride: u16,
    pub is_trailer: bool,
    pub extra: u32,
    pub hex_sample: String,
}

/// Complete parsed TOC plus snapshot slices required for RSA-2048 signature verification.
#[derive(Debug, Clone)]
pub struct ParsedToc {
    pub header: Header,
    pub entries: Vec<Entry>,
    pub types_present: Vec<u8>,
    pub columns: Vec<ColumnDesc>,
    pub unknown_columns: Vec<u64>,
    pub unknown_column_samples: Vec<RawColumnSample>,
    pub has_array_columns: bool,
    pub has_unpreserved_array_columns: bool,
    pub has_extra_inline_columns: bool,
    pub has_joaat_column: bool,
    pub has_digest_column: bool,
    pub has_cipher_column: bool,
    pub has_group_tag_column: bool,
    pub section_b_chunk_ids: Vec<u16>,
    pub unpreserved_section_b_chunks: Vec<u16>,
    pub preserved_section_b_chunks: Vec<PreservedSectionBChunk>,
    pub section_b_summaries: Vec<SectionBChunkSummary>,
    pub preserved_inline_columns: Vec<PreservedInlineColumn>,
    pub preserved_array_columns: Vec<PreservedArrayColumn>,
    pub chunk_key: Option<TocKeyChunk>,
    pub signature: Option<SignatureChunk>,
    /// Pre-decryption/partially-decrypted buffer matching what the game verifier hashes:
    /// stream 1 `[0x40..stream1_end)` decrypted; stream 2 `[stream1_end..toc_end)` & trailer on-disk.
    pub sig_check_buf: Vec<u8>,
    /// Original raw decrypted TOC (main + trailer) preserved for exact inspection.
    pub chunk_table_format_default: u8,
}

fn rd16(b: &[u8], o: usize) -> RpfResult<u16> {
    let s = b.get(o..o + 2).ok_or(RpfError::TruncatedToc(o))?;
    Ok(u16::from_le_bytes(s.try_into().unwrap()))
}

fn rd32(b: &[u8], o: usize) -> RpfResult<u32> {
    let s = b.get(o..o + 4).ok_or(RpfError::TruncatedToc(o))?;
    Ok(u32::from_le_bytes(s.try_into().unwrap()))
}

fn rd64(b: &[u8], o: usize) -> RpfResult<u64> {
    let s = b.get(o..o + 8).ok_or(RpfError::TruncatedToc(o))?;
    Ok(u64::from_le_bytes(s.try_into().unwrap()))
}

fn read_index(b: &[u8], o: usize, width: u8) -> RpfResult<Option<usize>> {
    match width {
        1 => {
            let v = *b.get(o).ok_or(RpfError::TruncatedToc(o))?;
            Ok((v != 0xFF).then_some(v as usize))
        }
        2 => {
            let v = rd16(b, o)?;
            Ok((v != 0xFFFF).then_some(v as usize))
        }
        4 => {
            let v = rd32(b, o)?;
            Ok((v != 0xFFFF_FFFF).then_some(v as usize))
        }
        w => Err(RpfError::InvalidHeader(format!("invalid index width {w}"))),
    }
}

/// Compute exact section offsets within the TOC buffer per `FORMAT.md` (layout `0x14087AFF0`).
#[derive(Debug, Clone, Copy)]
pub struct TocLayout {
    pub sec_a_start: usize,
    pub sec_a_end: usize,
    pub sec_b_start: usize,
    pub sec_b_end: usize,
    pub sec_c_start: usize,
    pub sec_c_end: usize,
    pub sec_d_start: usize,
    pub sec_d_end: usize,
    pub sec_e_start: usize,
    pub toc_end: usize,
    pub trailer_idx_start: usize,
    pub trailer_idx_end: usize,
    pub trailer_data_start: usize,
    pub front_size: usize,
}

pub fn compute_toc_layout(header: &Header) -> RpfResult<TocLayout> {
    let align_sec = if (header.flags & 1) != 0 { 16 } else { 1 };
    let sec_a_start = HEADER_SIZE;
    let sec_a_raw = (header.chunk_dir_count as usize)
        .checked_mul(8)
        .ok_or_else(|| RpfError::InvalidHeader("section A overflow".into()))?;
    let sec_a_end = align_up(
        sec_a_start
            .checked_add(sec_a_raw)
            .ok_or_else(|| RpfError::InvalidHeader("section A end overflow".into()))?,
        align_sec,
    );
    let sec_b_start = sec_a_end;
    let sec_b_end = sec_b_start
        .checked_add(header.section_b_size as usize)
        .ok_or_else(|| RpfError::InvalidHeader("section B end overflow".into()))?;
    let sec_c_start = align_up(sec_b_end, 16);
    let sec_c_raw = (header.column_count as usize)
        .checked_mul(24)
        .ok_or_else(|| RpfError::InvalidHeader("section C overflow".into()))?;
    let sec_c_end = sec_c_start
        .checked_add(sec_c_raw)
        .ok_or_else(|| RpfError::InvalidHeader("section C end overflow".into()))?;

    let main_cols = (header.column_count - header.trailer_column_count) as usize;
    let trailer_cols = header.trailer_column_count as usize;
    let idx_w = header.index_width as usize;

    let sec_d_start = align_up(sec_c_end, idx_w);
    let sec_d_raw = (header.entry_count as usize)
        .checked_mul(main_cols)
        .and_then(|n| n.checked_mul(idx_w))
        .ok_or_else(|| RpfError::InvalidHeader("section D overflow".into()))?;
    let sec_d_end = sec_d_start
        .checked_add(sec_d_raw)
        .ok_or_else(|| RpfError::InvalidHeader("section D end overflow".into()))?;
    let sec_e_start = align_up(sec_d_end, 8);

    let toc_end = header.toc_end as usize;
    let front_size = header.front_size as usize;
    if sec_e_start > toc_end {
        return Err(RpfError::InvalidHeader(format!(
            "section E start (0x{sec_e_start:X}) exceeds toc_end (0x{toc_end:X})"
        )));
    }

    let trailer_idx_start = toc_end;
    let trailer_idx_raw = (header.entry_count as usize)
        .checked_mul(trailer_cols)
        .and_then(|n| n.checked_mul(idx_w))
        .ok_or_else(|| RpfError::InvalidHeader("trailer index overflow".into()))?;
    let trailer_idx_end = trailer_idx_start
        .checked_add(trailer_idx_raw)
        .ok_or_else(|| RpfError::InvalidHeader("trailer index end overflow".into()))?;
    let trailer_data_start = align_up(trailer_idx_end, 8);

    if trailer_cols > 0 && trailer_data_start > front_size {
        return Err(RpfError::InvalidHeader(format!(
            "trailer data start (0x{trailer_data_start:X}) exceeds front_size (0x{front_size:X})"
        )));
    }

    Ok(TocLayout {
        sec_a_start,
        sec_a_end,
        sec_b_start,
        sec_b_end,
        sec_c_start,
        sec_c_end,
        sec_d_start,
        sec_d_end,
        sec_e_start,
        toc_end,
        trailer_idx_start,
        trailer_idx_end,
        trailer_data_start,
        front_size,
    })
}

/// Decrypt (if needed) and parse the full TOC from `front_bytes[0..header.front_size]`.
pub fn parse_toc(
    header: &Header,
    front_bytes: &[u8],
    keys: &dyn KeyProvider,
) -> RpfResult<ParsedToc> {
    let layout = compute_toc_layout(header)?;
    if front_bytes.len() < layout.front_size {
        return Err(RpfError::TruncatedToc(front_bytes.len()));
    }

    let mut work = front_bytes[..layout.front_size].to_vec();

    // Stream 1 decryption (when toc_cipher != 0).
    let stream1_end = if header.stream1_includes_b() {
        layout
            .sec_b_end
            .saturating_sub(header.section_b_tail_len as usize)
            .max(layout.sec_a_start)
    } else {
        layout.sec_a_end
    };

    if header.is_toc_encrypted() {
        let desc = header.cipher_descriptor();
        let key_id = match desc {
            4 => TOC_KEY_DEFAULT,
            1 => TOC_KEY_ALT,
            other => {
                return Err(RpfError::Crypto(format!(
                    "unsupported TOC cipher descriptor {other}"
                )))
            }
        };
        let key = keys
            .decrypt_key(key_id)
            .map_err(|e| RpfError::Crypto(e.to_string()))?;
        let c0: [u8; 16] = work
            .get(layout.sec_a_start..layout.sec_a_start + 16)
            .ok_or(RpfError::TruncatedToc(layout.sec_a_start + 16))?
            .try_into()
            .map_err(|_| RpfError::TruncatedToc(layout.sec_a_start + 16))?;
        let (tables, iv) = keys
            .resolve_toc_decrypt(desc, key_id, &c0, header.chunk_dir_count)
            .map_err(|e| RpfError::Crypto(e.to_string()))?;

        let s1_slice = work
            .get_mut(layout.sec_a_start..stream1_end)
            .ok_or(RpfError::TruncatedToc(stream1_end))?;
        if s1_slice.len() % 16 != 0 {
            return Err(RpfError::Crypto(format!(
                "TOC stream 1 length ({}) is not 16-byte aligned",
                s1_slice.len()
            )));
        }
        cbc_decrypt(tables, key, &iv, s1_slice).map_err(|e| RpfError::Crypto(e.to_string()))?;
    }

    // Snapshot for RSA-2048 double-SHA-256 signature verification:
    // matches retail game verifier order (stream 1 decrypted, stream 2 & trailer still on-disk).
    let sig_check_buf = work.clone();

    // Parse Section A chunk directory & locate chunk 1 (per-archive key) and chunk 6 (signature).
    let mut chunk_key: Option<TocKeyChunk> = None;
    let mut signature: Option<SignatureChunk> = None;
    let mut types_present: Vec<u8> = Vec::new();
    let mut chunk_dir_entries: Vec<(u16, usize)> =
        Vec::with_capacity(header.chunk_dir_count as usize);

    for i in 0..header.chunk_dir_count as usize {
        let off = layout.sec_a_start + i * 8;
        let id = rd16(&work, off)?;
        let b_rel = rd32(&work, off + 4)? as usize;
        let b_abs = layout
            .sec_b_start
            .checked_add(b_rel)
            .ok_or_else(|| RpfError::InvalidHeader("chunk dir offset overflow".into()))?;
        if b_abs > layout.sec_b_end {
            return Err(RpfError::InvalidHeader(format!(
                "chunk id {id} offset 0x{b_rel:X} outside section B (0x{:X})",
                header.section_b_size
            )));
        }
        chunk_dir_entries.push((id, b_abs));
    }
    let section_b_chunk_ids: Vec<u16> = chunk_dir_entries.iter().map(|(id, _)| *id).collect();
    let unpreserved_section_b_chunks: Vec<u16> = chunk_dir_entries
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| {
            !matches!(
                *id,
                CHUNK_ID_TOC_KEY
                    | CHUNK_ID_LINKED
                    | CHUNK_ID_TEX_HASHES
                    | CHUNK_ID_TRAILING_KEY
                    | CHUNK_ID_SIGNATURE
                    | CHUNK_ID_TYPES
                    | CHUNK_ID_MAP_KINDS
            )
        })
        .collect();

    // Parse chunk 1 & chunk 6 first (they sit inside stream 1).
    for &(id, b_abs) in &chunk_dir_entries {
        match id {
            CHUNK_ID_TOC_KEY => {
                if b_abs + 22 <= layout.sec_b_end {
                    let key_id = rd32(&work, b_abs)?;
                    let alg = rd16(&work, b_abs + 4)?;
                    let mut iv = [0u8; 16];
                    iv.copy_from_slice(&work[b_abs + 6..b_abs + 22]);
                    chunk_key = Some(TocKeyChunk { key_id, alg, iv });
                }
            }
            CHUNK_ID_SIGNATURE if b_abs + 4 + 256 <= layout.sec_b_end => {
                let scheme = work[b_abs];
                let key_id = rd16(&work, b_abs + 2)?;
                let mut sig_bytes = [0u8; 256];
                sig_bytes.copy_from_slice(&work[b_abs + 4..b_abs + 4 + 256]);
                signature = Some(SignatureChunk {
                    scheme,
                    key_id,
                    sig_file_offset: b_abs + 4,
                    sig_bytes,
                });
            }
            _ => {}
        }
    }

    // Stream 2 (rest of TOC) + Trailer CBC decryption using chunk 1's key & IV.
    if header.is_toc_encrypted() {
        if let Some(ck) = chunk_key {
            if ck.alg != 0x10 {
                return Err(RpfError::Crypto(format!(
                    "unsupported TOC chunk-1 alg 0x{:04X}",
                    ck.alg
                )));
            }
            let tables = keys
                .decrypt_tables()
                .map_err(|e| RpfError::Crypto(e.to_string()))?;
            let key = keys
                .decrypt_key(ck.key_id)
                .map_err(|e| RpfError::Crypto(e.to_string()))?;

            if stream1_end < layout.toc_end {
                let s2 = work
                    .get_mut(stream1_end..layout.toc_end)
                    .ok_or(RpfError::TruncatedToc(layout.toc_end))?;
                let aligned = (s2.len() / 16) * 16;
                cbc_decrypt(tables, key, &ck.iv, &mut s2[..aligned])
                    .map_err(|e| RpfError::Crypto(e.to_string()))?;
            }
            if layout.toc_end < layout.front_size {
                let tr = work
                    .get_mut(layout.toc_end..layout.front_size)
                    .ok_or(RpfError::TruncatedToc(layout.front_size))?;
                let aligned = (tr.len() / 16) * 16;
                cbc_decrypt(tables, key, &ck.iv, &mut tr[..aligned])
                    .map_err(|e| RpfError::Crypto(e.to_string()))?;
            }
        }
    }

    // Now parse chunk 9 (entry types present) after stream 2 decryption.
    for &(id, b_abs) in &chunk_dir_entries {
        if id == CHUNK_ID_TYPES && b_abs < layout.sec_b_end {
            let count = work[b_abs] as usize;
            let end = b_abs.saturating_add(1 + count).min(layout.sec_b_end);
            types_present = work[b_abs + 1..end].to_vec();
        }
    }

    // Parse Section C column descriptors.
    let col_count = header.column_count as usize;
    let main_cols = col_count - header.trailer_column_count as usize;
    let mut columns = Vec::with_capacity(col_count);
    let mut unknown_columns = Vec::new();
    let mut has_array_columns = false;
    let mut has_extra_inline_columns = false;
    let mut has_joaat_column = false;
    let mut has_digest_column = false;
    let mut has_cipher_column = false;
    let mut has_group_tag_column = false;

    for i in 0..col_count {
        let off = layout.sec_c_start + i * 24;
        let hash = rd64(&work, off)?;
        let value_count = rd32(&work, off + 8)?;
        let data_offset = rd32(&work, off + 12)?;
        let stride = rd16(&work, off + 16)?;
        let flag = rd16(&work, off + 18)?;
        let extra = rd32(&work, off + 20)?;
        let is_trailer = i >= main_cols || (flag & 1) != 0;

        if !is_known_column(hash) {
            unknown_columns.push(hash);
        }
        if KNOWN_ARRAY_COLS.contains(&hash) {
            has_array_columns = true;
        }
        if KNOWN_EXTRA_INLINE_COLS.contains(&hash) {
            has_extra_inline_columns = true;
        }
        if hash == COL_JOAAT {
            has_joaat_column = true;
        }
        if hash == COL_DIGEST {
            has_digest_column = true;
        }
        if hash == COL_CIPHER {
            has_cipher_column = true;
        }
        if hash == COL_GROUP_TAG {
            has_group_tag_column = true;
        }

        columns.push(ColumnDesc {
            hash,
            value_count,
            data_offset,
            stride,
            is_trailer,
            extra,
        });
    }

    let entry_count = header.entry_count as usize;
    let idx_w = header.index_width;
    let mut entries = Vec::with_capacity(entry_count.min(200_000));
    let mut chunk_table_format_default = 3u8;

    for e_idx in 0..entry_count {
        let mut name64 = 0u64;
        let mut joaat = None;
        let mut location: Option<EntryLocation> = None;
        let mut is_resource = false;
        let mut cipher = None;
        let mut chunk_format = None;
        let mut chunks = Vec::new();
        let mut digest = None;
        let mut group_tag = None;

        for (c_idx, col) in columns.iter().enumerate() {
            let (idx_off, base, section_limit) = if c_idx < main_cols {
                let row_stride = main_cols * idx_w as usize;
                (
                    layout.sec_d_start + e_idx * row_stride + c_idx * idx_w as usize,
                    layout.sec_e_start,
                    layout.toc_end,
                )
            } else {
                let t_idx = c_idx - main_cols;
                let t_cols = col_count - main_cols;
                let row_stride = t_cols * idx_w as usize;
                (
                    layout.trailer_idx_start + e_idx * row_stride + t_idx * idx_w as usize,
                    layout.trailer_data_start,
                    layout.front_size,
                )
            };

            let Some(val_idx) = read_index(&work, idx_off, idx_w)? else {
                continue;
            };
            if val_idx >= col.value_count as usize {
                return Err(RpfError::CorruptToc(format!(
                    "entry {e_idx} col 0x{:016X} index {val_idx} >= count {}",
                    col.hash, col.value_count
                )));
            }
            let val_off = base
                .checked_add(col.data_offset as usize)
                .and_then(|v| v.checked_add(val_idx.checked_mul(col.stride as usize)?))
                .ok_or_else(|| RpfError::CorruptToc("column value offset overflow".into()))?;
            let val_end = val_off
                .checked_add(col.stride as usize)
                .ok_or_else(|| RpfError::CorruptToc("column value end overflow".into()))?;
            if val_end > section_limit {
                return Err(RpfError::TruncatedToc(val_end));
            }

            match col.hash {
                COL_NAME64 if col.stride >= 8 => {
                    name64 = rd64(&work, val_off)?;
                }
                COL_JOAAT if col.stride >= 4 => {
                    joaat = Some(rd32(&work, val_off)?);
                }
                COL_LOC_24 if col.stride >= 24 => {
                    let w0 = rd64(&work, val_off)?;
                    let w1 = rd64(&work, val_off + 8)?;
                    let w2 = rd64(&work, val_off + 16)?;
                    location = Some(EntryLocation {
                        offset: (w0 & 0x00FF_FFFF_FFFF) << 4,
                        stored_size: (w1 & 0x00FF_FFFF_FFFF) << 4,
                        decoded_size: w2 & 0x0FFF_FFFF_FFFF,
                        type_id: work[val_off + 5],
                        deflate_flag: work[val_off + 6],
                        virtual_word: None,
                        physical_word: None,
                    });
                }
                COL_LOC_RESOURCE if col.stride >= 20 => {
                    let v_word = rd32(&work, val_off)?;
                    let p_word = rd32(&work, val_off + 4)?;
                    let stored_u32 = rd32(&work, val_off + 8)?;
                    let offset_u32 = rd32(&work, val_off + 12)?;
                    let v_size = (v_word & 0x7FFF_FFF0) as u64;
                    let p_size = (p_word & 0xFFFF_FFF0) as u64;
                    is_resource = true;
                    location = Some(EntryLocation {
                        offset: (offset_u32 as u64) << 4,
                        stored_size: (stored_u32 as u64) << 4,
                        decoded_size: v_size + p_size,
                        type_id: work[val_off + 0x10],
                        deflate_flag: work[val_off + 0x11],
                        virtual_word: Some(v_word),
                        physical_word: Some(p_word),
                    });
                }
                COL_LOC_16 if col.stride >= 16 => {
                    let stored_u32 = rd32(&work, val_off)?;
                    let offset_u32 = rd32(&work, val_off + 4)?;
                    let w1 = rd64(&work, val_off + 8)?;
                    location = Some(EntryLocation {
                        offset: (offset_u32 as u64) << 4,
                        stored_size: (stored_u32 as u64) << 4,
                        decoded_size: w1 & 0x0000_FFFF_FFFF_FFFF,
                        type_id: work[val_off + 0x0E],
                        deflate_flag: work[val_off + 0x0F],
                        virtual_word: None,
                        physical_word: None,
                    });
                }
                COL_CIPHER if col.stride >= 64 => {
                    let mut iv = [0u8; 16];
                    iv.copy_from_slice(&work[val_off + 6..val_off + 22]);
                    cipher = Some(FileCipherParams {
                        key_id: rd32(&work, val_off)?,
                        alg: rd16(&work, val_off + 4)?,
                        iv,
                        head: rd64(&work, val_off + 0x18)?,
                        enc: rd64(&work, val_off + 0x20)?,
                        skip: rd64(&work, val_off + 0x28)?,
                        tail: rd64(&work, val_off + 0x30)?,
                        flags: rd32(&work, val_off + 0x38)?,
                    });
                }
                COL_CHUNKS if col.stride >= 8 => {
                    let rel = rd32(&work, val_off)? as usize;
                    let count = rd16(&work, val_off + 4)? as usize;
                    let _elem_size = work[val_off + 6]; // always 8 in 1.0.2.1
                    let fmt = work[val_off + 7];
                    chunk_format = Some(fmt);
                    chunk_table_format_default = fmt;
                    let table_off = val_off.checked_add(rel).ok_or_else(|| {
                        RpfError::CorruptChunk("chunk table offset overflow".into())
                    })?;
                    let table_end = table_off
                        .checked_add(count.checked_mul(8).ok_or_else(|| {
                            RpfError::CorruptChunk("chunk table size overflow".into())
                        })?)
                        .ok_or_else(|| RpfError::CorruptChunk("chunk table end overflow".into()))?;
                    if table_end > section_limit {
                        return Err(RpfError::TruncatedToc(table_end));
                    }
                    let mut running = 0u64;
                    chunks.reserve(count);
                    for k in 0..count {
                        let w = rd64(&work, table_off + k * 8)?;
                        let desc = ChunkDesc::decode(fmt, w, running)?;
                        running = running.checked_add(desc.aligned_total()).ok_or_else(|| {
                            RpfError::CorruptChunk("chunk offset overflow".into())
                        })?;
                        chunks.push(desc);
                    }
                }
                COL_DIGEST if col.stride >= 8 => {
                    digest = Some(rd64(&work, val_off)?);
                }
                COL_GROUP_TAG if col.stride >= 8 => {
                    group_tag = Some(rd64(&work, val_off)?);
                }
                _ => {
                    // Preserved unknown/auxiliary columns stay untouched.
                }
            }
        }

        let location = location.ok_or_else(|| {
            RpfError::CorruptToc(format!("entry {e_idx} is missing a location column"))
        })?;

        entries.push(Entry {
            index: e_idx as u32,
            name64,
            joaat,
            location,
            cipher,
            chunk_format,
            chunks,
            digest,
            group_tag,
            is_resource,
        });
    }

    // Capture Section B chunk byte spans (after stream-2 decryption).
    let mut sorted_b_offsets: Vec<usize> = chunk_dir_entries.iter().map(|(_, o)| *o).collect();
    sorted_b_offsets.sort_unstable();
    sorted_b_offsets.dedup();
    let mut preserved_section_b_chunks = Vec::new();
    let mut section_b_summaries = Vec::with_capacity(chunk_dir_entries.len());
    for &(id, b_abs) in &chunk_dir_entries {
        let end = sorted_b_offsets
            .iter()
            .copied()
            .find(|&o| o > b_abs)
            .unwrap_or(layout.sec_b_end)
            .min(layout.sec_b_end);
        let raw = work.get(b_abs..end).unwrap_or(&[]);
        let preserved = matches!(
            id,
            CHUNK_ID_TOC_KEY
                | CHUNK_ID_LINKED
                | CHUNK_ID_TEX_HASHES
                | CHUNK_ID_SIGNATURE
                | CHUNK_ID_TYPES
                | CHUNK_ID_MAP_KINDS
        );
        if matches!(
            id,
            CHUNK_ID_LINKED | CHUNK_ID_TEX_HASHES | CHUNK_ID_MAP_KINDS
        ) {
            preserved_section_b_chunks.push(PreservedSectionBChunk {
                id,
                raw_bytes: raw.to_vec(),
            });
        }
        section_b_summaries.push(SectionBChunkSummary {
            id,
            offset: b_abs,
            size: raw.len(),
            preserved,
            hex_sample: to_hex_sample(raw, 64),
        });
    }

    // Capture preserved extra inline columns, out-of-line array columns, and unknown column samples.
    let mut preserved_inline_columns = Vec::new();
    let mut preserved_array_columns = Vec::new();
    let mut unknown_column_samples = Vec::new();
    let mut has_unpreserved_array_columns = false;

    for (c_idx, col) in columns.iter().enumerate() {
        let is_trailer_sec = c_idx >= main_cols;
        let (idx_base, row_stride, data_base, section_limit) = if !is_trailer_sec {
            (
                layout.sec_d_start,
                main_cols * idx_w as usize,
                layout.sec_e_start,
                layout.toc_end,
            )
        } else {
            let t_cols = col_count - main_cols;
            (
                layout.trailer_idx_start,
                t_cols * idx_w as usize,
                layout.trailer_data_start,
                layout.front_size,
            )
        };
        let col_slot = if !is_trailer_sec {
            c_idx
        } else {
            c_idx - main_cols
        };
        let mut entry_indices = Vec::with_capacity(entry_count.min(200_000));
        for e_idx in 0..entry_count {
            let idx_off = idx_base + e_idx * row_stride + col_slot * idx_w as usize;
            entry_indices.push(read_index(&work, idx_off, idx_w)?.map(|v| v as u32));
        }

        if KNOWN_EXTRA_INLINE_COLS.contains(&col.hash) {
            let mut values = Vec::with_capacity((col.value_count as usize).min(200_000));
            let stride = col.stride as usize;
            let mut valid = true;
            for vi in 0..col.value_count as usize {
                let off_opt = data_base
                    .checked_add(col.data_offset as usize)
                    .and_then(|v| v.checked_add(vi.checked_mul(stride)?));
                let Some(val_off) = off_opt else {
                    valid = false;
                    break;
                };
                let Some(val_end) = val_off.checked_add(stride) else {
                    valid = false;
                    break;
                };
                if val_end > section_limit {
                    valid = false;
                    break;
                }
                values.push(work[val_off..val_end].to_vec());
            }
            if valid {
                preserved_inline_columns.push(PreservedInlineColumn {
                    hash: col.hash,
                    stride: col.stride,
                    is_trailer: is_trailer_sec,
                    extra: col.extra,
                    values,
                    entry_indices,
                });
            } else {
                has_unpreserved_array_columns = true;
            }
        } else if KNOWN_ARRAY_COLS.contains(&col.hash) {
            if col.stride != 8 {
                has_unpreserved_array_columns = true;
                continue;
            }
            let mut slots = Vec::with_capacity((col.value_count as usize).min(200_000));
            let mut valid = true;
            for vi in 0..col.value_count as usize {
                let off_opt = data_base
                    .checked_add(col.data_offset as usize)
                    .and_then(|v| v.checked_add(vi.checked_mul(8)?));
                let Some(slot_off) = off_opt else {
                    valid = false;
                    break;
                };
                if slot_off.saturating_add(8) > section_limit {
                    valid = false;
                    break;
                }
                let rel = rd32(&work, slot_off)? as usize;
                let cnt = rd16(&work, slot_off + 4)? as usize;
                let elem_size = work[slot_off + 6];
                let meta_byte = work[slot_off + 7];
                let raw_elements = if cnt == 0 || elem_size == 0 {
                    Vec::new()
                } else {
                    let Some(table_off) = slot_off.checked_add(rel) else {
                        valid = false;
                        break;
                    };
                    let Some(byte_len) = cnt.checked_mul(elem_size as usize) else {
                        valid = false;
                        break;
                    };
                    let Some(table_end) = table_off.checked_add(byte_len) else {
                        valid = false;
                        break;
                    };
                    if table_end > section_limit {
                        valid = false;
                        break;
                    }
                    work[table_off..table_end].to_vec()
                };
                slots.push(PreservedArraySlot {
                    elem_size,
                    meta_byte,
                    raw_elements,
                });
            }
            if valid {
                preserved_array_columns.push(PreservedArrayColumn {
                    hash: col.hash,
                    is_trailer: is_trailer_sec,
                    extra: col.extra,
                    slots,
                    entry_indices,
                });
            } else {
                has_unpreserved_array_columns = true;
            }
        } else if !is_known_column(col.hash) {
            let start = data_base
                .saturating_add(col.data_offset as usize)
                .min(section_limit);
            let total_bytes = (col.value_count as usize).saturating_mul(col.stride as usize);
            let end = start.saturating_add(total_bytes).min(section_limit);
            unknown_column_samples.push(RawColumnSample {
                hash: col.hash,
                value_count: col.value_count,
                stride: col.stride,
                is_trailer: is_trailer_sec,
                extra: col.extra,
                hex_sample: to_hex_sample(&work[start..end], 64),
            });
        }
    }

    Ok(ParsedToc {
        header: header.clone(),
        entries,
        types_present,
        columns,
        unknown_columns,
        unknown_column_samples,
        has_array_columns,
        has_unpreserved_array_columns,
        has_extra_inline_columns,
        has_joaat_column,
        has_digest_column,
        has_cipher_column,
        has_group_tag_column,
        section_b_chunk_ids,
        unpreserved_section_b_chunks,
        preserved_section_b_chunks,
        section_b_summaries,
        preserved_inline_columns,
        preserved_array_columns,
        chunk_key,
        signature,
        sig_check_buf,
        chunk_table_format_default,
    })
}

fn to_hex_sample(bytes: &[u8], max_bytes: usize) -> String {
    bytes
        .iter()
        .take(max_bytes)
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}
