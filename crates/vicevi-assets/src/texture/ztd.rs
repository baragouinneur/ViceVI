//! Clean-room `.ztd` texture dictionary (type 5) reader and in-place / same-size replacer
//! strictly following verified `FORMAT.md` offsets.

use crate::texture::codec::{
    decode_blocks_to_rgba, detile_level, downsample_box2, dxgi_block_info, encode_rgba_to_bc,
    gfx10_mip_chain, parse_dds, retile_level,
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
        let tex = self
            .textures
            .get(idx)
            .ok_or_else(|| AssetError::InvalidFormat("texture index out of range".into()))?;
        let (linear, lw, lh) = self.decode_mip_linear(data, idx, 0)?;
        decode_blocks_to_rgba(&linear, lw, lh, tex.dxgi as u32)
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

    #[test]
    fn decode_rgba_out_of_bounds_returns_err() {
        let rgba = vec![255u8; 4 * 4 * 4];
        let (virt, phys) = ZtdDictionary::build_synthetic("bounds_tex", 4, 4, 71, &rgba).unwrap();
        let mut data = Vec::with_capacity(virt.len() + phys.len());
        data.extend_from_slice(&virt);
        data.extend_from_slice(&phys);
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
}
