//! Clean-room `RDS5` / `ETPF` (`.ttpf`) texture store reader & mip decoder
//! matching verified `bcpack-rs/src/ttpf.rs` specification.

use crate::texture::codec::{
    decode_blocks_to_rgba, decompress_zlib_exact, detile_level, dxgi_block_info, gfx10_mip_chain,
};
use crate::{AssetError, AssetResult};
use fast_bcpack::Tables as BcPackTables;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;

pub const CODEC_STORED: u8 = 0x00;
pub const CODEC_ZLIB: u8 = 0x20;
pub const CODEC_BC1: u8 = 0x04;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtpfChunk {
    pub index: usize,
    pub file_off: u64,
    pub file_len: u64,
    pub pad: u64,
    pub vstart: u64,
    pub vlen: u64,
    pub codec: u8,
}

impl TtpfChunk {
    pub fn from_words(index: usize, a: u32, b: u32, next_a: u32, next_b: u32) -> AssetResult<Self> {
        let file_off = ((a & 0x03FF_FFFF) as u64) << 8;
        let end = ((next_a & 0x03FF_FFFF) as u64) << 8;
        let virtual_at =
            |a: u32, b: u32| (((a >> 30) as u64) | (((b & 0x000F_FFFF) as u64) << 2)) << 12;
        let vstart = virtual_at(a, b);
        let vend = virtual_at(next_a, next_b);
        let pad = (b >> 20) as u64;
        if end < file_off || vend < vstart || pad > end - file_off {
            return Err(AssetError::InvalidFormat(format!(
                "invalid RDS5 chunk {index} extent or padding"
            )));
        }
        Ok(Self {
            index,
            file_off,
            file_len: end - file_off,
            pad,
            vstart,
            vlen: vend - vstart,
            codec: ((a >> 24) & 0x3C) as u8,
        })
    }

    pub fn data_len(&self) -> u64 {
        self.file_len.saturating_sub(self.pad)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtpfTexture {
    pub index: usize,
    pub hash: u64,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub non_tail: u32,
    pub dimension: u32,
    pub dxgi: u32,
    pub array_size: u32,
    pub tile_mode: u32,
    pub vstart: u64,
}

enum Source {
    Memory(Vec<u8>),
    File(Mutex<File>),
}

pub struct TtpfStore {
    source: Source,
    file_len: u64,
    pub vsize: u64,
    pub chunks: Vec<TtpfChunk>,
    pub etpf_off: u64,
}

fn u32le(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

impl TtpfStore {
    pub fn open(path: &Path) -> AssetResult<Self> {
        let f = File::open(path)?;
        let len = f.metadata()?.len();
        Self::from_source(Source::File(Mutex::new(f)), len)
    }

    pub fn from_bytes(data: Vec<u8>) -> AssetResult<Self> {
        let len = data.len() as u64;
        Self::from_source(Source::Memory(data), len)
    }

    fn read_range(&self, at: u64, len: usize) -> AssetResult<Cow<'_, [u8]>> {
        if at.checked_add(len as u64).is_none_or(|e| e > self.file_len) {
            return Err(AssetError::InvalidFormat("RDS5 read outside store bounds".into()));
        }
        match &self.source {
            Source::Memory(d) => {
                let s = usize::try_from(at).map_err(|_| AssetError::InvalidFormat("offset overflow".into()))?;
                Ok(Cow::Borrowed(&d[s..s + len]))
            }
            Source::File(mutex) => {
                let mut out = vec![0u8; len];
                let mut f = mutex
                    .lock()
                    .map_err(|_| AssetError::Codec("store mutex poisoned".into()))?;
                f.seek(SeekFrom::Start(at))?;
                f.read_exact(&mut out)?;
                Ok(Cow::Owned(out))
            }
        }
    }

    fn from_source(source: Source, file_len: u64) -> AssetResult<Self> {
        let mut store = Self {
            source,
            file_len,
            vsize: 0,
            chunks: Vec::new(),
            etpf_off: 0,
        };
        let header = store.read_range(0, 0x18)?;
        if &header[..4] != b"RDS5" {
            return Err(AssetError::InvalidFormat("missing RDS5 magic".into()));
        }
        let n = u32le(&header, 4) as usize;
        if n < 2 {
            return Err(AssetError::InvalidFormat("RDS5 chunk table too small".into()));
        }
        let vsize = u32le(&header, 8) as u64 | ((u32le(&header, 12) as u64 & 0xFF_FFFF) << 32);
        let etpf_off = (u32le(&header, 16) as u64) << 8;
        let mut tbl_len = n
            .checked_mul(8)
            .ok_or_else(|| AssetError::InvalidFormat("RDS5 table size overflow".into()))?;
        let mut tbl_end = 0x18u64
            .checked_add(tbl_len as u64)
            .ok_or_else(|| AssetError::InvalidFormat("RDS5 table end overflow".into()))?;
        let n = if etpf_off != 0 && tbl_end > etpf_off {
            if n < 3 || tbl_end - 8 != etpf_off {
                return Err(AssetError::InvalidFormat("RDS5 chunk table overlaps ETPF".into()));
            }
            tbl_len -= 8;
            tbl_end = etpf_off;
            n - 1
        } else {
            n
        };
        let table = store.read_range(0x18, tbl_len)?;
        let ent = |i: usize| (u32le(&table, 8 * i), u32le(&table, 8 * i + 4));
        let n = if n >= 3 && ent(n - 1) == (0, 0) { n - 1 } else { n };

        let mut chunks = Vec::with_capacity(n - 1);
        for i in 0..n - 1 {
            let (a, b) = ent(i);
            let (a2, b2) = ent(i + 1);
            let c = TtpfChunk::from_words(i, a, b, a2, b2)?;
            if c.vstart.checked_add(c.vlen).is_none_or(|e| e > vsize)
                || c.file_off < tbl_end
                || c.file_off.checked_add(c.file_len).is_none_or(|e| e > file_len)
            {
                return Err(AssetError::InvalidFormat(format!("RDS5 chunk {i} outside store")));
            }
            chunks.push(c);
        }
        drop(header);
        drop(table);
        store.vsize = vsize;
        store.etpf_off = etpf_off;
        store.chunks = chunks;
        Ok(store)
    }

    pub fn textures(&self) -> AssetResult<Vec<TtpfTexture>> {
        let hdr = self.read_range(self.etpf_off, 16)?;
        if &hdr[..4] != b"ETPF" {
            return Err(AssetError::InvalidFormat("missing ETPF magic".into()));
        }
        let count = u32le(&hdr, 8) as usize;
        let len = count
            .checked_mul(24)
            .ok_or_else(|| AssetError::InvalidFormat("ETPF size overflow".into()))?;
        let bytes = self.read_range(self.etpf_off + 16, len)?;
        let d = bytes.as_ref();
        let hash_base = count * 16;
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let o = 16 * i;
            let (d0, d1, d2) = (u32le(d, o), u32le(d, o + 4), u32le(d, o + 8));
            let h = u32le(d, hash_base + 8 * i) as u64
                | ((u32le(d, hash_base + 8 * i + 4) as u64) << 32);
            out.push(TtpfTexture {
                index: i,
                hash: h,
                width: (d0 & 0x3FFF) + 1,
                height: ((d0 >> 14) & 0x3FFF) + 1,
                mips: ((d0 >> 28) + (d1 & 7)).max(1),
                non_tail: d1 & 7,
                dimension: (d1 >> 21) & 3,
                dxgi: (d1 & 0x3FF) >> 3,
                array_size: ((d1 >> 10) & 0x7FF) + 1,
                tile_mode: (d1 >> 24) & 0xF,
                vstart: ((d2 & 0x1F_FFFF) as u64) << 12,
            });
        }
        Ok(out)
    }

    /// O(log N) lookup of chunks covering virtual range `[a, b)`.
    pub fn locate(&self, a: u64, b: u64) -> AssetResult<Vec<(usize, u64, u64)>> {
        if a > b || b > self.vsize {
            return Err(AssetError::InvalidFormat("virtual range outside RDS5 store".into()));
        }
        let mut out = Vec::new();
        let mut pos = a;
        while pos < b {
            let idx = self.chunks.partition_point(|c| c.vstart <= pos);
            if idx == 0 {
                return Err(AssetError::InvalidFormat("virtual range before first chunk".into()));
            }
            let c = &self.chunks[idx - 1];
            let end = c.vstart + c.vlen;
            if c.vlen == 0 || pos >= end {
                return Err(AssetError::InvalidFormat("virtual range gap".into()));
            }
            let take_end = b.min(end);
            out.push((idx - 1, pos - c.vstart, take_end - c.vstart));
            pos = take_end;
        }
        Ok(out)
    }

    pub fn decode_chunk(&self, i: usize, bcpack_tables: Option<&BcPackTables>) -> AssetResult<Vec<u8>> {
        let c = self
            .chunks
            .get(i)
            .ok_or_else(|| AssetError::InvalidFormat(format!("chunk {i} out of range")))?;
        let raw_with_pad = self.read_range(c.file_off, c.file_len as usize)?;
        let payload = &raw_with_pad[..c.data_len() as usize];
        match c.codec {
            CODEC_STORED => {
                if payload.len() as u64 != c.vlen {
                    return Err(AssetError::InvalidFormat("stored chunk size mismatch".into()));
                }
                Ok(payload.to_vec())
            }
            CODEC_ZLIB => decompress_zlib_exact(payload, c.vlen as usize),
            code if matches!(code, 0x04 | 0x08 | 0x0C | 0x10 | 0x14 | 0x18 | 0x1C) => {
                let bc = code >> 2; // 1..=7
                let tables = bcpack_tables.ok_or_else(|| {
                    AssetError::Codec(format!(
                        "chunk {i} uses Xbox BCPack BC{bc}; supply bcpack-tables.bin to decode"
                    ))
                })?;
                let mut out = vec![0u8; c.vlen as usize];
                fast_bcpack::decode(bc, payload, &mut out, tables)
                    .map_err(|e| AssetError::Codec(e.to_string()))?;
                Ok(out)
            }
            other => Err(AssetError::Unverified(format!(
                "unknown RDS5 chunk codec 0x{other:02X}"
            ))),
        }
    }

    /// Decode texture `tex` mip level `mip` into linear blocks and optionally RGBA preview.
    pub fn decode_texture_mip(
        &self,
        tex: &TtpfTexture,
        mip: usize,
        bcpack_tables: Option<&BcPackTables>,
    ) -> AssetResult<(Vec<u8>, u32, u32)> {
        let is_64k = tex.tile_mode == 0;
        let (places, _) = gfx10_mip_chain(tex.dxgi, tex.width, tex.height, tex.mips, is_64k, tex.non_tail)?;
        let place = places
            .get(mip)
            .ok_or_else(|| AssetError::InvalidFormat(format!("mip {mip} out of range")))?;
        let spans = self.locate(tex.vstart + place.off, tex.vstart + place.off + place.len)?;
        let mut tiled = Vec::with_capacity(place.len as usize);
        for (ci, from, to) in spans {
            let chunk_data = self.decode_chunk(ci, bcpack_tables)?;
            tiled.extend_from_slice(&chunk_data[from as usize..to as usize]);
        }
        let linear = detile_level(&tiled, place, tex.dxgi, is_64k)?;
        Ok((linear, place.w, place.h))
    }

    pub fn decode_texture_rgba(
        &self,
        tex: &TtpfTexture,
        bcpack_tables: Option<&BcPackTables>,
    ) -> AssetResult<Vec<u8>> {
        let _ = dxgi_block_info(tex.dxgi);
        let (linear, lw, lh) = self.decode_texture_mip(tex, 0, bcpack_tables)?;
        decode_blocks_to_rgba(&linear, lw, lh, tex.dxgi)
    }

    /// Build a minimal valid `RDS5` + `ETPF` store using `CODEC_STORED` or `CODEC_ZLIB`
    /// (used by synthetic fixtures and unit tests).
    pub fn build_stored_store(textures: &[(u64, u32, u32, u32, u32, Vec<u8>)]) -> AssetResult<Vec<u8>> {
        // Each tuple: (hash, width, height, mips, dxgi, tiled_bytes)
        let chunk_table_entries = textures.len() + 1; // + sentinel
        let header_and_table = 0x18 + chunk_table_entries * 8;
        let data_start = header_and_table.next_multiple_of(256);

        let mut chunks_meta = Vec::with_capacity(chunk_table_entries);
        let mut payload = Vec::new();
        let mut etpf_descs = Vec::with_capacity(textures.len() * 16);
        let mut etpf_hashes = Vec::with_capacity(textures.len() * 8);
        let mut v_cursor = 0u64;

        for (hash, w, h, mips, dxgi, bytes) in textures {
            let v_aligned_len = bytes.len().next_multiple_of(4096) as u64;
            let file_off = (data_start + payload.len()) as u64;
            let f_aligned_len = bytes.len().next_multiple_of(256);
            let pad = (f_aligned_len - bytes.len()) as u32;

            let a = (((file_off >> 8) as u32) & 0x03FF_FFFF)
                | ((CODEC_STORED as u32) << 24)
                | ((((v_cursor >> 12) as u32) & 0x3) << 30);
            let b = (((v_cursor >> 14) as u32) & 0x000F_FFFF) | (pad << 20);
            chunks_meta.push((a, b));

            payload.extend_from_slice(bytes);
            payload.resize(payload.len() + pad as usize, 0);

            // ETPF descriptor (tile_mode = 1 -> 4 KiB Gfx10).
            let d0 = (w - 1) | ((h - 1) << 14) | (mips << 28);
            let d1 = (dxgi << 3) | (1 << 21) | (1 << 24);
            let d2 = ((v_cursor >> 12) as u32) & 0x1F_FFFF;
            etpf_descs.extend_from_slice(&d0.to_le_bytes());
            etpf_descs.extend_from_slice(&d1.to_le_bytes());
            etpf_descs.extend_from_slice(&d2.to_le_bytes());
            etpf_descs.extend_from_slice(&0u32.to_le_bytes());
            etpf_hashes.extend_from_slice(&hash.to_le_bytes());

            v_cursor += v_aligned_len;
        }

        // End sentinel row.
        let end_file_off = (data_start + payload.len()) as u64;
        let sa = (((end_file_off >> 8) as u32) & 0x03FF_FFFF)
            | ((((v_cursor >> 12) as u32) & 0x3) << 30);
        let sb = ((v_cursor >> 14) as u32) & 0x000F_FFFF;
        chunks_meta.push((sa, sb));

        let etpf_off = end_file_off as usize;
        let mut out = vec![0u8; data_start];
        out[0..4].copy_from_slice(b"RDS5");
        out[4..8].copy_from_slice(&(chunk_table_entries as u32).to_le_bytes());
        out[8..12].copy_from_slice(&(v_cursor as u32).to_le_bytes());
        out[12..16].copy_from_slice(&(((v_cursor >> 32) as u32) & 0xFF_FFFF).to_le_bytes());
        out[16..20].copy_from_slice(&((etpf_off >> 8) as u32).to_le_bytes());
        for (i, (a, b)) in chunks_meta.iter().enumerate() {
            out[0x18 + i * 8..0x18 + i * 8 + 4].copy_from_slice(&a.to_le_bytes());
            out[0x18 + i * 8 + 4..0x18 + i * 8 + 8].copy_from_slice(&b.to_le_bytes());
        }
        out.extend_from_slice(&payload);

        // Append ETPF section.
        out.extend_from_slice(b"ETPF");
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(textures.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&etpf_descs);
        out.extend_from_slice(&etpf_hashes);
        Ok(out)
    }
}
