//! Clean-room `.ztd` texture dictionary (type 5) reader and in-place / same-size replacer
//! strictly following verified `FORMAT.md` offsets.

use crate::texture::codec::{
    decode_blocks_to_rgba, detile_level, downsample_box2, dxgi_block_info, dxgi_format_name,
    encode_rgba_to_bc, generate_rgba_mip_chain, gfx10_mip_chain, parse_dds, retile_level,
};
use crate::{AssetError, AssetResult};
use serde::{Deserialize, Serialize};
use vicevi_rpf9::joaat;

const VIRT_BASE: u64 = 0x5000_0000;
const PHYS_BASE: u64 = 0x6000_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZtdTexture {
    pub index: usize,
    pub name: String,
    pub hash: u32,
    pub width: u16,
    pub height: u16,
    pub depth: u16,
    pub kind: u8,
    pub dxgi: u8,
    pub tile_mode: u8,
    pub levels: u8,
    pub elements: u32,
    pub elem_bytes: u16,
    pub phys_offset: usize,
    pub stored_bytes_len: usize,
}

#[derive(Debug, Clone)]
pub struct ZtdDictionary {
    pub virtual_size: usize,
    pub textures: Vec<ZtdTexture>,
}

pub enum ZtdTextureReplacement<'a> {
    Dds(&'a [u8]),
    Rgba {
        rgba: &'a [u8],
        w: u32,
        h: u32,
        target_dxgi: Option<u8>,
        generate_mips: bool,
    },
}

#[derive(Debug, Clone)]
pub struct ZtdRebuildResult {
    pub data: Vec<u8>,
    pub virtual_size: u32,
    pub used_in_place_fallback: bool,
    pub fallback_reason: Option<String>,
}

struct RebuildTexEntry {
    name: String,
    hash: u32,
    width: u16,
    height: u16,
    dxgi: u8,
    levels: u8,
    tiled_bytes: Vec<u8>,
    hdr_0e_18: [u8; 10],
    hdr_43_50: [u8; 13],
    hdr_60_68: [u8; 8],
}

fn rd16(b: &[u8], o: usize) -> AssetResult<u16> {
    Ok(u16::from_le_bytes(
        b.get(o..o + 2)
            .ok_or_else(|| AssetError::InvalidFormat("ztd truncated".into()))?
            .try_into()
            .unwrap(),
    ))
}

fn rd32(b: &[u8], o: usize) -> AssetResult<u32> {
    Ok(u32::from_le_bytes(
        b.get(o..o + 4)
            .ok_or_else(|| AssetError::InvalidFormat("ztd truncated".into()))?
            .try_into()
            .unwrap(),
    ))
}

fn rd64(b: &[u8], o: usize) -> AssetResult<u64> {
    Ok(u64::from_le_bytes(
        b.get(o..o + 8)
            .ok_or_else(|| AssetError::InvalidFormat("ztd truncated".into()))?
            .try_into()
            .unwrap(),
    ))
}

fn virt_off(ptr: u64, vsize: usize) -> AssetResult<usize> {
    let rel = ptr
        .checked_sub(VIRT_BASE)
        .ok_or_else(|| AssetError::InvalidFormat(format!("invalid virtual pointer 0x{ptr:X}")))?
        as usize;
    if rel >= vsize {
        return Err(AssetError::InvalidFormat(format!(
            "virtual pointer 0x{ptr:X} out of bounds"
        )));
    }
    Ok(rel)
}

fn phys_off(ptr: u64, psize: usize) -> AssetResult<usize> {
    let rel = ptr
        .checked_sub(PHYS_BASE)
        .ok_or_else(|| AssetError::InvalidFormat(format!("invalid physical pointer 0x{ptr:X}")))?
        as usize;
    if rel >= psize {
        return Err(AssetError::InvalidFormat(format!(
            "physical pointer 0x{ptr:X} out of bounds"
        )));
    }
    Ok(rel)
}

impl ZtdDictionary {
    /// Parse a decoded `.ztd` resource split into `(virtual_size, physical_size)` bytes.
    pub fn parse(data: &[u8], virtual_size: usize) -> AssetResult<Self> {
        if virtual_size < 0x40 || virtual_size > data.len() {
            return Err(AssetError::InvalidFormat(
                "ztd virtual block too small".into(),
            ));
        }
        Self::parse_at(&data[..virtual_size], &data[virtual_size..], 0)
    }

    /// Parse a `.ztd` dictionary rooted at `dict_off` within `virt`, referencing pixels in `phys`.
    pub fn parse_at(virt: &[u8], phys: &[u8], dict_off: usize) -> AssetResult<Self> {
        let virtual_size = virt.len();
        if dict_off.checked_add(0x40).is_none_or(|e| e > virtual_size) {
            return Err(AssetError::InvalidFormat(
                "ztd virtual block too small".into(),
            ));
        }
        let psize = phys.len();

        let hashes_ptr = rd64(virt, dict_off + 0x20)?;
        let hash_count = rd16(virt, dict_off + 0x28)? as usize;
        let tex_ptrs_ptr = rd64(virt, dict_off + 0x30)?;
        let tex_count = rd16(virt, dict_off + 0x38)? as usize;
        if hash_count != tex_count || tex_count > 4096 {
            return Err(AssetError::InvalidFormat(format!(
                "ztd hash_count ({hash_count}) != tex_count ({tex_count})"
            )));
        }
        let hashes_off = virt_off(hashes_ptr, virtual_size)?;
        let tex_ptrs_off = virt_off(tex_ptrs_ptr, virtual_size)?;

        let mut textures = Vec::with_capacity(tex_count);
        for i in 0..tex_count {
            let h = rd32(virt, hashes_off + i * 4)?;
            let t_ptr = rd64(virt, tex_ptrs_off + i * 8)?;
            let to = virt_off(t_ptr, virtual_size)?;
            if to + 0x43 > virtual_size {
                return Err(AssetError::InvalidFormat(
                    "ztd texture header truncated".into(),
                ));
            }
            let elements = rd32(virt, to + 0x08)?;
            let elem_bytes = rd16(virt, to + 0x0C)? & 0x0FFF;
            let px_ptr = rd64(virt, to + 0x18)?;
            let name_ptr = rd64(virt, to + 0x30)?;
            let width = rd16(virt, to + 0x38)?;
            let height = rd16(virt, to + 0x3A)?;
            let depth = rd16(virt, to + 0x3C)?;
            let kind = virt[to + 0x3E];
            let dxgi = virt[to + 0x3F];
            let tile_mode = virt[to + 0x40];
            let levels = virt[to + 0x42] & 0x1F;

            let name = if name_ptr != 0 {
                let no = virt_off(name_ptr, virtual_size)?;
                read_cstr(virt, no + 8).unwrap_or_else(|| format!("0x{h:08x}"))
            } else {
                format!("0x{h:08x}")
            };

            let p_off = phys_off(px_ptr, psize)?;
            let stored_len = (elements as usize)
                .checked_mul(elem_bytes as usize)
                .ok_or_else(|| AssetError::InvalidFormat("ztd pixel size overflow".into()))?;
            if p_off.checked_add(stored_len).is_none_or(|end| end > psize) {
                return Err(AssetError::InvalidFormat(
                    "ztd pixel range exceeds physical block".into(),
                ));
            }

            textures.push(ZtdTexture {
                index: i,
                name,
                hash: h,
                width,
                height,
                depth,
                kind,
                dxgi,
                tile_mode,
                levels: levels.max(1),
                elements,
                elem_bytes,
                phys_offset: p_off,
                stored_bytes_len: stored_len,
            });
        }

        Ok(Self {
            virtual_size,
            textures,
        })
    }

    /// Decode texture `idx` mip level 0 to linear blocks.
    pub fn decode_mip_linear(
        &self,
        data: &[u8],
        idx: usize,
        mip: usize,
    ) -> AssetResult<(Vec<u8>, u32, u32)> {
        let tex = self
            .textures
            .get(idx)
            .ok_or_else(|| AssetError::InvalidFormat("texture index out of range".into()))?;
        if tex.tile_mode != 5 {
            return Err(AssetError::Unverified(format!(
                "unsupported dictionary tile mode {} (expected 5)",
                tex.tile_mode
            )));
        }
        let (places, total) = gfx10_mip_chain(
            tex.dxgi as u32,
            tex.width as u32,
            tex.height as u32,
            tex.levels as u32,
            false,
            0,
        )?;
        if total as usize != tex.stored_bytes_len {
            return Err(AssetError::InvalidFormat(format!(
                "ztd mip layout ({total} B) does not match stored size ({} B)",
                tex.stored_bytes_len
            )));
        }
        let place = places
            .get(mip)
            .ok_or_else(|| AssetError::InvalidFormat("mip index out of range".into()))?;
        let phys = &data[self.virtual_size + tex.phys_offset
            ..self.virtual_size + tex.phys_offset + tex.stored_bytes_len];
        let tiled = &phys[place.off as usize..(place.off + place.len) as usize];
        let linear = detile_level(tiled, place, tex.dxgi as u32, false)?;
        Ok((linear, place.w, place.h))
    }

    /// Decode texture `idx` mip level `mip` directly from a physical block slice.
    pub fn decode_mip_linear_split(
        &self,
        phys_block: &[u8],
        idx: usize,
        mip: usize,
    ) -> AssetResult<(Vec<u8>, u32, u32)> {
        let tex = self
            .textures
            .get(idx)
            .ok_or_else(|| AssetError::InvalidFormat("texture index out of range".into()))?;
        if tex.tile_mode != 5 {
            return Err(AssetError::Unverified(format!(
                "unsupported dictionary tile mode {} (expected 5)",
                tex.tile_mode
            )));
        }
        let (places, total) = gfx10_mip_chain(
            tex.dxgi as u32,
            tex.width as u32,
            tex.height as u32,
            tex.levels as u32,
            false,
            0,
        )?;
        if total as usize != tex.stored_bytes_len {
            return Err(AssetError::InvalidFormat(format!(
                "ztd mip layout ({total} B) does not match stored size ({} B)",
                tex.stored_bytes_len
            )));
        }
        let place = places
            .get(mip)
            .ok_or_else(|| AssetError::InvalidFormat("mip index out of range".into()))?;
        let phys_end = tex
            .phys_offset
            .checked_add(tex.stored_bytes_len)
            .ok_or_else(|| AssetError::InvalidFormat("ztd phys offset overflow".into()))?;
        let phys = phys_block
            .get(tex.phys_offset..phys_end)
            .ok_or_else(|| AssetError::InvalidFormat("ztd physical slice truncated".into()))?;
        let tiled = phys
            .get(place.off as usize..(place.off + place.len) as usize)
            .ok_or_else(|| AssetError::InvalidFormat("ztd mip slice truncated".into()))?;
        let linear = detile_level(tiled, place, tex.dxgi as u32, false)?;
        Ok((linear, place.w, place.h))
    }

    pub fn decode_rgba(&self, data: &[u8], idx: usize) -> AssetResult<Vec<u8>> {
        let (rgba, _, _) = self.decode_rgba_mip(data, idx, 0)?;
        Ok(rgba)
    }

    /// Decode texture `idx` mip level `mip` to RGBA8 pixels plus `(mip_width, mip_height)`.
    pub fn decode_rgba_mip(
        &self,
        data: &[u8],
        idx: usize,
        mip: usize,
    ) -> AssetResult<(Vec<u8>, u32, u32)> {
        let tex = self
            .textures
            .get(idx)
            .ok_or_else(|| AssetError::InvalidFormat("texture index out of range".into()))?;
        let (linear, lw, lh) = self.decode_mip_linear(data, idx, mip)?;
        let rgba = decode_blocks_to_rgba(&linear, lw, lh, tex.dxgi as u32)?;
        Ok((rgba, lw, lh))
    }

    pub fn decode_rgba_split(&self, phys_block: &[u8], idx: usize) -> AssetResult<Vec<u8>> {
        let tex = self
            .textures
            .get(idx)
            .ok_or_else(|| AssetError::InvalidFormat("texture index out of range".into()))?;
        let (linear, lw, lh) = self.decode_mip_linear_split(phys_block, idx, 0)?;
        decode_blocks_to_rgba(&linear, lw, lh, tex.dxgi as u32)
    }

    /// Export texture `idx` with all its mip levels as a DX10 DDS container.
    pub fn export_dds(&self, data: &[u8], idx: usize) -> AssetResult<Vec<u8>> {
        let tex = self
            .textures
            .get(idx)
            .ok_or_else(|| AssetError::InvalidFormat("texture index out of range".into()))?;
        let mut levels = Vec::with_capacity(tex.levels as usize);
        for mip in 0..tex.levels as usize {
            let (linear, _, _) = self.decode_mip_linear(data, idx, mip)?;
            levels.push(linear);
        }
        crate::texture::codec::encode_dds_dx10(
            &levels,
            tex.width as u32,
            tex.height as u32,
            tex.dxgi as u32,
        )
    }

    /// Replace texture `idx` using a matching-dimension DX10 DDS file (lossless, keeps resource size exact).
    pub fn replace_from_dds(
        &self,
        data: &mut [u8],
        idx: usize,
        dds_bytes: &[u8],
    ) -> AssetResult<()> {
        let tex = self
            .textures
            .get(idx)
            .ok_or_else(|| AssetError::InvalidFormat("texture index out of range".into()))?;
        let dds = parse_dds(dds_bytes)?;
        if dds.width != tex.width as u32
            || dds.height != tex.height as u32
            || dds.dxgi != tex.dxgi as u32
        {
            return Err(AssetError::WriteRefused(format!(
                "DDS mismatch: expected {}x{} DXGI {}, got {}x{} DXGI {}",
                tex.width, tex.height, tex.dxgi, dds.width, dds.height, dds.dxgi
            )));
        }
        let (places, _) = gfx10_mip_chain(
            tex.dxgi as u32,
            tex.width as u32,
            tex.height as u32,
            tex.levels as u32,
            false,
            0,
        )?;
        let phys_start = self.virtual_size + tex.phys_offset;
        let phys = &mut data[phys_start..phys_start + tex.stored_bytes_len];
        for (mip_i, place) in places.iter().enumerate() {
            if let Some(level_bytes) = dds.levels.get(mip_i) {
                let dst = &mut phys[place.off as usize..(place.off + place.len) as usize];
                retile_level(level_bytes, dst, place, tex.dxgi as u32, false)?;
            }
        }
        Ok(())
    }

    /// Replace texture `idx` using raw RGBA8 pixels (box-filtered mips, size preserved).
    pub fn replace_from_rgba(
        &self,
        data: &mut [u8],
        idx: usize,
        rgba: &[u8],
        w: u32,
        h: u32,
    ) -> AssetResult<()> {
        let tex = self
            .textures
            .get(idx)
            .ok_or_else(|| AssetError::InvalidFormat("texture index out of range".into()))?;
        if w != tex.width as u32 || h != tex.height as u32 {
            return Err(AssetError::WriteRefused(format!(
                "image dimensions ({w}x{h}) must match texture ({}x{})",
                tex.width, tex.height
            )));
        }
        let (places, _) = gfx10_mip_chain(
            tex.dxgi as u32,
            tex.width as u32,
            tex.height as u32,
            tex.levels as u32,
            false,
            0,
        )?;
        let phys_start = self.virtual_size + tex.phys_offset;
        let phys = &mut data[phys_start..phys_start + tex.stored_bytes_len];

        let mut cur_w = w;
        let mut cur_h = h;
        let mut cur_rgba = rgba.to_vec();
        for (mip_i, place) in places.iter().enumerate() {
            if mip_i > 0 {
                let (nw, nh, next) = downsample_box2(&cur_rgba, cur_w, cur_h);
                cur_w = nw;
                cur_h = nh;
                cur_rgba = next;
            }
            let encoded = encode_rgba_to_bc(&cur_rgba, cur_w, cur_h, tex.dxgi as u32)?;
            let dst = &mut phys[place.off as usize..(place.off + place.len) as usize];
            retile_level(&encoded, dst, place, tex.dxgi as u32, false)?;
        }
        Ok(())
    }

    /// Build a minimal synthetic `.ztd` resource `(virtual_bytes, physical_bytes)`.
    /// Strictly follows verified `FORMAT.md` layout (root 0x40, header 0x70, 4 KiB-aligned pixels).
    pub fn build_synthetic(
        name: &str,
        w: u16,
        h: u16,
        dxgi: u8,
        rgba: &[u8],
    ) -> AssetResult<(Vec<u8>, Vec<u8>)> {
        Self::build_multi_synthetic(&[(name, w, h, dxgi, rgba)])
    }

    /// Build a synthetic multi-texture `.ztd` resource `(virtual_bytes, physical_bytes)`
    /// with 4 KiB-aligned physical pixel payloads per texture.
    pub fn build_multi_synthetic(
        entries: &[(&str, u16, u16, u8, &[u8])],
    ) -> AssetResult<(Vec<u8>, Vec<u8>)> {
        let count = entries.len();
        if count == 0 {
            return Err(AssetError::InvalidFormat(
                "ztd requires at least one texture".into(),
            ));
        }

        let mut phys = Vec::<u8>::new();
        let mut tex_meta = Vec::with_capacity(count);
        for &(name, w, h, dxgi, rgba) in entries {
            let (_, elem_bytes) = dxgi_block_info(dxgi as u32)
                .ok_or_else(|| AssetError::InvalidFormat("unsupported dxgi".into()))?;
            let linear = encode_rgba_to_bc(rgba, w as u32, h as u32, dxgi as u32)?;
            let (places, total) = gfx10_mip_chain(dxgi as u32, w as u32, h as u32, 1, false, 0)?;
            let align = phys.len().next_multiple_of(4096);
            phys.resize(align, 0);
            let p_off = phys.len();
            let mut tiled = vec![0u8; total as usize];
            retile_level(&linear, &mut tiled, &places[0], dxgi as u32, false)?;
            phys.extend_from_slice(&tiled);
            let elements = (total as usize / elem_bytes) as u32;
            let hash = joaat(name.to_ascii_lowercase().as_bytes());
            tex_meta.push((name, hash, w, h, dxgi, elem_bytes, elements, p_off));
        }

        let hashes_off = 0x60usize;
        let ptrs_off = (hashes_off + count * 4).next_multiple_of(16);
        let headers_off = (ptrs_off + count * 8).next_multiple_of(16);
        let names_off = (headers_off + count * 0x70).next_multiple_of(16);
        let mut name_offsets = Vec::with_capacity(count);
        let mut cursor = names_off;
        for &(name, ..) in entries {
            name_offsets.push(cursor);
            let rec_len = (8 + name.len().min(0xF0) + 1).next_multiple_of(16);
            cursor += rec_len;
        }
        let virt_size = cursor.next_multiple_of(16).max(0x200);
        let mut virt = vec![0u8; virt_size];

        // Page map at 0x40
        virt[0x08..0x10].copy_from_slice(&(VIRT_BASE + 0x40).to_le_bytes());
        virt[0x18..0x20].copy_from_slice(&1u64.to_le_bytes());
        virt[0x48] = 1; // 1 virtual block
        virt[0x49] = 1; // 1 physical block

        virt[0x20..0x28].copy_from_slice(&(VIRT_BASE + hashes_off as u64).to_le_bytes());
        virt[0x28..0x2A].copy_from_slice(&(count as u16).to_le_bytes());
        virt[0x2A..0x2C].copy_from_slice(&(count as u16).to_le_bytes());

        virt[0x30..0x38].copy_from_slice(&(VIRT_BASE + ptrs_off as u64).to_le_bytes());
        virt[0x38..0x3A].copy_from_slice(&(count as u16).to_le_bytes());
        virt[0x3A..0x3C].copy_from_slice(&(count as u16).to_le_bytes());

        let defaults_43 = [0u8, 0, 0, 1, 0, 0, 0, 0, 0, 2, 0, 0, 0];
        let defaults_60 = [0x41u8, 0x02, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];

        for (i, &(name, hash, w, h, dxgi, elem_bytes, elements, p_off)) in
            tex_meta.iter().enumerate()
        {
            virt[hashes_off + i * 4..hashes_off + i * 4 + 4].copy_from_slice(&hash.to_le_bytes());
            let t = headers_off + i * 0x70;
            virt[ptrs_off + i * 8..ptrs_off + i * 8 + 8]
                .copy_from_slice(&(VIRT_BASE + t as u64).to_le_bytes());
            let no = name_offsets[i];

            virt[t + 0x08..t + 0x0C].copy_from_slice(&elements.to_le_bytes());
            virt[t + 0x0C..t + 0x0E].copy_from_slice(&(elem_bytes as u16).to_le_bytes());
            virt[t + 0x0E..t + 0x10].copy_from_slice(&8u16.to_le_bytes());
            virt[t + 0x10..t + 0x18].copy_from_slice(&0x980u64.to_le_bytes());
            virt[t + 0x18..t + 0x20].copy_from_slice(&(PHYS_BASE + p_off as u64).to_le_bytes());
            virt[t + 0x28..t + 0x30]
                .copy_from_slice(&(VIRT_BASE + (t + 0x50) as u64).to_le_bytes());
            virt[t + 0x30..t + 0x38].copy_from_slice(&(VIRT_BASE + no as u64).to_le_bytes());
            virt[t + 0x38..t + 0x3A].copy_from_slice(&w.to_le_bytes());
            virt[t + 0x3A..t + 0x3C].copy_from_slice(&h.to_le_bytes());
            virt[t + 0x3C..t + 0x3E].copy_from_slice(&1u16.to_le_bytes());
            virt[t + 0x3E] = 1; // 2D texture
            virt[t + 0x3F] = dxgi;
            virt[t + 0x40] = 5; // Xbox Gfx10 4 KiB
            virt[t + 0x42] = 1; // 1 mip level
            virt[t + 0x43..t + 0x50].copy_from_slice(&defaults_43);
            virt[t + 0x60..t + 0x68].copy_from_slice(&defaults_60);

            let nb = name.as_bytes();
            let copy_len = nb.len().min(0xF0);
            virt[no + 8..no + 8 + copy_len].copy_from_slice(&nb[..copy_len]);
        }

        Ok((virt, phys))
    }

    /// Check whether a `.ztd` dictionary consists solely of verified fields so full
    /// virtual + physical rebuilding (resolution change, add, remove) is provably safe.
    pub fn can_full_rebuild(&self, data: &[u8]) -> Result<(), String> {
        if self.virtual_size < 0x40 || self.virtual_size > data.len() {
            return Err("virtual block size out of bounds".into());
        }
        let virt = &data[..self.virtual_size];
        let phys = &data[self.virtual_size..];
        let count = self.textures.len();
        if count == 0 {
            return Err("empty texture dictionary".into());
        }
        let mut virt_covered = vec![false; self.virtual_size];
        let mark = |cov: &mut [bool], start: usize, end: usize| {
            for b in cov.iter_mut().take(end).skip(start) {
                *b = true;
            }
        };

        // Verify root header reserved fields.
        if !all_zero(&virt[0x00..0x08])
            || !all_zero(&virt[0x10..0x18])
            || !all_zero(&virt[0x2C..0x30])
            || !all_zero(&virt[0x3C..0x40])
        {
            return Err("unknown non-zero field in .ztd root header".into());
        }
        let hash_count = rd16(virt, 0x28).map_err(|e| e.to_string())? as usize;
        let tex_count = rd16(virt, 0x38).map_err(|e| e.to_string())? as usize;
        if hash_count != count || tex_count != count {
            return Err("root hash/texture counts mismatch parsed entries".into());
        }
        mark(&mut virt_covered, 0x00, 0x40);

        let pg_ptr = rd64(virt, 0x08).map_err(|e| e.to_string())?;
        if pg_ptr != 0 {
            let pg_off = virt_off(pg_ptr, virt.len()).map_err(|e| e.to_string())?;
            if pg_off.checked_add(0x20).is_none_or(|e| e > virt.len()) {
                return Err("page map truncated".into());
            }
            if virt[pg_off + 0x08] > 1 || virt[pg_off + 0x09] > 1 {
                return Err("multi-page .ztd resource is not supported for full rebuild".into());
            }
            for (rel, &byte) in virt[pg_off..pg_off + 0x20].iter().enumerate() {
                if rel != 0x08 && rel != 0x09 && byte != 0 {
                    return Err("unknown non-zero byte in .ztd page map".into());
                }
            }
            mark(&mut virt_covered, pg_off, pg_off + 0x20);
        }

        let hashes_ptr = rd64(virt, 0x20).map_err(|e| e.to_string())?;
        let tex_ptrs_ptr = rd64(virt, 0x30).map_err(|e| e.to_string())?;
        let hashes_off = virt_off(hashes_ptr, virt.len()).map_err(|e| e.to_string())?;
        let tex_ptrs_off = virt_off(tex_ptrs_ptr, virt.len()).map_err(|e| e.to_string())?;
        let hashes_end = hashes_off
            .checked_add(count * 4)
            .filter(|&e| e <= virt.len())
            .ok_or_else(|| "hash table exceeds virtual block".to_string())?;
        let ptrs_end = tex_ptrs_off
            .checked_add(count * 8)
            .filter(|&e| e <= virt.len())
            .ok_or_else(|| "pointer table exceeds virtual block".to_string())?;
        mark(&mut virt_covered, hashes_off, hashes_end);
        mark(&mut virt_covered, tex_ptrs_off, ptrs_end);

        let mut phys_ranges: Vec<(usize, usize)> = Vec::with_capacity(count);
        for (i, tex) in self.textures.iter().enumerate() {
            if tex.tile_mode != 5 {
                return Err(format!(
                    "texture '{}' has tile_mode {} (expected 5)",
                    tex.name, tex.tile_mode
                ));
            }
            if tex.kind != 1 || tex.depth != 1 {
                return Err(format!(
                    "texture '{}' is non-2D or volumetric (kind={}, depth={})",
                    tex.name, tex.kind, tex.depth
                ));
            }
            if dxgi_block_info(tex.dxgi as u32).is_none() {
                return Err(format!(
                    "texture '{}' uses unverified DXGI {}",
                    tex.name, tex.dxgi
                ));
            }
            let (_, expected_total) = gfx10_mip_chain(
                tex.dxgi as u32,
                tex.width as u32,
                tex.height as u32,
                tex.levels as u32,
                false,
                0,
            )
            .map_err(|e| e.to_string())?;
            if expected_total as usize != tex.stored_bytes_len {
                return Err(format!(
                    "texture '{}' mip layout ({expected_total} B) != stored size ({} B)",
                    tex.name, tex.stored_bytes_len
                ));
            }

            let t_ptr = rd64(virt, tex_ptrs_off + i * 8).map_err(|e| e.to_string())?;
            let to = virt_off(t_ptr, virt.len()).map_err(|e| e.to_string())?;
            if to.checked_add(0x70).is_none_or(|e| e > virt.len()) {
                return Err(format!(
                    "texture '{}' header truncated (< 0x70 B)",
                    tex.name
                ));
            }
            let raw_elem_bytes = rd16(virt, to + 0x0C).map_err(|e| e.to_string())?;
            let self_ptr = rd64(virt, to + 0x28).map_err(|e| e.to_string())?;
            let expected_self = VIRT_BASE + (to + 0x50) as u64;
            if !all_zero(&virt[to..to + 0x08])
                || (raw_elem_bytes & 0xF000) != 0
                || !all_zero(&virt[to + 0x20..to + 0x28])
                || (self_ptr != 0 && self_ptr != expected_self)
                || virt[to + 0x41] != 0
                || (virt[to + 0x42] & 0xE0) != 0
                || !all_zero(&virt[to + 0x50..to + 0x60])
                || !all_zero(&virt[to + 0x68..to + 0x70])
            {
                return Err(format!(
                    "texture '{}' header contains unknown non-zero field(s)",
                    tex.name
                ));
            }
            mark(&mut virt_covered, to, to + 0x70);

            let name_ptr = rd64(virt, to + 0x30).map_err(|e| e.to_string())?;
            if name_ptr != 0 {
                let no = virt_off(name_ptr, virt.len()).map_err(|e| e.to_string())?;
                if no.checked_add(9).is_none_or(|e| e > virt.len()) {
                    return Err(format!("texture '{}' name record truncated", tex.name));
                }
                if !all_zero(&virt[no..no + 8]) {
                    return Err(format!(
                        "texture '{}' name record has unknown prefix bytes",
                        tex.name
                    ));
                }
                let nul_rel = virt[no + 8..]
                    .iter()
                    .position(|&b| b == 0)
                    .ok_or_else(|| format!("texture '{}' name missing NUL terminator", tex.name))?;
                mark(&mut virt_covered, no, no + 8 + nul_rel + 1);
            }

            let p_end = tex
                .phys_offset
                .checked_add(tex.stored_bytes_len)
                .filter(|&e| e <= phys.len())
                .ok_or_else(|| format!("texture '{}' physical slice out of bounds", tex.name))?;
            phys_ranges.push((tex.phys_offset, p_end));
        }

        if let Some(pos) = virt
            .iter()
            .enumerate()
            .find_map(|(i, &b)| (!virt_covered[i] && b != 0).then_some(i))
        {
            return Err(format!(
                "unknown non-zero byte in .ztd virtual block at 0x{pos:X}"
            ));
        }

        phys_ranges.sort_by_key(|&(s, _)| s);
        let mut cursor = 0usize;
        for (start, end) in phys_ranges {
            if start < cursor {
                return Err("overlapping physical texture slices in .ztd".into());
            }
            if !all_zero(&phys[cursor..start]) {
                return Err(format!(
                    "unknown non-zero byte in .ztd physical gap before 0x{start:X}"
                ));
            }
            cursor = end;
        }
        if !all_zero(&phys[cursor..]) {
            return Err("unknown non-zero trailing byte(s) in .ztd physical block".into());
        }

        Ok(())
    }

    /// Replace texture `idx` with support for resolution/DXGI/mip changes via full
    /// virtual + physical rebuild, automatically falling back to same-size in-place mode
    /// whenever a retail `.ztd` contains unknown fields or `tile_mode != 5`.
    pub fn rebuild_replace_texture(
        &self,
        data: &[u8],
        idx: usize,
        replacement: ZtdTextureReplacement<'_>,
    ) -> AssetResult<ZtdRebuildResult> {
        let tex = self
            .textures
            .get(idx)
            .ok_or_else(|| AssetError::InvalidFormat("texture index out of range".into()))?;

        let (exact_same_layout, same_dims_dxgi_in_place_ok) = match replacement {
            ZtdTextureReplacement::Dds(dds_bytes) => {
                let dds = parse_dds(dds_bytes)?;
                let same_dims_dxgi = dds.width == tex.width as u32
                    && dds.height == tex.height as u32
                    && dds.dxgi == tex.dxgi as u32;
                (
                    same_dims_dxgi && dds.mips == tex.levels as u32,
                    same_dims_dxgi && dds.mips <= tex.levels as u32,
                )
            }
            ZtdTextureReplacement::Rgba {
                w,
                h,
                target_dxgi,
                generate_mips,
                ..
            } => {
                let dxgi = target_dxgi.unwrap_or(tex.dxgi);
                let same_dims_dxgi =
                    w == tex.width as u32 && h == tex.height as u32 && dxgi == tex.dxgi;
                let max_mips = (w.max(h).ilog2() + 1).min(16);
                let target_mips = if generate_mips {
                    max_mips
                } else {
                    (tex.levels as u32).max(1).min(max_mips)
                };
                (
                    same_dims_dxgi && target_mips == tex.levels as u32,
                    same_dims_dxgi,
                )
            }
        };

        let rebuild_check = self.can_full_rebuild(data);
        if let Err(reason) = rebuild_check {
            if same_dims_dxgi_in_place_ok && tex.tile_mode == 5 {
                let mut copy = data.to_vec();
                match replacement {
                    ZtdTextureReplacement::Dds(dds_bytes) => {
                        self.replace_from_dds(&mut copy, idx, dds_bytes)?;
                    }
                    ZtdTextureReplacement::Rgba { rgba, w, h, .. } => {
                        self.replace_from_rgba(&mut copy, idx, rgba, w, h)?;
                    }
                }
                return Ok(ZtdRebuildResult {
                    data: copy,
                    virtual_size: self.virtual_size as u32,
                    used_in_place_fallback: true,
                    fallback_reason: Some(reason),
                });
            }
            return Err(AssetError::WriteRefused(format!(
                "Cannot full-rebuild this retail .ztd ({reason}). Supply a matching {}x{} {} texture (or enable Auto-resize) for safe in-place replacement.",
                tex.width,
                tex.height,
                dxgi_format_name(tex.dxgi as u32)
            )));
        }

        // Preserve exact size and signed in-place eligibility when layout is unchanged.
        if exact_same_layout {
            let mut copy = data.to_vec();
            match replacement {
                ZtdTextureReplacement::Dds(dds_bytes) => {
                    self.replace_from_dds(&mut copy, idx, dds_bytes)?;
                }
                ZtdTextureReplacement::Rgba { rgba, w, h, .. } => {
                    self.replace_from_rgba(&mut copy, idx, rgba, w, h)?;
                }
            }
            return Ok(ZtdRebuildResult {
                data: copy,
                virtual_size: self.virtual_size as u32,
                used_in_place_fallback: false,
                fallback_reason: None,
            });
        }

        let mut entries = self.extract_rebuild_entries(data)?;
        let (nw, nh, ndxgi, nlevels, tiled_bytes) =
            encode_replacement_tiled(replacement, tex.dxgi, tex.levels)?;
        entries[idx].width = nw;
        entries[idx].height = nh;
        entries[idx].dxgi = ndxgi;
        entries[idx].levels = nlevels;
        entries[idx].tiled_bytes = tiled_bytes;

        let (rebuilt, vsize) = assemble_ztd_from_entries(&entries)?;
        Ok(ZtdRebuildResult {
            data: rebuilt,
            virtual_size: vsize,
            used_in_place_fallback: false,
            fallback_reason: None,
        })
    }

    /// Add a new texture to a verified `.ztd` dictionary via full virtual + physical rebuild.
    pub fn rebuild_add_texture(
        &self,
        data: &[u8],
        name: &str,
        replacement: ZtdTextureReplacement<'_>,
    ) -> AssetResult<ZtdRebuildResult> {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.len() > 0xF0 || trimmed.bytes().any(|b| b == 0) {
            return Err(AssetError::WriteRefused(
                "Texture name must be 1..=240 bytes with no NUL characters.".into(),
            ));
        }
        if self.textures.len() >= 4096 {
            return Err(AssetError::WriteRefused(
                "Texture dictionary already reached the 4096-entry limit.".into(),
            ));
        }
        let lower = trimmed.to_ascii_lowercase();
        let hash = joaat(lower.as_bytes());
        if self
            .textures
            .iter()
            .any(|t| t.name.eq_ignore_ascii_case(trimmed) || t.hash == hash)
        {
            return Err(AssetError::WriteRefused(format!(
                "A texture named '{trimmed}' (or hash 0x{hash:08x}) already exists in this .ztd."
            )));
        }
        if let Err(reason) = self.can_full_rebuild(data) {
            return Err(AssetError::WriteRefused(format!(
                "Cannot add textures to this retail .ztd ({reason})."
            )));
        }

        let mut entries = self.extract_rebuild_entries(data)?;
        let (w, h, dxgi, levels, tiled_bytes) = encode_replacement_tiled(replacement, 98, 1)?;
        entries.push(RebuildTexEntry {
            name: trimmed.to_string(),
            hash,
            width: w,
            height: h,
            dxgi,
            levels,
            tiled_bytes,
            hdr_0e_18: default_hdr_0e_18(),
            hdr_43_50: DEFAULT_HDR_43_50,
            hdr_60_68: DEFAULT_HDR_60_68,
        });
        let (rebuilt, vsize) = assemble_ztd_from_entries(&entries)?;
        Ok(ZtdRebuildResult {
            data: rebuilt,
            virtual_size: vsize,
            used_in_place_fallback: false,
            fallback_reason: None,
        })
    }

    /// Remove texture `idx` from a verified `.ztd` dictionary (refuses removing the last entry).
    pub fn rebuild_remove_texture(&self, data: &[u8], idx: usize) -> AssetResult<ZtdRebuildResult> {
        if idx >= self.textures.len() {
            return Err(AssetError::InvalidFormat(
                "texture index out of range".into(),
            ));
        }
        if self.textures.len() <= 1 {
            return Err(AssetError::WriteRefused(
                "Cannot remove the last remaining texture from a .ztd dictionary.".into(),
            ));
        }
        if let Err(reason) = self.can_full_rebuild(data) {
            return Err(AssetError::WriteRefused(format!(
                "Cannot remove textures from this retail .ztd ({reason})."
            )));
        }

        let mut entries = self.extract_rebuild_entries(data)?;
        entries.remove(idx);
        let (rebuilt, vsize) = assemble_ztd_from_entries(&entries)?;
        Ok(ZtdRebuildResult {
            data: rebuilt,
            virtual_size: vsize,
            used_in_place_fallback: false,
            fallback_reason: None,
        })
    }

    fn extract_rebuild_entries(&self, data: &[u8]) -> AssetResult<Vec<RebuildTexEntry>> {
        let virt = &data[..self.virtual_size];
        let phys = &data[self.virtual_size..];
        let tex_ptrs_ptr = rd64(virt, 0x30)?;
        let tex_ptrs_off = virt_off(tex_ptrs_ptr, virt.len())?;

        let mut out = Vec::with_capacity(self.textures.len());
        for (i, tex) in self.textures.iter().enumerate() {
            let t_ptr = rd64(virt, tex_ptrs_off + i * 8)?;
            let to = virt_off(t_ptr, virt.len())?;
            let hdr_0e_18: [u8; 10] = virt[to + 0x0E..to + 0x18].try_into().unwrap();
            let hdr_43_50: [u8; 13] = virt[to + 0x43..to + 0x50].try_into().unwrap();
            let hdr_60_68: [u8; 8] = virt[to + 0x60..to + 0x68].try_into().unwrap();
            let tiled_bytes =
                phys[tex.phys_offset..tex.phys_offset + tex.stored_bytes_len].to_vec();
            out.push(RebuildTexEntry {
                name: tex.name.clone(),
                hash: tex.hash,
                width: tex.width,
                height: tex.height,
                dxgi: tex.dxgi,
                levels: tex.levels,
                tiled_bytes,
                hdr_0e_18,
                hdr_43_50,
                hdr_60_68,
            });
        }
        Ok(out)
    }
}

const DEFAULT_HDR_43_50: [u8; 13] = [0u8, 0, 0, 1, 0, 0, 0, 0, 0, 2, 0, 0, 0];
const DEFAULT_HDR_60_68: [u8; 8] = [0x41u8, 0x02, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];

fn default_hdr_0e_18() -> [u8; 10] {
    let mut b = [0u8; 10];
    b[0..2].copy_from_slice(&8u16.to_le_bytes());
    b[2..10].copy_from_slice(&0x980u64.to_le_bytes());
    b
}

fn all_zero(slice: &[u8]) -> bool {
    slice.iter().all(|&b| b == 0)
}

fn encode_replacement_tiled(
    replacement: ZtdTextureReplacement<'_>,
    default_dxgi: u8,
    default_mips: u8,
) -> AssetResult<(u16, u16, u8, u8, Vec<u8>)> {
    match replacement {
        ZtdTextureReplacement::Dds(dds_bytes) => {
            let dds = parse_dds(dds_bytes)?;
            if dds.width > u16::MAX as u32 || dds.height > u16::MAX as u32 {
                return Err(AssetError::WriteRefused(
                    "DDS dimensions exceed .ztd u16 limit".into(),
                ));
            }
            if dds.dxgi > u8::MAX as u32 {
                return Err(AssetError::WriteRefused(format!(
                    "DDS DXGI {} exceeds .ztd u8 field",
                    dds.dxgi
                )));
            }
            if dds.mips > 16 {
                return Err(AssetError::WriteRefused(
                    "DDS mip count exceeds maximum (16)".into(),
                ));
            }
            let (places, total) =
                gfx10_mip_chain(dds.dxgi, dds.width, dds.height, dds.mips, false, 0)?;
            let mut tiled = vec![0u8; total as usize];
            for (mip_i, place) in places.iter().enumerate() {
                if let Some(level) = dds.levels.get(mip_i) {
                    let dst = &mut tiled[place.off as usize..(place.off + place.len) as usize];
                    retile_level(level, dst, place, dds.dxgi, false)?;
                }
            }
            Ok((
                dds.width as u16,
                dds.height as u16,
                dds.dxgi as u8,
                dds.mips as u8,
                tiled,
            ))
        }
        ZtdTextureReplacement::Rgba {
            rgba,
            w,
            h,
            target_dxgi,
            generate_mips,
        } => {
            if w == 0 || h == 0 || w > u16::MAX as u32 || h > u16::MAX as u32 {
                return Err(AssetError::WriteRefused(
                    "Image dimensions outside .ztd range (1..=65535)".into(),
                ));
            }
            let dxgi = target_dxgi.unwrap_or(default_dxgi);
            let max_mips = (w.max(h).ilog2() + 1).min(16);
            let mips = if generate_mips {
                max_mips
            } else {
                (default_mips as u32).max(1).min(max_mips)
            };
            let (places, total) = gfx10_mip_chain(dxgi as u32, w, h, mips, false, 0)?;
            let mut tiled = vec![0u8; total as usize];
            let chain = generate_rgba_mip_chain(rgba, w, h, mips);
            for (mip_i, place) in places.iter().enumerate() {
                let (lw, lh, ref level_rgba) = chain[mip_i];
                let encoded = encode_rgba_to_bc(level_rgba, lw, lh, dxgi as u32)?;
                let dst = &mut tiled[place.off as usize..(place.off + place.len) as usize];
                retile_level(&encoded, dst, place, dxgi as u32, false)?;
            }
            Ok((w as u16, h as u16, dxgi, mips as u8, tiled))
        }
    }
}

fn assemble_ztd_from_entries(entries: &[RebuildTexEntry]) -> AssetResult<(Vec<u8>, u32)> {
    let count = entries.len();
    if count == 0 {
        return Err(AssetError::InvalidFormat(
            "ztd requires at least one texture".into(),
        ));
    }

    let mut phys = Vec::<u8>::new();
    let mut meta = Vec::with_capacity(count);
    for entry in entries {
        let (_, elem_bytes) = dxgi_block_info(entry.dxgi as u32)
            .ok_or_else(|| AssetError::InvalidFormat("unsupported dxgi".into()))?;
        let align = phys.len().next_multiple_of(4096);
        phys.resize(align, 0);
        let p_off = phys.len();
        phys.extend_from_slice(&entry.tiled_bytes);
        let elements = (entry.tiled_bytes.len() / elem_bytes) as u32;
        meta.push((p_off, elem_bytes, elements));
    }

    let hashes_off = 0x60usize;
    let ptrs_off = (hashes_off + count * 4).next_multiple_of(16);
    let headers_off = (ptrs_off + count * 8).next_multiple_of(16);
    let names_off = (headers_off + count * 0x70).next_multiple_of(16);
    let mut name_offsets = Vec::with_capacity(count);
    let mut cursor = names_off;
    for entry in entries {
        name_offsets.push(cursor);
        let rec_len = (8 + entry.name.len().min(0xF0) + 1).next_multiple_of(16);
        cursor += rec_len;
    }
    let virt_size = cursor.next_multiple_of(16).max(0x200);
    let mut virt = vec![0u8; virt_size];

    // Page map at 0x40
    virt[0x08..0x10].copy_from_slice(&(VIRT_BASE + 0x40).to_le_bytes());
    virt[0x18..0x20].copy_from_slice(&1u64.to_le_bytes());
    virt[0x48] = 1; // 1 virtual block
    virt[0x49] = 1; // 1 physical block

    virt[0x20..0x28].copy_from_slice(&(VIRT_BASE + hashes_off as u64).to_le_bytes());
    virt[0x28..0x2A].copy_from_slice(&(count as u16).to_le_bytes());
    virt[0x2A..0x2C].copy_from_slice(&(count as u16).to_le_bytes());

    virt[0x30..0x38].copy_from_slice(&(VIRT_BASE + ptrs_off as u64).to_le_bytes());
    virt[0x38..0x3A].copy_from_slice(&(count as u16).to_le_bytes());
    virt[0x3A..0x3C].copy_from_slice(&(count as u16).to_le_bytes());

    for (i, (entry, &(p_off, elem_bytes, elements))) in entries.iter().zip(meta.iter()).enumerate()
    {
        virt[hashes_off + i * 4..hashes_off + i * 4 + 4].copy_from_slice(&entry.hash.to_le_bytes());
        let t = headers_off + i * 0x70;
        virt[ptrs_off + i * 8..ptrs_off + i * 8 + 8]
            .copy_from_slice(&(VIRT_BASE + t as u64).to_le_bytes());
        let no = name_offsets[i];

        virt[t + 0x08..t + 0x0C].copy_from_slice(&elements.to_le_bytes());
        virt[t + 0x0C..t + 0x0E].copy_from_slice(&(elem_bytes as u16).to_le_bytes());
        virt[t + 0x0E..t + 0x18].copy_from_slice(&entry.hdr_0e_18);
        virt[t + 0x18..t + 0x20].copy_from_slice(&(PHYS_BASE + p_off as u64).to_le_bytes());
        virt[t + 0x28..t + 0x30].copy_from_slice(&(VIRT_BASE + (t + 0x50) as u64).to_le_bytes());
        virt[t + 0x30..t + 0x38].copy_from_slice(&(VIRT_BASE + no as u64).to_le_bytes());
        virt[t + 0x38..t + 0x3A].copy_from_slice(&entry.width.to_le_bytes());
        virt[t + 0x3A..t + 0x3C].copy_from_slice(&entry.height.to_le_bytes());
        virt[t + 0x3C..t + 0x3E].copy_from_slice(&1u16.to_le_bytes());
        virt[t + 0x3E] = 1; // 2D texture
        virt[t + 0x3F] = entry.dxgi;
        virt[t + 0x40] = 5; // Xbox Gfx10 4 KiB
        virt[t + 0x42] = entry.levels.max(1);
        virt[t + 0x43..t + 0x50].copy_from_slice(&entry.hdr_43_50);
        virt[t + 0x60..t + 0x68].copy_from_slice(&entry.hdr_60_68);

        let nb = entry.name.as_bytes();
        let copy_len = nb.len().min(0xF0);
        virt[no + 8..no + 8 + copy_len].copy_from_slice(&nb[..copy_len]);
    }

    let mut data = Vec::with_capacity(virt.len() + phys.len());
    data.extend_from_slice(&virt);
    data.extend_from_slice(&phys);
    // Validate round-trip before returning.
    ZtdDictionary::parse(&data, virt_size)?;
    Ok((data, virt_size as u32))
}

fn read_cstr(buf: &[u8], off: usize) -> Option<String> {
    let slice = buf.get(off..)?;
    let end = slice
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(slice.len().min(128));
    std::str::from_utf8(&slice[..end])
        .ok()
        .map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combine(virt: &[u8], phys: &[u8]) -> Vec<u8> {
        let mut data = Vec::with_capacity(virt.len() + phys.len());
        data.extend_from_slice(virt);
        data.extend_from_slice(phys);
        data
    }

    #[test]
    fn decode_rgba_out_of_bounds_returns_err() {
        let rgba = vec![255u8; 4 * 4 * 4];
        let (virt, phys) = ZtdDictionary::build_synthetic("bounds_tex", 4, 4, 71, &rgba).unwrap();
        let data = combine(&virt, &phys);
        let dict = ZtdDictionary::parse(&data, virt.len()).unwrap();
        assert!(dict.decode_rgba(&data, 999).is_err());
    }

    #[test]
    fn multi_synthetic_bc7_bc5_bc4_round_trip() {
        let rgba_a = vec![180u8; 8 * 8 * 4];
        let rgba_n = vec![128u8; 8 * 8 * 4];
        let rgba_r = vec![96u8; 8 * 8 * 4];
        let (virt, phys) = ZtdDictionary::build_multi_synthetic(&[
            ("car_body", 8, 8, 98, &rgba_a),   // BC7
            ("car_normal", 8, 8, 83, &rgba_n), // BC5
            ("car_rough", 8, 8, 80, &rgba_r),  // BC4
        ])
        .unwrap();
        let dict = ZtdDictionary::parse_at(&virt, &phys, 0).unwrap();
        assert_eq!(dict.textures.len(), 3);
        assert_eq!(dict.textures[0].name, "car_body");
        assert_eq!(dict.textures[0].dxgi, 98);
        assert_eq!(dict.textures[1].dxgi, 83);
        assert_eq!(dict.textures[2].dxgi, 80);
        for i in 0..3 {
            let dec = dict.decode_rgba_split(&phys, i).unwrap();
            assert_eq!(dec.len(), 8 * 8 * 4);
        }
    }

    #[test]
    fn ztd_resize_with_mips_preserves_sibling_and_decodes_mips() {
        let red: Vec<u8> = (0..(8 * 8)).flat_map(|_| [220u8, 20, 20, 255]).collect();
        let blue: Vec<u8> = (0..(8 * 8)).flat_map(|_| [20u8, 40, 230, 255]).collect();
        let (virt, phys) = ZtdDictionary::build_multi_synthetic(&[
            ("tex_a", 8, 8, 28, &red),
            ("tex_b", 8, 8, 28, &blue),
        ])
        .unwrap();
        let data = combine(&virt, &phys);
        let dict = ZtdDictionary::parse(&data, virt.len()).unwrap();
        assert!(dict.can_full_rebuild(&data).is_ok());

        let sibling_orig = dict.decode_rgba(&data, 1).unwrap();
        let green32: Vec<u8> = (0..(32 * 32)).flat_map(|_| [10u8, 200, 30, 255]).collect();
        let res = dict
            .rebuild_replace_texture(
                &data,
                0,
                ZtdTextureReplacement::Rgba {
                    rgba: &green32,
                    w: 32,
                    h: 32,
                    target_dxgi: None,
                    generate_mips: true,
                },
            )
            .unwrap();
        assert!(!res.used_in_place_fallback);
        let dict2 = ZtdDictionary::parse(&res.data, res.virtual_size as usize).unwrap();
        assert_eq!(dict2.textures[0].width, 32);
        assert_eq!(dict2.textures[0].height, 32);
        assert_eq!(dict2.textures[0].levels, 6);
        let (m0, w0, h0) = dict2.decode_rgba_mip(&res.data, 0, 0).unwrap();
        assert_eq!((w0, h0), (32, 32));
        assert_eq!(&m0[0..4], &[10, 200, 30, 255]);
        let (_, w1, h1) = dict2.decode_rgba_mip(&res.data, 0, 1).unwrap();
        assert_eq!((w1, h1), (16, 16));
        let (_, w2, h2) = dict2.decode_rgba_mip(&res.data, 0, 2).unwrap();
        assert_eq!((w2, h2), (8, 8));
        // Untouched sibling texture preserved verbatim.
        assert_eq!(dict2.decode_rgba(&res.data, 1).unwrap(), sibling_orig);
        let orig_phys = &data[virt.len() + dict.textures[1].phys_offset
            ..virt.len() + dict.textures[1].phys_offset + dict.textures[1].stored_bytes_len];
        let new_phys = &res.data[res.virtual_size as usize + dict2.textures[1].phys_offset
            ..res.virtual_size as usize
                + dict2.textures[1].phys_offset
                + dict2.textures[1].stored_bytes_len];
        assert_eq!(orig_phys, new_phys);
    }

    #[test]
    fn ztd_add_and_remove_texture_roundtrip_and_guards() {
        let white = vec![255u8; 4 * 4 * 4];
        let (virt, phys) = ZtdDictionary::build_synthetic("base_tex", 4, 4, 28, &white).unwrap();
        let data = combine(&virt, &phys);
        let dict = ZtdDictionary::parse(&data, virt.len()).unwrap();

        // Refuse removing the last remaining texture.
        assert!(matches!(
            dict.rebuild_remove_texture(&data, 0).unwrap_err(),
            AssetError::WriteRefused(_)
        ));

        let orange: Vec<u8> = (0..(8 * 8)).flat_map(|_| [255u8, 128, 0, 255]).collect();
        let added = dict
            .rebuild_add_texture(
                &data,
                "extra_tex",
                ZtdTextureReplacement::Rgba {
                    rgba: &orange,
                    w: 8,
                    h: 8,
                    target_dxgi: Some(28),
                    generate_mips: false,
                },
            )
            .unwrap();
        let dict2 = ZtdDictionary::parse(&added.data, added.virtual_size as usize).unwrap();
        assert_eq!(dict2.textures.len(), 2);
        assert_eq!(dict2.textures[1].name, "extra_tex");
        assert_eq!(
            &dict2.decode_rgba(&added.data, 1).unwrap()[0..4],
            &[255, 128, 0, 255]
        );

        // Duplicate name rejected.
        assert!(matches!(
            dict2
                .rebuild_add_texture(
                    &added.data,
                    "EXTRA_TEX",
                    ZtdTextureReplacement::Rgba {
                        rgba: &orange,
                        w: 8,
                        h: 8,
                        target_dxgi: Some(28),
                        generate_mips: false,
                    }
                )
                .unwrap_err(),
            AssetError::WriteRefused(_)
        ));

        let removed = dict2.rebuild_remove_texture(&added.data, 0).unwrap();
        let dict3 = ZtdDictionary::parse(&removed.data, removed.virtual_size as usize).unwrap();
        assert_eq!(dict3.textures.len(), 1);
        assert_eq!(dict3.textures[0].name, "extra_tex");
    }

    #[test]
    fn ztd_unknown_fields_and_non_5_tile_mode_fall_back_safely() {
        let base = vec![100u8; 4 * 4 * 4];
        let next = vec![200u8; 4 * 4 * 4];
        let big = vec![50u8; 8 * 8 * 4];
        let (virt, phys) = ZtdDictionary::build_synthetic("retail_like", 4, 4, 28, &base).unwrap();
        let mut data = combine(&virt, &phys);
        let dict = ZtdDictionary::parse(&data, virt.len()).unwrap();
        let tex_ptrs_off = virt_off(rd64(&data, 0x30).unwrap(), virt.len()).unwrap();
        let to = virt_off(rd64(&data, tex_ptrs_off).unwrap(), virt.len()).unwrap();
        // Inject unknown non-zero flag byte at +0x41.
        data[to + 0x41] = 1;
        assert!(dict.can_full_rebuild(&data).is_err());

        // Same-size replacement falls back safely to in-place mode.
        let fb = dict
            .rebuild_replace_texture(
                &data,
                0,
                ZtdTextureReplacement::Rgba {
                    rgba: &next,
                    w: 4,
                    h: 4,
                    target_dxgi: None,
                    generate_mips: false,
                },
            )
            .unwrap();
        assert!(fb.used_in_place_fallback);
        assert!(fb.fallback_reason.is_some());
        assert_eq!(dict.decode_rgba(&fb.data, 0).unwrap()[0], 200);

        // Resize, add, and remove are refused cleanly.
        assert!(matches!(
            dict.rebuild_replace_texture(
                &data,
                0,
                ZtdTextureReplacement::Rgba {
                    rgba: &big,
                    w: 8,
                    h: 8,
                    target_dxgi: None,
                    generate_mips: false,
                },
            )
            .unwrap_err(),
            AssetError::WriteRefused(_)
        ));
        assert!(matches!(
            dict.rebuild_add_texture(
                &data,
                "new_tex",
                ZtdTextureReplacement::Rgba {
                    rgba: &base,
                    w: 4,
                    h: 4,
                    target_dxgi: Some(28),
                    generate_mips: false,
                },
            )
            .unwrap_err(),
            AssetError::WriteRefused(_)
        ));

        // tile_mode != 5 refuses full rebuild and resize.
        let mut bad_tile = combine(&virt, &phys);
        bad_tile[to + 0x40] = 0;
        let dict_bt = ZtdDictionary::parse(&bad_tile, virt.len()).unwrap();
        assert!(dict_bt.can_full_rebuild(&bad_tile).is_err());
        assert!(matches!(
            dict_bt
                .rebuild_replace_texture(
                    &bad_tile,
                    0,
                    ZtdTextureReplacement::Rgba {
                        rgba: &big,
                        w: 8,
                        h: 8,
                        target_dxgi: None,
                        generate_mips: false,
                    },
                )
                .unwrap_err(),
            AssetError::WriteRefused(_)
        ));
    }
}
