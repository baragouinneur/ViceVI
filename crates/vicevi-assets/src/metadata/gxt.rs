//! Clean-room RAGE 9 `0DRP` text table (type 111 / `.zldbmt` / GXT) reader and re-encoder
//! strictly following verified `FORMAT.md` ("Text tables and other PSO resources").

use crate::{AssetError, AssetResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use vicevi_rpf9::joaat;

const VIRT_BASE: u64 = 0x5000_0000;
const KIND_STRINGS: u32 = 0x0010;
const KIND_VALUES: u32 = 0xA847_8889;
const KIND_MAP: u32 = 0x0101;
const KIND_ROOT: u32 = 0x9933_1089;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextTableEntry {
    pub hash: u32,
    pub hash_hex: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextTable {
    pub groups: u32,
    pub string_pages: u32,
    pub entries: Vec<TextTableEntry>,
}

fn rd16(b: &[u8], o: usize) -> AssetResult<u16> {
    Ok(u16::from_le_bytes(
        b.get(o..o + 2)
            .ok_or_else(|| AssetError::InvalidFormat("text table EOF u16".into()))?
            .try_into()
            .unwrap(),
    ))
}
fn rd32(b: &[u8], o: usize) -> AssetResult<u32> {
    Ok(u32::from_le_bytes(
        b.get(o..o + 4)
            .ok_or_else(|| AssetError::InvalidFormat("text table EOF u32".into()))?
            .try_into()
            .unwrap(),
    ))
}
fn rd64(b: &[u8], o: usize) -> AssetResult<u64> {
    Ok(u64::from_le_bytes(
        b.get(o..o + 8)
            .ok_or_else(|| AssetError::InvalidFormat("text table EOF u64".into()))?
            .try_into()
            .unwrap(),
    ))
}

fn voff(ptr: u64, len: usize) -> AssetResult<usize> {
    let r = ptr
        .checked_sub(VIRT_BASE)
        .ok_or_else(|| AssetError::InvalidFormat("invalid 0DRP virtual pointer".into()))?
        as usize;
    if r >= len {
        return Err(AssetError::InvalidFormat(
            "0DRP pointer out of bounds".into(),
        ));
    }
    Ok(r)
}

impl TextTable {
    /// Parse a decoded `0DRP` text table resource.
    pub fn parse(data: &[u8]) -> AssetResult<Self> {
        if data.len() < 0x50 || &data[0x10..0x14] != b"0DRP" {
            return Err(AssetError::InvalidFormat(
                "missing 0DRP text table magic".into(),
            ));
        }
        let regions_ptr = rd64(data, 0x38)?;
        let region_count = rd16(data, 0x4C)? as usize;
        let roff = voff(regions_ptr, data.len())?;

        let mut regions: Vec<(u32, usize, usize)> = Vec::with_capacity(region_count); // (kind, off, size)
        for i in 0..region_count {
            let o = roff + i * 16;
            let kind = rd32(data, o)?;
            let size = rd32(data, o + 4)? as usize;
            let ptr = rd64(data, o + 8)?;
            let r_start = voff(ptr, data.len())?;
            let r_end = r_start
                .checked_add(size)
                .ok_or_else(|| AssetError::InvalidFormat("0DRP region size overflow".into()))?;
            if r_end > data.len() {
                return Err(AssetError::InvalidFormat(
                    "0DRP region out of bounds".into(),
                ));
            }
            regions.push((kind, r_start, size));
        }

        let (_, val_off, val_size) = regions
            .iter()
            .copied()
            .find(|(k, _, _)| *k == KIND_VALUES)
            .ok_or_else(|| AssetError::InvalidFormat("missing 0DRP values region".into()))?;
        let (_, map_off, map_size) = regions
            .iter()
            .copied()
            .find(|(k, _, _)| *k == KIND_MAP)
            .ok_or_else(|| AssetError::InvalidFormat("missing 0DRP map region".into()))?;
        let (_, root_off, root_size) = regions
            .iter()
            .copied()
            .find(|(k, _, _)| *k == KIND_ROOT)
            .ok_or_else(|| AssetError::InvalidFormat("missing 0DRP root region".into()))?;
        if root_size < 16 {
            return Err(AssetError::InvalidFormat(
                "0DRP root region truncated".into(),
            ));
        }
        let groups = rd32(data, root_off)?;
        let string_pages = rd32(data, root_off + 8)?;

        // Map group layout: 16 control bytes + 16 x 16-byte slots = 272 bytes per group.
        let mut entries = Vec::new();
        for g in 0..groups as usize {
            let go = map_off + g * (16 + 16 * 16);
            if go + 272 > map_off + map_size {
                break;
            }
            for s in 0..16 {
                let ctrl = data[go + s];
                if ctrl == 0x80 {
                    continue;
                }
                let slot_off = go + 16 + s * 16;
                let label_hash = rd32(data, slot_off)?;
                let val_word = rd64(data, slot_off + 8)?;
                if (val_word & 0xF) != 1 {
                    // Non-string slot (e.g. ending in 5) skipped per spec.
                    continue;
                }
                let val_idx = (val_word >> 24) as usize;
                let vo = val_off + val_idx * 16;
                if vo + 16 > val_off + val_size {
                    continue;
                }
                let str_word = rd64(data, vo + 8)?;
                let region_1based = (str_word & 0xFFFFF) as usize;
                let str_off = (str_word >> 20) as usize;
                if region_1based == 0 || region_1based > regions.len() {
                    continue;
                }
                let (rk, rs, rsz) = regions[region_1based - 1];
                if rk != KIND_STRINGS || str_off >= rsz {
                    continue;
                }
                let slice = &data[rs + str_off..rs + rsz];
                let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
                let text = String::from_utf8_lossy(&slice[..end]).to_string();
                entries.push(TextTableEntry {
                    hash: label_hash,
                    hash_hex: format!("0x{label_hash:08x}"),
                    text,
                });
            }
        }
        entries.sort_by_key(|e| e.hash);

        Ok(Self {
            groups,
            string_pages,
            entries,
        })
    }

    /// Encode this text table back into a canonical, 16-byte-aligned `0DRP` resource payload.
    /// Uses single string page (or minimal pages) and power-of-two open-addressed 16-slot groups.
    pub fn to_bytes(&self) -> AssetResult<Vec<u8>> {
        let mut sorted = self.entries.clone();
        sorted.sort_by_key(|e| e.hash);

        // Pick smallest power-of-two group count keeping load factor <= 7/8.
        let mut groups = 1usize;
        while groups * 14 < sorted.len().max(1) {
            groups <<= 1;
        }
        let group_stride = 16 + 16 * 16; // 272 bytes

        // Build deduplicated string page.
        let mut str_page = Vec::new();
        let mut str_offsets: HashMap<String, usize> = HashMap::new();
        let mut values = Vec::with_capacity(sorted.len() * 16);
        let mut map_buf = vec![0u8; groups * group_stride];
        for g in 0..groups {
            let go = g * group_stride;
            map_buf[go..go + 16].fill(0x80);
        }

        for (i, entry) in sorted.iter().enumerate() {
            let s_off = *str_offsets.entry(entry.text.clone()).or_insert_with(|| {
                let off = str_page.len();
                str_page.extend_from_slice(entry.text.as_bytes());
                str_page.push(0);
                off
            });
            // Region index 3 (0-based) => 1-based id 4.
            let str_word = ((s_off as u64) << 20) | 4u64;
            values.extend_from_slice(&0u64.to_le_bytes());
            values.extend_from_slice(&str_word.to_le_bytes());

            let home = ((entry.hash >> 7) as usize) & (groups - 1);
            let mut placed = false;
            for step in 0..groups {
                let g = (home + step) & (groups - 1);
                let go = g * group_stride;
                if let Some(slot) = (0..16).find(|&s| map_buf[go + s] == 0x80) {
                    map_buf[go + slot] = (entry.hash & 0x7F) as u8;
                    let so = go + 16 + slot * 16;
                    map_buf[so..so + 4].copy_from_slice(&entry.hash.to_le_bytes());
                    let val_word = ((i as u64) << 24) | 1u64;
                    map_buf[so + 8..so + 16].copy_from_slice(&val_word.to_le_bytes());
                    placed = true;
                    break;
                }
            }
            if !placed {
                return Err(AssetError::WriteRefused("0DRP hash map full".into()));
            }
        }

        // Pad sections cleanly to 16 bytes.
        let mut root_buf = [0u8; 16];
        root_buf[0..4].copy_from_slice(&(groups as u32).to_le_bytes());
        root_buf[4..8].copy_from_slice(&(sorted.len() as u32).to_le_bytes());
        root_buf[8..12].copy_from_slice(&1u32.to_le_bytes());

        let header_size = 0x50usize;
        let page_map_off = header_size;
        let page_map_size = 0x18usize;
        let val_off = (page_map_off + page_map_size).next_multiple_of(16);
        let root_off = (val_off + values.len()).next_multiple_of(16);
        let map_off = (root_off + root_buf.len()).next_multiple_of(16);
        let str_off = (map_off + map_buf.len()).next_multiple_of(16);
        let regions_off = (str_off + str_page.len()).next_multiple_of(16);
        let total = (regions_off + 4 * 16).next_multiple_of(16);

        let mut out = vec![0u8; total];
        out[0x08..0x10].copy_from_slice(&(VIRT_BASE + page_map_off as u64).to_le_bytes());
        out[0x10..0x14].copy_from_slice(b"0DRP");
        out[0x14] = 0x7A;
        // Root ref: region 2 (1-based) offset 0.
        out[0x20..0x28].copy_from_slice(&2u64.to_le_bytes());
        out[0x38..0x40].copy_from_slice(&(VIRT_BASE + regions_off as u64).to_le_bytes());
        out[0x4C..0x4E].copy_from_slice(&4u16.to_le_bytes());
        out[page_map_off + 8] = 1; // 1 virtual block
        out[page_map_off + 9] = 0; // 0 physical blocks

        out[val_off..val_off + values.len()].copy_from_slice(&values);
        out[root_off..root_off + 16].copy_from_slice(&root_buf);
        out[map_off..map_off + map_buf.len()].copy_from_slice(&map_buf);
        out[str_off..str_off + str_page.len()].copy_from_slice(&str_page);

        let write_reg = |buf: &mut [u8], idx: usize, kind: u32, off: usize, size: usize| {
            let o = regions_off + idx * 16;
            buf[o..o + 4].copy_from_slice(&kind.to_le_bytes());
            buf[o + 4..o + 8].copy_from_slice(&(size as u32).to_le_bytes());
            buf[o + 8..o + 16].copy_from_slice(&(VIRT_BASE + off as u64).to_le_bytes());
        };
        write_reg(&mut out, 0, KIND_VALUES, val_off, values.len());
        write_reg(&mut out, 1, KIND_ROOT, root_off, 16);
        write_reg(&mut out, 2, KIND_MAP, map_off, map_buf.len());
        write_reg(&mut out, 3, KIND_STRINGS, str_off, str_page.len());
        Ok(out)
    }

    pub fn set_label(&mut self, key_or_hex: &str, text: String) {
        let hash = if let Some(hex_part) = key_or_hex
            .strip_prefix("0x")
            .or_else(|| key_or_hex.strip_prefix("0X"))
        {
            u32::from_str_radix(hex_part, 16).unwrap_or_else(|_| joaat(key_or_hex.as_bytes()))
        } else {
            joaat(key_or_hex.as_bytes())
        };
        if let Some(existing) = self.entries.iter_mut().find(|e| e.hash == hash) {
            existing.text = text;
        } else {
            self.entries.push(TextTableEntry {
                hash,
                hash_hex: format!("0x{hash:08x}"),
                text,
            });
            self.entries.sort_by_key(|e| e.hash);
        }
    }

    pub fn to_json_pretty(&self) -> AssetResult<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }
}
