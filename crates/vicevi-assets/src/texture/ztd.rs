//! Clean-room `.ztd` texture dictionary (type 5) reader and in-place / same-size replacer
//! strictly following verified `FORMAT.md` offsets.

use crate::texture::codec::{
    decode_blocks_to_rgba, detile_level, dxgi_block_info, encode_rgba_to_bc, gfx10_mip_chain,
    parse_dds, retile_level,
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
        let virt = &data[..virtual_size];
        let psize = data.len() - virtual_size;

        let hashes_ptr = rd64(virt, 0x20)?;
        let hash_count = rd16(virt, 0x28)? as usize;
        let tex_ptrs_ptr = rd64(virt, 0x30)?;
        let tex_count = rd16(virt, 0x38)? as usize;
        if hash_count != tex_count {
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
            if p_off + stored_len > psize {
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

    pub fn decode_rgba(&self, data: &[u8], idx: usize) -> AssetResult<Vec<u8>> {
        let tex = self
            .textures
            .get(idx)
            .ok_or_else(|| AssetError::InvalidFormat("texture index out of range".into()))?;
        let (linear, lw, lh) = self.decode_mip_linear(data, idx, 0)?;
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
        let (_, elem_bytes) = dxgi_block_info(dxgi as u32)
            .ok_or_else(|| AssetError::InvalidFormat("unsupported dxgi".into()))?;
        let linear = encode_rgba_to_bc(rgba, w as u32, h as u32, dxgi as u32)?;
        let (places, total) = gfx10_mip_chain(dxgi as u32, w as u32, h as u32, 1, false, 0)?;
        let mut phys = vec![0u8; total as usize];
        retile_level(&linear, &mut phys, &places[0], dxgi as u32, false)?;

        let elements = (total as usize / elem_bytes) as u32;
        let virt_size = 0x200usize;
        let mut virt = vec![0u8; virt_size];

        // Page map at 0x40
        virt[0x08..0x10].copy_from_slice(&(VIRT_BASE + 0x40).to_le_bytes());
        virt[0x18..0x20].copy_from_slice(&1u64.to_le_bytes());
        virt[0x48] = 1; // 1 virtual block
        virt[0x49] = 1; // 1 physical block

        // Hashes array at 0x60, texture ptr array at 0x70
        let hash = joaat(name.to_ascii_lowercase().as_bytes());
        virt[0x20..0x28].copy_from_slice(&(VIRT_BASE + 0x60).to_le_bytes());
        virt[0x28..0x2A].copy_from_slice(&1u16.to_le_bytes());
        virt[0x2A..0x2C].copy_from_slice(&1u16.to_le_bytes());
        virt[0x60..0x64].copy_from_slice(&hash.to_le_bytes());

        virt[0x30..0x38].copy_from_slice(&(VIRT_BASE + 0x70).to_le_bytes());
        virt[0x38..0x3A].copy_from_slice(&1u16.to_le_bytes());
        virt[0x3A..0x3C].copy_from_slice(&1u16.to_le_bytes());
        virt[0x70..0x78].copy_from_slice(&(VIRT_BASE + 0x80).to_le_bytes());

        // Texture header (0x70 bytes) at 0x80
        let t = 0x80usize;
        virt[t + 0x08..t + 0x0C].copy_from_slice(&elements.to_le_bytes());
        virt[t + 0x0C..t + 0x0E].copy_from_slice(&(elem_bytes as u16).to_le_bytes());
        virt[t + 0x0E..t + 0x10].copy_from_slice(&8u16.to_le_bytes());
        virt[t + 0x10..t + 0x18].copy_from_slice(&0x980u64.to_le_bytes());
        virt[t + 0x18..t + 0x20].copy_from_slice(&PHYS_BASE.to_le_bytes());
        virt[t + 0x28..t + 0x30].copy_from_slice(&(VIRT_BASE + (t + 0x50) as u64).to_le_bytes());
        virt[t + 0x30..t + 0x38].copy_from_slice(&(VIRT_BASE + 0x100).to_le_bytes());
        virt[t + 0x38..t + 0x3A].copy_from_slice(&w.to_le_bytes());
        virt[t + 0x3A..t + 0x3C].copy_from_slice(&h.to_le_bytes());
        virt[t + 0x3C..t + 0x3E].copy_from_slice(&1u16.to_le_bytes());
        virt[t + 0x3E] = 1; // 2D texture
        virt[t + 0x3F] = dxgi;
        virt[t + 0x40] = 5; // Xbox Gfx10 4 KiB
        virt[t + 0x42] = 1; // 1 mip level
        let defaults_43 = [0u8, 0, 0, 1, 0, 0, 0, 0, 0, 2, 0, 0, 0];
        virt[t + 0x43..t + 0x50].copy_from_slice(&defaults_43);
        let defaults_60 = [0x41u8, 0x02, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
        virt[t + 0x60..t + 0x68].copy_from_slice(&defaults_60);

        // Name record at 0x100 (8 zero bytes + C-string)
        let nb = name.as_bytes();
        let copy_len = nb.len().min(0xF0);
        virt[0x108..0x108 + copy_len].copy_from_slice(&nb[..copy_len]);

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

fn downsample_box2(src: &[u8], w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    let nw = (w / 2).max(1);
    let nh = (h / 2).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0u32; 4];
            let mut cnt = 0u32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = (x * 2 + dx).min(w - 1);
                    let sy = (y * 2 + dy).min(h - 1);
                    let off = ((sy * w + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += src[off + c] as u32;
                    }
                    cnt += 1;
                }
            }
            let doff = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                out[doff + c] = (sum[c] / cnt) as u8;
            }
        }
    }
    (nw, nh, out)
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
}
