//! Clean-room RAGE 9 Drawable (`.zdr`) and Drawable Dictionary (`.zdd`) parser
//! strictly following verified `docs/drawable_format.md`.
//!
//! Read-only in v1 (`SpecCoverage::Partial`). Unrecognized layouts fail cleanly so callers
//! degrade to `UnverifiedRaw` without guessing undocumented fields.

use crate::{AssetError, AssetResult};
use serde::{Deserialize, Serialize};

const VIRT_BASE: u64 = 0x5000_0000;
const PHYS_BASE: u64 = 0x6000_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrawableHeaderInfo {
    pub name: String,
    pub sphere_center: [f32; 3],
    pub sphere_radius: f32,
    pub aabb_min: [f32; 3],
    pub aabb_max: [f32; 3],
}

#[derive(Debug, Clone)]
pub struct DecodedGeometry {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct DecodedDrawable {
    pub info: DrawableHeaderInfo,
    pub geometries: Vec<DecodedGeometry>,
}

#[derive(Debug, Clone)]
pub struct DecodedMesh {
    pub drawables: Vec<DecodedDrawable>,
}

fn rd16(b: &[u8], o: usize) -> AssetResult<u16> {
    Ok(u16::from_le_bytes(
        b.get(o..o + 2)
            .ok_or_else(|| AssetError::InvalidFormat("drawable EOF u16".into()))?
            .try_into()
            .unwrap(),
    ))
}
fn rd32(b: &[u8], o: usize) -> AssetResult<u32> {
    Ok(u32::from_le_bytes(
        b.get(o..o + 4)
            .ok_or_else(|| AssetError::InvalidFormat("drawable EOF u32".into()))?
            .try_into()
            .unwrap(),
    ))
}
fn rd64(b: &[u8], o: usize) -> AssetResult<u64> {
    Ok(u64::from_le_bytes(
        b.get(o..o + 8)
            .ok_or_else(|| AssetError::InvalidFormat("drawable EOF u64".into()))?
            .try_into()
            .unwrap(),
    ))
}
fn rdf32(b: &[u8], o: usize) -> AssetResult<f32> {
    Ok(f32::from_bits(rd32(b, o)?))
}

fn voff(ptr: u64, vsize: usize) -> AssetResult<usize> {
    let r = ptr
        .checked_sub(VIRT_BASE)
        .ok_or_else(|| AssetError::InvalidFormat(format!("bad virt ptr 0x{ptr:X}")))?
        as usize;
    if r >= vsize {
        return Err(AssetError::InvalidFormat(format!(
            "virt ptr 0x{ptr:X} out of range"
        )));
    }
    Ok(r)
}

fn poff(ptr: u64, psize: usize) -> AssetResult<usize> {
    let r = ptr
        .checked_sub(PHYS_BASE)
        .ok_or_else(|| AssetError::InvalidFormat(format!("bad phys ptr 0x{ptr:X}")))?
        as usize;
    if r >= psize {
        return Err(AssetError::InvalidFormat(format!(
            "phys ptr 0x{ptr:X} out of range"
        )));
    }
    Ok(r)
}

/// Decode either a single `.zdr` drawable (`is_dict = false`) or a `.zdd` drawable dictionary (`is_dict = true`).
pub fn decode_drawable_or_dict(
    data: &[u8],
    virtual_size: usize,
    is_dict: bool,
) -> AssetResult<DecodedMesh> {
    if virtual_size < 0xE0 || virtual_size > data.len() {
        return Err(AssetError::InvalidFormat(
            "drawable virtual block too small".into(),
        ));
    }
    let virt = &data[..virtual_size];
    let phys = &data[virtual_size..];

    let mut drawables = Vec::new();
    if is_dict {
        let values_ptr = rd64(virt, 0x30)?;
        let count = rd16(virt, 0x38)? as usize;
        let arr_off = voff(values_ptr, virtual_size)?;
        for i in 0..count {
            let d_ptr = rd64(virt, arr_off + i * 8)?;
            let d_off = voff(d_ptr, virtual_size)?;
            drawables.push(decode_single_drawable(virt, phys, d_off)?);
        }
    } else {
        drawables.push(decode_single_drawable(virt, phys, 0)?);
    }

    if drawables.is_empty() || drawables.iter().all(|d| d.geometries.is_empty()) {
        return Err(AssetError::Unverified(
            "no decodable LOD0 geometry found".into(),
        ));
    }
    Ok(DecodedMesh { drawables })
}

fn decode_single_drawable(virt: &[u8], phys: &[u8], off: usize) -> AssetResult<DecodedDrawable> {
    if off + 0xB8 > virt.len() {
        return Err(AssetError::InvalidFormat(
            "drawable header truncated".into(),
        ));
    }
    let sphere_center = [
        rdf32(virt, off + 0x20)?,
        rdf32(virt, off + 0x24)?,
        rdf32(virt, off + 0x28)?,
    ];
    let sphere_radius = rdf32(virt, off + 0x2C)?;
    let aabb_min = [
        rdf32(virt, off + 0x30)?,
        rdf32(virt, off + 0x34)?,
        rdf32(virt, off + 0x38)?,
    ];
    let aabb_max = [
        rdf32(virt, off + 0x40)?,
        rdf32(virt, off + 0x44)?,
        rdf32(virt, off + 0x48)?,
    ];

    let name_ptr = rd64(virt, off + 0xA8)?;
    let name = if name_ptr != 0 {
        let no = voff(name_ptr, virt.len())?;
        let slice = &virt[no..];
        let end = slice
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(slice.len().min(128));
        String::from_utf8_lossy(&slice[..end]).to_string()
    } else {
        "drawable".to_string()
    };

    // LOD0 group pointer at +0x50.
    let lod0_ptr = rd64(virt, off + 0x50)?;
    let mut geometries = Vec::new();
    if lod0_ptr != 0 {
        let lo = voff(lod0_ptr, virt.len())?;
        let models_ptr = rd64(virt, lo)?;
        let model_count = rd16(virt, lo + 8)? as usize;
        let mo_arr = voff(models_ptr, virt.len())?;
        for mi in 0..model_count {
            let m_ptr = rd64(virt, mo_arr + mi * 8)?;
            let mo = voff(m_ptr, virt.len())?;
            let geoms_ptr = rd64(virt, mo + 0x08)?;
            let geom_count = rd16(virt, mo + 0x10)? as usize;
            let g_arr = voff(geoms_ptr, virt.len())?;
            for gi in 0..geom_count {
                let g_ptr = rd64(virt, g_arr + gi * 8)?;
                let go = voff(g_ptr, virt.len())?;
                if let Ok(geom) = decode_geometry(virt, phys, go) {
                    geometries.push(geom);
                }
            }
        }
    }

    Ok(DecodedDrawable {
        info: DrawableHeaderInfo {
            name,
            sphere_center,
            sphere_radius,
            aabb_min,
            aabb_max,
        },
        geometries,
    })
}

fn decode_geometry(virt: &[u8], phys: &[u8], go: usize) -> AssetResult<DecodedGeometry> {
    let vb_ptr = rd64(virt, go + 0x08)?;
    let idesc_ptr = rd64(virt, go + 0x40)?;
    let vb_off = voff(vb_ptr, virt.len())?;
    let idesc_off = voff(idesc_ptr, virt.len())?;

    let vb_phys_ptr = rd64(virt, vb_off + 0x18)?;
    let layout_ptr = rd64(virt, vb_off + 0x40)?;
    let vb_phys_off = poff(vb_phys_ptr, phys.len())?;
    let lo = voff(layout_ptr, virt.len())?;
    if lo + 0x13C > virt.len() {
        return Err(AssetError::InvalidFormat("vertex layout truncated".into()));
    }
    let vertex_count = (rd32(virt, lo + 0x138)? >> 10) as usize;
    if vertex_count == 0 || vertex_count > 5_000_000 {
        return Err(AssetError::InvalidFormat("invalid vertex count".into()));
    }

    // Check attribute offsets & descriptors in graphics vertex buffer.
    let vdata = &phys[vb_phys_off..];
    if vdata.len() < 0x80 {
        return Err(AssetError::InvalidFormat(
            "vertex graphics header truncated".into(),
        ));
    }

    // Read up to 16 attribute descriptors `{ kind | size << 3 | offset << 7 }`.
    let mut pos_desc: Option<(u32, usize, usize)> = None; // (kind, size, data_off)
    let mut norm_desc: Option<(u32, usize, usize)> = None;
    let mut uv_desc: Option<(u32, usize, usize)> = None;

    let pos_sem_off = rd32(virt, lo)?;
    let norm_sem_off = rd32(virt, lo + 4 * 4)?;
    let uv_sem_off = rd32(virt, lo + 28 * 4)?;

    for i in 0..16 {
        let d = rd32(vdata, i * 4)?;
        if d == 0 {
            continue;
        }
        let kind = d & 0x0F;
        let sz = ((d >> 3) & 0x3C) as usize;
        let off = (d >> 7) as usize;
        if off == pos_sem_off as usize
            || (pos_desc.is_none() && ((d & 0x7F) == 0x42 || (d & 0x7F) == 0x63))
        {
            pos_desc = Some((kind, sz, off));
        } else if norm_sem_off != 0x80 && (off == norm_sem_off as usize || kind == 1) {
            norm_desc = Some((kind, sz, off));
        } else if uv_sem_off != 0x80 && (off == uv_sem_off as usize || (d & 0x7F) == 0x28) {
            uv_desc = Some((kind, sz, off));
        }
    }

    // Parse bias/scale for format-66 quantized positions (offsets +96, +108, +112 per drawable_format.md).
    let (pos_kind, pos_size, pos_off) = pos_desc.ok_or_else(|| {
        AssetError::Unverified(
            "drawable vertex buffer missing recognized position descriptor".into(),
        )
    })?;
    let positions = if pos_size == 12 || pos_kind == 3 {
        // Format 99: raw float3
        let need = vertex_count
            .checked_mul(12)
            .and_then(|n| pos_off.checked_add(n))
            .ok_or_else(|| AssetError::InvalidFormat("vertex buffer size overflow".into()))?;
        if need > vdata.len() {
            return Err(AssetError::InvalidFormat(
                "vertex position buffer truncated".into(),
            ));
        }
        let mut p = Vec::with_capacity(vertex_count);
        for v in 0..vertex_count {
            let o = pos_off + v * 12;
            p.push([rdf32(vdata, o)?, rdf32(vdata, o + 4)?, rdf32(vdata, o + 8)?]);
        }
        p
    } else if pos_size == 8 {
        // Format 66: 24-bit X, 24-bit Y, 16-bit Z quantized with bias (+96) and scale (+112).
        let need = vertex_count
            .checked_mul(8)
            .and_then(|n| pos_off.checked_add(n))
            .ok_or_else(|| AssetError::InvalidFormat("vertex buffer size overflow".into()))?;
        if need > vdata.len() {
            return Err(AssetError::InvalidFormat(
                "vertex position buffer truncated".into(),
            ));
        }
        let bias = [rdf32(vdata, 96)?, rdf32(vdata, 100)?, rdf32(vdata, 104)?];
        let scale = [rdf32(vdata, 112)?, rdf32(vdata, 116)?, rdf32(vdata, 120)?];
        let mut p_vec = Vec::with_capacity(vertex_count);
        for v in 0..vertex_count {
            let o = pos_off + v * 8;
            let raw = rd64(vdata, o)?;
            let qx = (raw & 0xFF_FFFF) as f32;
            let qy = ((raw >> 24) & 0xFF_FFFF) as f32;
            let qz = ((raw >> 48) & 0xFFFF) as f32;
            let p = [
                bias[0] + scale[0] * qx,
                bias[1] + scale[1] * qy,
                bias[2] + scale[2] * qz,
            ];
            if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
                return Err(AssetError::InvalidFormat(
                    "non-finite vertex position".into(),
                ));
            }
            p_vec.push(p);
        }
        p_vec
    } else {
        return Err(AssetError::Unverified(format!(
            "unsupported position vertex size {pos_size}"
        )));
    };

    // Octahedral 10:10 normals (semantic 4) when present.
    let mut normals = Vec::new();
    if let Some((_, 4, noff)) = norm_desc {
        if noff
            .checked_add(vertex_count.saturating_mul(4))
            .is_some_and(|end| end <= vdata.len())
        {
            normals.reserve(vertex_count);
            for v in 0..vertex_count {
                let w = rd32(vdata, noff + v * 4)?;
                let mut x = ((w & 0x3FF) as f32) / 511.5 - 1.0;
                let mut y = (((w >> 10) & 0x3FF) as f32) / 511.5 - 1.0;
                let z = 1.0 - x.abs() - y.abs();
                if z < 0.0 {
                    let nx = (1.0 - y.abs()) * if x >= 0.0 { 1.0 } else { -1.0 };
                    let ny = (1.0 - x.abs()) * if y >= 0.0 { 1.0 } else { -1.0 };
                    x = nx;
                    y = ny;
                }
                let len = (x * x + y * y + z * z).sqrt().max(1e-6);
                normals.push([x / len, y / len, z / len]);
            }
        }
    }

    // snorm16x2 UVs (semantic 28) scaled by f32 at +0x7C.
    let mut uvs = Vec::new();
    if let Some((_, 4, uoff)) = uv_desc {
        if uoff
            .checked_add(vertex_count.saturating_mul(4))
            .is_some_and(|end| end <= vdata.len())
        {
            let uv_scale = rdf32(vdata, 0x7C).unwrap_or(1.0);
            let uv_scale = if uv_scale.is_finite() && uv_scale != 0.0 {
                uv_scale
            } else {
                1.0
            };
            uvs.reserve(vertex_count);
            for v in 0..vertex_count {
                let o = uoff + v * 4;
                let u = ((rd16(vdata, o)? as i16) as f32 / 32767.0).max(-1.0) * uv_scale;
                let tv = ((rd16(vdata, o + 2)? as i16) as f32 / 32767.0).max(-1.0) * uv_scale;
                uvs.push([u, tv]);
            }
        }
    }

    // Index descriptor + clustered meshlet index decode per `docs/drawable_format.md`.
    let ib_ptr = rd64(virt, idesc_off)?;
    let cluster_count = rd16(virt, idesc_off + 8)? as usize;
    let tri_lo = rd16(virt, idesc_off + 10)? as usize;
    let refs_word = rd32(virt, idesc_off + 12)?;
    let tri_count = tri_lo | (((refs_word & 0xFF) as usize) << 16);
    let ref_count = (refs_word >> 8) as usize;

    let ib_off = voff(ib_ptr, virt.len())?;
    let ib_phys_ptr = rd64(virt, ib_off + 0x18)?;
    let ib_phys_off = poff(ib_phys_ptr, phys.len())?;
    let idata = &phys[ib_phys_off..];

    // Header: 3 x u32 counts, then 16-byte cluster records, then u32 packed tris, then u16 remap table.
    let cluster_base = 12usize;
    let cluster_bytes = cluster_count
        .checked_mul(16)
        .ok_or_else(|| AssetError::InvalidFormat("cluster count overflow".into()))?;
    let tri_base = cluster_base
        .checked_add(cluster_bytes)
        .ok_or_else(|| AssetError::InvalidFormat("tri base overflow".into()))?;
    let tri_bytes = tri_count
        .checked_mul(4)
        .ok_or_else(|| AssetError::InvalidFormat("triangle count overflow".into()))?;
    let ref_base = tri_base
        .checked_add(tri_bytes)
        .ok_or_else(|| AssetError::InvalidFormat("ref base overflow".into()))?;
    let ref_bytes = ref_count
        .checked_mul(2)
        .ok_or_else(|| AssetError::InvalidFormat("ref count overflow".into()))?;
    let total_index_bytes = ref_base
        .checked_add(ref_bytes)
        .ok_or_else(|| AssetError::InvalidFormat("index buffer overflow".into()))?;
    if total_index_bytes > idata.len() {
        return Err(AssetError::InvalidFormat(
            "index graphics buffer truncated".into(),
        ));
    }

    let mut cluster_ref_starts = Vec::with_capacity(cluster_count);
    let mut running_ref = 0usize;
    for ci in 0..cluster_count {
        let co = cluster_base + ci * 16;
        // Support both explicit ref start (synthetic) and sequential accumulation.
        let explicit_start = rd32(idata, co)? as usize;
        let start = if ci == 0 || explicit_start < ref_count {
            explicit_start
        } else {
            running_ref
        };
        cluster_ref_starts.push(start);
        running_ref = running_ref.max(start);
    }

    let index_cap = tri_count
        .checked_mul(3)
        .ok_or_else(|| AssetError::InvalidFormat("triangle index allocation overflow".into()))?;
    let mut indices = Vec::with_capacity(index_cap);
    for ti in 0..tri_count {
        let tw = rd32(idata, tri_base + ti * 4)?;
        let c0 = (tw & 0x7F) as usize;
        let c1 = ((tw >> 7) & 0x7F) as usize;
        let c2 = ((tw >> 14) & 0x7F) as usize;
        let ci = ((tw >> 21) & 0x7FF) as usize;
        let rbase = *cluster_ref_starts.get(ci).ok_or_else(|| {
            AssetError::InvalidFormat("triangle references invalid cluster index".into())
        })?;
        for local in [c0, c1, c2] {
            let remap_idx = rbase + local;
            let gv = rd16(idata, ref_base + remap_idx * 2)? as u32;
            if gv as usize >= vertex_count {
                return Err(AssetError::InvalidFormat(
                    "triangle vertex index out of bounds".into(),
                ));
            }
            indices.push(gv);
        }
    }

    Ok(DecodedGeometry {
        positions,
        normals,
        uvs,
        indices,
    })
}

/// Build a valid minimal synthetic `.zdr` resource `(virtual_bytes, physical_bytes)` (a unit cube/pyramid)
/// strictly following `docs/drawable_format.md` layout using format-99 float3 positions and clustered indices.
pub fn build_synthetic_zdr(name: &str) -> (Vec<u8>, Vec<u8>) {
    let verts: [[f32; 3]; 4] = [
        [0.0, 1.0, 0.0],
        [-0.866, -0.5, 0.5],
        [0.866, -0.5, 0.5],
        [0.0, -0.5, -1.0],
    ];
    let tris: [[usize; 3]; 4] = [[0, 1, 2], [0, 2, 3], [0, 3, 1], [1, 3, 2]];

    // Physical block: vertex data at 0x00, index data aligned at 0x100.
    let mut phys = vec![0u8; 0x200];
    // Vertex descriptor 0: float3 (size=12, kind=3, offset=0x80)
    let desc0 = 3u32 | (12u32 << 3) | (0x80u32 << 7);
    phys[0..4].copy_from_slice(&desc0.to_le_bytes());
    for (i, v) in verts.iter().enumerate() {
        let o = 0x80 + i * 12;
        phys[o..o + 4].copy_from_slice(&v[0].to_le_bytes());
        phys[o + 4..o + 8].copy_from_slice(&v[1].to_le_bytes());
        phys[o + 8..o + 12].copy_from_slice(&v[2].to_le_bytes());
    }

    // Index buffer at phys offset 0x100
    let ib = 0x100usize;
    phys[ib..ib + 4].copy_from_slice(&0x8000_0001u32.to_le_bytes()); // 1 cluster
    phys[ib + 4..ib + 8].copy_from_slice(&(tris.len() as u32).to_le_bytes());
    phys[ib + 8..ib + 12].copy_from_slice(&(verts.len() as u32).to_le_bytes());
    // 1 cluster record (16 bytes) starting at remap index 0
    phys[ib + 12..ib + 16].copy_from_slice(&0u32.to_le_bytes());
    // 4 packed triangles
    for (i, t) in tris.iter().enumerate() {
        let w = (t[0] as u32) | ((t[1] as u32) << 7) | ((t[2] as u32) << 14);
        let o = ib + 12 + 16 + i * 4;
        phys[o..o + 4].copy_from_slice(&w.to_le_bytes());
    }
    // u16 remap table
    let remap_off = ib + 12 + 16 + tris.len() * 4;
    for i in 0..verts.len() {
        phys[remap_off + i * 2..remap_off + i * 2 + 2].copy_from_slice(&(i as u16).to_le_bytes());
    }

    // Virtual block layout:
    // 0x000: Drawable header (224 B)
    // 0x100: LOD group
    // 0x120: model ptr array (1 ptr -> 0x130)
    // 0x130: model struct
    // 0x180: geom ptr array (1 ptr -> 0x190)
    // 0x190: geom struct
    // 0x240: vertex buffer struct
    // 0x2A0: layout struct (320 B)
    // 0x400: index descriptor struct
    // 0x420: index buffer struct
    // 0x480: name C-string
    let mut virt = vec![0u8; 0x500];
    // Bounds
    virt[0x2C..0x30].copy_from_slice(&1.2f32.to_le_bytes());
    virt[0x30..0x34].copy_from_slice(&(-1.0f32).to_le_bytes());
    virt[0x34..0x38].copy_from_slice(&(-0.5f32).to_le_bytes());
    virt[0x38..0x3C].copy_from_slice(&(-1.0f32).to_le_bytes());
    virt[0x40..0x44].copy_from_slice(&1.0f32.to_le_bytes());
    virt[0x44..0x48].copy_from_slice(&1.0f32.to_le_bytes());
    virt[0x48..0x4C].copy_from_slice(&0.5f32.to_le_bytes());
    virt[0x50..0x58].copy_from_slice(&(VIRT_BASE + 0x100).to_le_bytes()); // lod0
    virt[0xA8..0xB0].copy_from_slice(&(VIRT_BASE + 0x480).to_le_bytes()); // name

    // LOD group
    virt[0x100..0x108].copy_from_slice(&(VIRT_BASE + 0x120).to_le_bytes());
    virt[0x108..0x10A].copy_from_slice(&1u16.to_le_bytes());
    virt[0x10A..0x10C].copy_from_slice(&1u16.to_le_bytes());
    virt[0x120..0x128].copy_from_slice(&(VIRT_BASE + 0x130).to_le_bytes());

    // Model
    virt[0x138..0x140].copy_from_slice(&(VIRT_BASE + 0x180).to_le_bytes());
    virt[0x140..0x142].copy_from_slice(&1u16.to_le_bytes());
    virt[0x142..0x144].copy_from_slice(&1u16.to_le_bytes());
    virt[0x180..0x188].copy_from_slice(&(VIRT_BASE + 0x190).to_le_bytes());

    // Geometry
    virt[0x198..0x1A0].copy_from_slice(&(VIRT_BASE + 0x240).to_le_bytes());
    virt[0x1D0..0x1D8].copy_from_slice(&(VIRT_BASE + 0x400).to_le_bytes());
    virt[0x220..0x228].copy_from_slice(&(VIRT_BASE + 0x2A0).to_le_bytes());

    // Vertex buffer
    virt[0x248..0x24C].copy_from_slice(&(verts.len() as u32).to_le_bytes());
    virt[0x24C..0x24E].copy_from_slice(&12u16.to_le_bytes());
    virt[0x258..0x260].copy_from_slice(&PHYS_BASE.to_le_bytes());
    virt[0x280..0x288].copy_from_slice(&(VIRT_BASE + 0x2A0).to_le_bytes());

    // Layout: all semantic offsets 0x80 except position=0x80 (default), count at +0x138
    virt[0x2A0..0x2A4].copy_from_slice(&0x80u32.to_le_bytes());
    for sem in [4usize, 28usize] {
        virt[0x2A0 + sem * 4..0x2A0 + sem * 4 + 4].copy_from_slice(&0x80u32.to_le_bytes());
    }
    virt[0x2A0 + 0x138..0x2A0 + 0x13C]
        .copy_from_slice(&(((verts.len() as u32) << 10) | 1).to_le_bytes());

    // Index descriptor
    virt[0x400..0x408].copy_from_slice(&(VIRT_BASE + 0x420).to_le_bytes());
    virt[0x408..0x40A].copy_from_slice(&1u16.to_le_bytes()); // clusters
    virt[0x40A..0x40C].copy_from_slice(&(tris.len() as u16).to_le_bytes());
    virt[0x40C..0x410].copy_from_slice(&((verts.len() as u32) << 8).to_le_bytes());

    // Index buffer
    virt[0x428..0x42C].copy_from_slice(&(tris.len() as u32).to_le_bytes());
    virt[0x42C..0x42E].copy_from_slice(&4u16.to_le_bytes());
    virt[0x438..0x440].copy_from_slice(&(PHYS_BASE + ib as u64).to_le_bytes());

    let nb = name.as_bytes();
    let cl = nb.len().min(0x70);
    virt[0x480..0x480 + cl].copy_from_slice(&nb[..cl]);

    (virt, phys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_absurd_vertex_and_cluster_counts_without_oom() {
        let (mut virt, phys) = build_synthetic_zdr("oom_probe");
        // Set absurd vertex count in layout struct (+0x2A0 + 0x138, shifted left by 10)
        let orig_layout_word = virt[0x2A0 + 0x138..0x2A0 + 0x13C].to_vec();
        virt[0x2A0 + 0x138..0x2A0 + 0x13C]
            .copy_from_slice(&((0x005F_FFFFu32 << 10) | 1).to_le_bytes());
        let mut combined = Vec::with_capacity(virt.len() + phys.len());
        combined.extend_from_slice(&virt);
        combined.extend_from_slice(&phys);
        assert!(decode_drawable_or_dict(&combined, virt.len(), false).is_err());

        // Restore valid vertex count, set absurd cluster count in virtual index descriptor (+0x408)
        virt[0x2A0 + 0x138..0x2A0 + 0x13C].copy_from_slice(&orig_layout_word);
        virt[0x408..0x40A].copy_from_slice(&0xFFFFu16.to_le_bytes());
        let mut combined2 = Vec::with_capacity(virt.len() + phys.len());
        combined2.extend_from_slice(&virt);
        combined2.extend_from_slice(&phys);
        assert!(decode_drawable_or_dict(&combined2, virt.len(), false).is_err());
    }
}
