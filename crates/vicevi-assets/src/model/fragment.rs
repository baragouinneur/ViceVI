//! Clean-room RAGE 9 Fragment (`.zft`, type 3) parser and synthetic articulated
//! vehicle builder strictly following public RAGE 9 layout specifications.
//!
//! Read-only in v0.5.0 (`SpecCoverage::Partial`).

use crate::model::drawable::{
    decode_single_drawable_at, rd16, rd32, rd64, rdi16, scan_drawables_in_block, voff_opt,
    DecodedDrawable, PARAM_BUMP_TEX, PARAM_DIFFUSE_TEX, PARAM_SPEC_TEX, PHYS_BASE,
    SHADER_VEHICLE_GLASS, SHADER_VEHICLE_PAINT, VIRT_BASE,
};
use crate::{AssetError, AssetResult};
use serde::{Deserialize, Serialize};
use vicevi_rpf9::{joaat, name64};

const MAX_FRAG_DRAWABLES: usize = 64;
const MAX_FRAG_GROUPS: usize = 4096;
const MAX_FRAG_PARTS: usize = 16384;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FragmentGroup {
    pub index: usize,
    pub bone_index: usize,
    pub bone_hash: u32,
    pub parent_group: Option<usize>,
    pub is_glass: bool,
    pub part_count: usize,
}

#[derive(Debug, Clone)]
pub struct DecodedFragment {
    pub name: String,
    pub drawables: Vec<DecodedDrawable>,
    pub groups: Vec<FragmentGroup>,
    pub total_parts: usize,
}

/// Decode a RAGE 9 `.zft` fragment resource `(virtual_size, physical_size)`.
pub fn decode_fragment(data: &[u8], virtual_size: usize) -> AssetResult<DecodedFragment> {
    if virtual_size < 0x40 || virtual_size > data.len() {
        return Err(AssetError::InvalidFormat(
            "fragment virtual block too small".into(),
        ));
    }
    let virt = &data[..virtual_size];
    let phys = &data[virtual_size..];

    let raw_drawable_count = rd16(virt, 0x30)? as usize;
    if raw_drawable_count > MAX_FRAG_DRAWABLES {
        return Err(AssetError::InvalidFormat(
            "fragment drawable count exceeds limit".into(),
        ));
    }
    let ng = rdi16(virt, 0x34).unwrap_or(0).max(0) as usize;
    let np = rd16(virt, 0x36).unwrap_or(0) as usize;
    if ng > MAX_FRAG_GROUPS || np > MAX_FRAG_PARTS {
        return Err(AssetError::InvalidFormat(
            "fragment group/part count exceeds limit".into(),
        ));
    }

    let mut drawables = Vec::new();
    let d_count = raw_drawable_count.max(1);
    if let Some(first_off) = voff_opt(rd64(virt, 0x18)?, virtual_size) {
        for i in 0..d_count {
            let d_off = first_off + i * 0x110;
            if d_off.checked_add(0xB8).is_none_or(|e| e > virtual_size) {
                break;
            }
            if let Ok(mut d) = decode_single_drawable_at(virt, phys, d_off, true) {
                if d.shaders.is_empty() && !drawables.is_empty() {
                    let first: &DecodedDrawable = &drawables[0];
                    d.shaders = first.shaders.clone();
                    d.embedded_ztd = first.embedded_ztd.clone();
                    d.embedded_textures = first.embedded_textures.clone();
                }
                if !d.geometries.is_empty() || !d.lods.is_empty() {
                    drawables.push(d);
                }
            }
        }
    }

    if drawables.is_empty() {
        drawables = scan_drawables_in_block(virt, phys, true)?;
    }
    if drawables.is_empty() {
        return Err(AssetError::Unverified(
            "no decodable geometry found in .zft fragment".into(),
        ));
    }

    let mut groups = Vec::new();
    if ng > 0 {
        if let Some(g_off) = rd64(virt, 0x20)
            .ok()
            .and_then(|p| voff_opt(p, virtual_size))
        {
            let bone_count = drawables[0].bones.len();
            for i in 0..ng {
                let g = g_off + i * 0x70;
                if g + 0x70 > virtual_size {
                    break;
                }
                let flags = rd32(virt, g).unwrap_or(0);
                let bone_hash = rd32(virt, g + 8).unwrap_or(0);
                let bone_i16 = rdi16(virt, g + 0x10).unwrap_or(-1);
                let parent_i16 = rdi16(virt, g + 0x16).unwrap_or(-1);
                let e0 = rd16(virt, g + 0x1A).unwrap_or(0) as usize;
                let e3 = rd16(virt, g + 0x20).unwrap_or(0) as usize;
                if bone_i16 >= 0 && (bone_count == 0 || (bone_i16 as usize) < bone_count) {
                    groups.push(FragmentGroup {
                        index: i,
                        bone_index: bone_i16 as usize,
                        bone_hash,
                        parent_group: usize::try_from(parent_i16).ok().filter(|&p| p < i),
                        is_glass: (flags & 2) != 0,
                        part_count: e3.saturating_sub(e0),
                    });
                }
            }
        }
    }

    let name = drawables[0].info.name.clone();
    Ok(DecodedFragment {
        name,
        drawables,
        groups,
        total_parts: np,
    })
}

// ---------------------------------------------------------------------------
// Synthetic RAGE 9 Z-up builder (vehicles & wheels) for Dev Sandbox & tests
// ---------------------------------------------------------------------------

struct VirtArena {
    bytes: Vec<u8>,
}

impl VirtArena {
    fn new(reserve: usize) -> Self {
        Self {
            bytes: vec![0u8; reserve],
        }
    }

    fn alloc(&mut self, size: usize) -> usize {
        let off = self.bytes.len().next_multiple_of(16);
        self.bytes.resize(off + size.next_multiple_of(16), 0);
        off
    }

    fn write_cstr(&mut self, s: &str) -> u64 {
        let off = self.alloc(s.len() + 1);
        self.bytes[off..off + s.len()].copy_from_slice(s.as_bytes());
        VIRT_BASE + off as u64
    }

    fn write_u16(&mut self, off: usize, v: u16) {
        self.bytes[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }

    fn write_i16(&mut self, off: usize, v: i16) {
        self.bytes[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }

    fn write_u32(&mut self, off: usize, v: u32) {
        self.bytes[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn write_u64(&mut self, off: usize, v: u64) {
        self.bytes[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }

    fn write_f32(&mut self, off: usize, v: f32) {
        self.bytes[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
}

#[derive(Default, Clone)]
struct MeshPart {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    bone: u8,
    shader: u16,
}

impl MeshPart {
    fn new(bone: u8, shader: u16) -> Self {
        Self {
            bone,
            shader,
            ..Default::default()
        }
    }

    fn push_quad(&mut self, p: [[f32; 3]; 4], n: [f32; 3], uv: [[f32; 2]; 4]) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&p);
        self.normals.extend_from_slice(&[n; 4]);
        self.uvs.extend_from_slice(&uv);
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Axis-aligned box in RAGE Z-up coordinates.
    fn add_box(&mut self, center: [f32; 3], size: [f32; 3]) {
        let (cx, cy, cz) = (center[0], center[1], center[2]);
        let (hx, hy, hz) = (size[0] * 0.5, size[1] * 0.5, size[2] * 0.5);
        let x0 = cx - hx;
        let x1 = cx + hx;
        let y0 = cy - hy;
        let y1 = cy + hy;
        let z0 = cz - hz;
        let z1 = cz + hz;
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

        // +Z top
        self.push_quad(
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [0.0, 0.0, 1.0],
            uvs,
        );
        // -Z bottom
        self.push_quad(
            [[x0, y1, z0], [x1, y1, z0], [x1, y0, z0], [x0, y0, z0]],
            [0.0, 0.0, -1.0],
            uvs,
        );
        // +Y front
        self.push_quad(
            [[x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]],
            [0.0, 1.0, 0.0],
            uvs,
        );
        // -Y rear
        self.push_quad(
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [0.0, -1.0, 0.0],
            uvs,
        );
        // +X right
        self.push_quad(
            [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
            [1.0, 0.0, 0.0],
            uvs,
        );
        // -X left
        self.push_quad(
            [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
            [-1.0, 0.0, 0.0],
            uvs,
        );
    }

    /// Tapered sports wedge (bottom rectangle at z0, narrower/sloped top at z1).
    #[allow(clippy::too_many_arguments)]
    fn add_frustum_z(
        &mut self,
        cx: f32,
        y0b: f32,
        y1b: f32,
        z0: f32,
        hx_b: f32,
        y0t: f32,
        y1t: f32,
        z1: f32,
        hx_t: f32,
    ) {
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let b0 = [cx - hx_b, y0b, z0];
        let b1 = [cx + hx_b, y0b, z0];
        let b2 = [cx + hx_b, y1b, z0];
        let b3 = [cx - hx_b, y1b, z0];
        let t0 = [cx - hx_t, y0t, z1];
        let t1 = [cx + hx_t, y0t, z1];
        let t2 = [cx + hx_t, y1t, z1];
        let t3 = [cx - hx_t, y1t, z1];

        let face = |s: &mut Self, p: [[f32; 3]; 4]| {
            let e1 = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
            let e2 = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
            let n = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
            s.push_quad(p, [n[0] / l, n[1] / l, n[2] / l], uvs);
        };
        face(self, [t0, t1, t2, t3]); // top
        face(self, [b3, b2, b1, b0]); // bottom
        face(self, [b2, b3, t3, t2]); // front
        face(self, [b0, b1, t1, t0]); // rear
        face(self, [b1, b2, t2, t1]); // right
        face(self, [b3, b0, t0, t3]); // left
    }

    /// Cylinder aligned along the X axis (wheels/axles in Z-up space).
    fn add_cylinder_x(&mut self, center: [f32; 3], radius: f32, width: f32, segments: usize) {
        let hx = width * 0.5;
        let x0 = center[0] - hx;
        let x1 = center[0] + hx;
        let tau = std::f32::consts::TAU;
        for i in 0..segments {
            let a0 = (i as f32 / segments as f32) * tau;
            let a1 = ((i + 1) as f32 / segments as f32) * tau;
            let (s0, c0) = a0.sin_cos();
            let (s1, c1) = a1.sin_cos();
            let y0 = center[1] + c0 * radius;
            let z0 = center[2] + s0 * radius;
            let y1 = center[1] + c1 * radius;
            let z1 = center[2] + s1 * radius;
            let nm = [0.0, (c0 + c1) * 0.5, (s0 + s1) * 0.5];
            let nl = (nm[1] * nm[1] + nm[2] * nm[2]).sqrt().max(1e-6);
            let n = [0.0, nm[1] / nl, nm[2] / nl];
            let u0 = i as f32 / segments as f32;
            let u1 = (i + 1) as f32 / segments as f32;
            self.push_quad(
                [[x0, y0, z0], [x1, y0, z0], [x1, y1, z1], [x0, y1, z1]],
                n,
                [[u0, 0.0], [u0, 1.0], [u1, 1.0], [u1, 0.0]],
            );
            // Left cap (-X)
            let base_l = self.positions.len() as u32;
            self.positions.extend_from_slice(&[
                [x0, center[1], center[2]],
                [x0, y1, z1],
                [x0, y0, z0],
            ]);
            self.normals.extend_from_slice(&[[-1.0, 0.0, 0.0]; 3]);
            self.uvs.extend_from_slice(&[
                [0.5, 0.5],
                [0.5 + c1 * 0.45, 0.5 + s1 * 0.45],
                [0.5 + c0 * 0.45, 0.5 + s0 * 0.45],
            ]);
            self.indices
                .extend_from_slice(&[base_l, base_l + 1, base_l + 2]);
            // Right cap (+X)
            let base_r = self.positions.len() as u32;
            self.positions.extend_from_slice(&[
                [x1, center[1], center[2]],
                [x1, y0, z0],
                [x1, y1, z1],
            ]);
            self.normals.extend_from_slice(&[[1.0, 0.0, 0.0]; 3]);
            self.uvs.extend_from_slice(&[
                [0.5, 0.5],
                [0.5 + c0 * 0.45, 0.5 + s0 * 0.45],
                [0.5 + c1 * 0.45, 0.5 + s1 * 0.45],
            ]);
            self.indices
                .extend_from_slice(&[base_r, base_r + 1, base_r + 2]);
        }
    }
}

struct ShaderSpec<'a> {
    hash: u32,
    params: &'a [(u32, &'a str)],
}

struct BoneSpec<'a> {
    name: &'a str,
    parent: i16,
    local_pos: [f32; 3],
    world_pos: [f32; 3],
}

fn write_shader_group(virt: &mut VirtArena, specs: &[ShaderSpec<'_>]) -> u64 {
    let sg_off = virt.alloc(0x28);
    let arr_off = virt.alloc(specs.len() * 8);
    virt.write_u64(sg_off + 0x10, VIRT_BASE + arr_off as u64);
    virt.write_u16(sg_off + 0x18, specs.len() as u16);
    virt.write_u16(sg_off + 0x1A, specs.len() as u16);

    for (i, sp) in specs.iter().enumerate() {
        let s_off = virt.alloc(0x30);
        virt.write_u64(arr_off + i * 8, VIRT_BASE + s_off as u64);
        virt.write_u32(s_off, sp.hash);

        let pcount = sp.params.len();
        let params_off = virt.alloc(8 + pcount * 8);
        virt.bytes[params_off + 1] = pcount as u8;
        virt.write_u64(s_off + 0x20, VIRT_BASE + params_off as u64);

        if pcount > 0 {
            let texs_off = virt.alloc(pcount * 8);
            virt.write_u64(s_off + 0x10, VIRT_BASE + texs_off as u64);
            for (k, &(param_hash, tex_name)) in sp.params.iter().enumerate() {
                virt.write_u32(params_off + 8 + k * 8, param_hash);
                virt.write_u32(params_off + 8 + k * 8 + 4, (k * 4) as u32);

                let t_obj = virt.alloc(0x40);
                virt.write_u64(texs_off + k * 8, VIRT_BASE + t_obj as u64);
                let nr_len = 16 + tex_name.len() + 1;
                let nr = virt.alloc(nr_len);
                virt.write_u64(nr + 8, name64(tex_name));
                virt.bytes[nr + 16..nr + 16 + tex_name.len()].copy_from_slice(tex_name.as_bytes());
                virt.write_u64(t_obj + 0x30, VIRT_BASE + nr as u64);
            }
        }
    }
    VIRT_BASE + sg_off as u64
}

fn write_skeleton(virt: &mut VirtArena, bones: &[BoneSpec<'_>]) -> u64 {
    let sk_off = virt.alloc(0x80);
    let b_arr = virt.alloc(bones.len() * 0x50);
    let inv_arr = virt.alloc(bones.len() * 0x40);
    virt.write_u64(sk_off + 0x28, VIRT_BASE + b_arr as u64);
    virt.write_u64(sk_off + 0x30, VIRT_BASE + inv_arr as u64);
    virt.write_u16(sk_off + 0x6C, bones.len() as u16);

    for (i, b) in bones.iter().enumerate() {
        let bo = b_arr + i * 0x50;
        let name_ptr = virt.write_cstr(b.name);
        // Identity quaternion (x, y, z, w)
        virt.write_f32(bo + 12, 1.0);
        // Local translation
        virt.write_f32(bo + 0x10, b.local_pos[0]);
        virt.write_f32(bo + 0x14, b.local_pos[1]);
        virt.write_f32(bo + 0x18, b.local_pos[2]);
        virt.write_u32(bo + 0x1C, joaat(b.name.as_bytes()));
        // Scale (1, 1, 1)
        virt.write_f32(bo + 0x20, 1.0);
        virt.write_f32(bo + 0x24, 1.0);
        virt.write_f32(bo + 0x28, 1.0);
        virt.write_u64(bo + 0x30, name_ptr);
        virt.write_u32(bo + 0x40, 0x07); // XYZ free rotation flags
        virt.write_i16(bo + 0x46, b.parent);

        // Inverse bind matrix (column-major 4x4 with translation = -world_pos)
        let io = inv_arr + i * 0x40;
        virt.write_f32(io, 1.0);
        virt.write_f32(io + 20, 1.0);
        virt.write_f32(io + 40, 1.0);
        virt.write_f32(io + 48, -b.world_pos[0]);
        virt.write_f32(io + 52, -b.world_pos[1]);
        virt.write_f32(io + 56, -b.world_pos[2]);
        virt.write_f32(io + 60, 1.0);
    }
    VIRT_BASE + sk_off as u64
}

fn write_geometry(virt: &mut VirtArena, phys: &mut Vec<u8>, part: &MeshPart) -> u64 {
    let n = part.positions.len();
    let pos_off = 0x80usize;
    let nrm_off = pos_off + n * 12;
    let uv_off = nrm_off + n * 12;
    let jnt_off = uv_off + n * 8;
    let vb_total = (jnt_off + n).next_multiple_of(16);

    let vb_phys_start = phys.len().next_multiple_of(16);
    phys.resize(vb_phys_start + vb_total, 0);
    for i in 0..n {
        let po = vb_phys_start + pos_off + i * 12;
        phys[po..po + 4].copy_from_slice(&part.positions[i][0].to_le_bytes());
        phys[po + 4..po + 8].copy_from_slice(&part.positions[i][1].to_le_bytes());
        phys[po + 8..po + 12].copy_from_slice(&part.positions[i][2].to_le_bytes());

        let no = vb_phys_start + nrm_off + i * 12;
        phys[no..no + 4].copy_from_slice(&part.normals[i][0].to_le_bytes());
        phys[no + 4..no + 8].copy_from_slice(&part.normals[i][1].to_le_bytes());
        phys[no + 8..no + 12].copy_from_slice(&part.normals[i][2].to_le_bytes());

        let uo = vb_phys_start + uv_off + i * 8;
        phys[uo..uo + 4].copy_from_slice(&part.uvs[i][0].to_le_bytes());
        phys[uo + 4..uo + 8].copy_from_slice(&part.uvs[i][1].to_le_bytes());

        phys[vb_phys_start + jnt_off + i] = part.bone;
    }

    // Build wrapping RAGE 9 meshlets (each cluster holds up to 40 triangles / <=120 refs).
    let total_tris = part.indices.len() / 3;
    let tris_per_cluster = 40usize;
    let mut clusters: Vec<(usize, usize)> = Vec::new();
    let mut packed_tris: Vec<u32> = Vec::with_capacity(total_tris);
    let mut remap: Vec<u16> = Vec::with_capacity(part.indices.len());

    let mut t_cursor = 0usize;
    while t_cursor < total_tris {
        let t_end = (t_cursor + tris_per_cluster).min(total_tris);
        let v_start = remap.len();
        let t_start = packed_tris.len();
        clusters.push((v_start, t_start));
        let mut local_map: Vec<u32> = Vec::new();
        for ti in t_cursor..t_end {
            let mut locals = [0u32; 3];
            for (k, slot) in locals.iter_mut().enumerate() {
                let gv = part.indices[ti * 3 + k];
                if let Some(pos) = local_map.iter().position(|&x| x == gv) {
                    *slot = pos as u32;
                } else {
                    *slot = local_map.len() as u32;
                    local_map.push(gv);
                    remap.push(gv as u16);
                }
            }
            packed_tris.push(locals[0] | (locals[1] << 7) | (locals[2] << 14));
        }
        t_cursor = t_end;
    }
    if clusters.is_empty() {
        clusters.push((0, 0));
    }

    let ib_phys_start = phys.len().next_multiple_of(16);
    let ib_size = 12 + clusters.len() * 16 + packed_tris.len() * 4 + remap.len() * 2;
    phys.resize(ib_phys_start + ib_size.next_multiple_of(16), 0);
    phys[ib_phys_start..ib_phys_start + 4]
        .copy_from_slice(&(0x8000_0000u32 | clusters.len() as u32).to_le_bytes());
    phys[ib_phys_start + 4..ib_phys_start + 8]
        .copy_from_slice(&(packed_tris.len() as u32).to_le_bytes());
    phys[ib_phys_start + 8..ib_phys_start + 12]
        .copy_from_slice(&(remap.len() as u32).to_le_bytes());
    for (ci, &(vs, ts)) in clusters.iter().enumerate() {
        let co = ib_phys_start + 12 + ci * 16;
        phys[co + 4..co + 6].copy_from_slice(&((vs & 0xFFFF) as u16).to_le_bytes());
        phys[co + 6..co + 8].copy_from_slice(&((ts & 0xFFFF) as u16).to_le_bytes());
    }
    let tri_base = ib_phys_start + 12 + clusters.len() * 16;
    for (i, &w) in packed_tris.iter().enumerate() {
        phys[tri_base + i * 4..tri_base + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let ref_base = tri_base + packed_tris.len() * 4;
    for (i, &rv) in remap.iter().enumerate() {
        phys[ref_base + i * 2..ref_base + i * 2 + 2].copy_from_slice(&rv.to_le_bytes());
    }

    // Virtual structs: geometry, vertex buffer, declaration (0x13C), index desc, index buffer.
    let g_off = virt.alloc(0xA0);
    let vb_off = virt.alloc(0x50);
    let decl_off = virt.alloc(0x140);
    let idesc_off = virt.alloc(0x20);
    let ib_off = virt.alloc(0x30);

    virt.write_u64(g_off + 0x08, VIRT_BASE + vb_off as u64);
    virt.write_u64(g_off + 0x40, VIRT_BASE + idesc_off as u64);
    virt.write_u64(g_off + 0x90, VIRT_BASE + decl_off as u64);

    virt.write_u32(vb_off + 0x08, n as u32);
    virt.write_u16(vb_off + 0x0C, 33);
    virt.write_u64(vb_off + 0x18, PHYS_BASE + vb_phys_start as u64);
    virt.write_u64(vb_off + 0x40, VIRT_BASE + decl_off as u64);

    // Stream offsets
    virt.write_u32(decl_off, pos_off as u32);
    virt.write_u32(decl_off + 4 * 4, nrm_off as u32);
    virt.write_u32(decl_off + 20 * 4, jnt_off as u32);
    virt.write_u32(decl_off + 28 * 4, uv_off as u32);
    // Stream element sizes (+0xD0)
    virt.bytes[decl_off + 0xD0] = 12; // position float3
    virt.bytes[decl_off + 0xD0 + 4] = 12; // normal float3
    virt.bytes[decl_off + 0xD0 + 20] = 1; // joint u8 (1 bone per vertex, implicit weight 255)
    virt.bytes[decl_off + 0xD0 + 28] = 8; // UV float2
                                          // Stream format codes (+0x104)
    virt.bytes[decl_off + 0x104] = 6; // float3
    virt.bytes[decl_off + 0x104 + 4] = 6; // float3
    virt.bytes[decl_off + 0x104 + 20] = 0x3E; // u8 rigid joint
    virt.bytes[decl_off + 0x104 + 28] = 0x10; // float2
    virt.write_u32(decl_off + 0x138, ((n as u32) << 10) | 1);

    // Index descriptor
    virt.write_u64(idesc_off, VIRT_BASE + ib_off as u64);
    virt.write_u16(idesc_off + 8, clusters.len() as u16);
    virt.write_u16(idesc_off + 10, (packed_tris.len() & 0xFFFF) as u16);
    let refs_word = (((packed_tris.len() >> 16) & 0xFF) as u32) | ((remap.len() as u32) << 8);
    virt.write_u32(idesc_off + 12, refs_word);

    // Index buffer
    virt.write_u32(ib_off + 0x08, ib_size as u32);
    virt.write_u16(ib_off + 0x0C, 1);
    virt.write_u64(ib_off + 0x18, PHYS_BASE + ib_phys_start as u64);

    VIRT_BASE + g_off as u64
}

fn write_lod_group(virt: &mut VirtArena, phys: &mut Vec<u8>, parts: &[MeshPart]) -> u64 {
    let lod_off = virt.alloc(0x20);
    let m_arr = virt.alloc(8);
    let m_off = virt.alloc(0x40);
    let g_arr = virt.alloc(parts.len() * 8);
    let s_map = virt.alloc((parts.len() * 2).max(2));

    virt.write_u64(lod_off, VIRT_BASE + m_arr as u64);
    virt.write_u16(lod_off + 8, 1);
    virt.write_u16(lod_off + 10, 1);
    virt.write_u64(m_arr, VIRT_BASE + m_off as u64);
    virt.write_u64(m_off + 0x08, VIRT_BASE + g_arr as u64);
    virt.write_u16(m_off + 0x10, parts.len() as u16);
    virt.write_u64(m_off + 0x20, VIRT_BASE + s_map as u64);
    virt.write_u16(m_off + 0x36, parts.len() as u16);

    for (i, p) in parts.iter().enumerate() {
        let gp = write_geometry(virt, phys, p);
        virt.write_u64(g_arr + i * 8, gp);
        virt.write_u16(s_map + i * 2, p.shader);
    }
    VIRT_BASE + lod_off as u64
}

fn vehicle_lod_parts(hi_variant: bool, lod1: bool) -> Vec<MeshPart> {
    let wheel_segs = if lod1 {
        6
    } else if hi_variant {
        16
    } else {
        10
    };

    let mut parts = Vec::new();

    // Bone 0: chassis
    let mut body = MeshPart::new(0, 0);
    body.add_box([0.0, 0.0, 0.48], [1.74, 4.18, 0.36]); // lower tub
    body.add_frustum_z(0.0, -1.65, 0.65, 0.66, 0.85, -1.18, 0.16, 1.16, 0.64); // cabin roof shell
    body.add_box([-0.79, 1.32, 0.56], [0.22, 1.06, 0.28]); // FL fender
    body.add_box([0.79, 1.32, 0.56], [0.22, 1.06, 0.28]); // FR fender
    body.add_box([-0.80, -1.32, 0.58], [0.24, 1.18, 0.32]); // RL quarter
    body.add_box([0.80, -1.32, 0.58], [0.24, 1.18, 0.32]); // RR quarter
    body.add_box([0.0, 2.08, 0.42], [1.78, 0.24, 0.34]); // front bumper
    body.add_box([0.0, -2.08, 0.46], [1.80, 0.24, 0.36]); // rear bumper
    if !lod1 {
        body.add_box([-0.84, 0.0, 0.28], [0.14, 1.80, 0.10]); // left side skirt
        body.add_box([0.84, 0.0, 0.28], [0.14, 1.80, 0.10]); // right side skirt
    }
    parts.push(body);

    // Cabin glass (shader 1)
    let mut glass = MeshPart::new(0, 1);
    glass.add_frustum_z(0.0, -1.24, 0.66, 0.72, 0.76, -0.96, 0.14, 1.10, 0.60);
    parts.push(glass);

    // Trim, splitter, diffuser, exhaust (shader 2)
    let mut trim = MeshPart::new(0, 2);
    trim.add_box([0.0, 2.18, 0.24], [1.84, 0.22, 0.06]); // front splitter
    trim.add_box([0.0, -2.14, 0.28], [1.66, 0.24, 0.14]); // rear diffuser
    if hi_variant && !lod1 {
        trim.add_cylinder_x([-0.46, -2.26, 0.30], 0.055, 0.14, 10);
        trim.add_cylinder_x([0.46, -2.26, 0.30], 0.055, 0.14, 10);
    }
    parts.push(trim);

    // Emissive lights (shader 4)
    if !lod1 {
        let mut lights = MeshPart::new(0, 4);
        lights.add_box([-0.62, 2.18, 0.56], [0.34, 0.08, 0.10]); // headlight L
        lights.add_box([0.62, 2.18, 0.56], [0.34, 0.08, 0.10]); // headlight R
        lights.add_box([0.0, -2.18, 0.62], [1.46, 0.06, 0.08]); // vice rear lightbar
        parts.push(lights);
    }

    // Bones 1..4: Wheels (fl, fr, rl, rr)
    let wheels = [
        (1u8, [-0.86f32, 1.32, 0.34], 0.34f32, 0.24f32),
        (2u8, [0.86, 1.32, 0.34], 0.34, 0.24),
        (3u8, [-0.88, -1.30, 0.35], 0.35, 0.27),
        (4u8, [0.88, -1.30, 0.35], 0.35, 0.27),
    ];
    for (bone, center, radius, width) in wheels {
        let mut tire = MeshPart::new(bone, 3);
        tire.add_cylinder_x(center, radius, width, wheel_segs);
        parts.push(tire);
        if !lod1 {
            let mut rim = MeshPart::new(bone, 2);
            rim.add_cylinder_x(center, radius * 0.62, width + 0.015, wheel_segs.min(12));
            parts.push(rim);
        }
    }

    // Bone 5: door_dside_f (left door, hinge at [-0.88, 0.52, 0.56])
    let mut door_l = MeshPart::new(5, 0);
    door_l.add_box([-0.87, -0.02, 0.56], [0.10, 1.08, 0.42]);
    if hi_variant && !lod1 {
        door_l.add_box([-0.99, 0.38, 0.78], [0.16, 0.12, 0.09]); // side mirror L
    }
    parts.push(door_l);

    // Bone 6: door_pside_f (right door, hinge at [0.88, 0.52, 0.56])
    let mut door_r = MeshPart::new(6, 0);
    door_r.add_box([0.87, -0.02, 0.56], [0.10, 1.08, 0.42]);
    if hi_variant && !lod1 {
        door_r.add_box([0.99, 0.38, 0.78], [0.16, 0.12, 0.09]); // side mirror R
    }
    parts.push(door_r);

    // Bone 7: bonnet (hood, hinge at [0.0, 0.68, 0.78])
    let mut hood = MeshPart::new(7, 0);
    hood.add_frustum_z(0.0, 0.68, 2.02, 0.62, 0.68, 0.68, 1.88, 0.76, 0.62);
    if hi_variant && !lod1 {
        hood.add_box([0.0, 1.32, 0.77], [0.46, 0.36, 0.04]); // hood vent louver
    }
    parts.push(hood);

    // Bone 8: boot (trunk lid, hinge at [0.0, -1.24, 0.80])
    let mut boot = MeshPart::new(8, 0);
    boot.add_box([0.0, -1.62, 0.76], [1.28, 0.78, 0.10]);
    parts.push(boot);

    // Bone 9: spoiler (child of boot, world pos [0.0, -1.90, 0.94])
    let mut spoiler = MeshPart::new(9, 2);
    spoiler.add_box([0.0, -1.92, 0.99], [1.74, 0.28, 0.05]);
    spoiler.add_box([-0.56, -1.88, 0.88], [0.06, 0.18, 0.20]);
    spoiler.add_box([0.56, -1.88, 0.88], [0.06, 0.18, 0.20]);
    parts.push(spoiler);

    // Bone 10: extra_1 (removable roof scoop)
    let mut extra = MeshPart::new(10, 2);
    extra.add_box([0.0, -0.10, 1.22], [0.34, 0.56, 0.12]);
    parts.push(extra);

    parts
}

/// Build a clean-room synthetic articulated RAGE 9 Z-up vehicle `.zft` resource.
/// Includes 11 bones (`chassis`, 4 wheels, 2 doors, `bonnet`, `boot`, `spoiler`, `extra_1`),
/// 5 shaders referencing `vice_gt_body` / `vice_gt_normal` / `vice_gt_rough` / `vehshare_tire`,
/// LOD0 + LOD1, and fragment group descriptors.
pub fn build_synthetic_vehicle_zft(name: &str, hi_variant: bool) -> (Vec<u8>, Vec<u8>) {
    let bones: [BoneSpec<'_>; 11] = [
        BoneSpec {
            name: "chassis",
            parent: -1,
            local_pos: [0.0, 0.0, 0.0],
            world_pos: [0.0, 0.0, 0.0],
        },
        BoneSpec {
            name: "wheel_lf",
            parent: 0,
            local_pos: [-0.86, 1.32, 0.34],
            world_pos: [-0.86, 1.32, 0.34],
        },
        BoneSpec {
            name: "wheel_rf",
            parent: 0,
            local_pos: [0.86, 1.32, 0.34],
            world_pos: [0.86, 1.32, 0.34],
        },
        BoneSpec {
            name: "wheel_lr",
            parent: 0,
            local_pos: [-0.88, -1.30, 0.35],
            world_pos: [-0.88, -1.30, 0.35],
        },
        BoneSpec {
            name: "wheel_rr",
            parent: 0,
            local_pos: [0.88, -1.30, 0.35],
            world_pos: [0.88, -1.30, 0.35],
        },
        BoneSpec {
            name: "door_dside_f",
            parent: 0,
            local_pos: [-0.88, 0.52, 0.56],
            world_pos: [-0.88, 0.52, 0.56],
        },
        BoneSpec {
            name: "door_pside_f",
            parent: 0,
            local_pos: [0.88, 0.52, 0.56],
            world_pos: [0.88, 0.52, 0.56],
        },
        BoneSpec {
            name: "bonnet",
            parent: 0,
            local_pos: [0.0, 0.68, 0.78],
            world_pos: [0.0, 0.68, 0.78],
        },
        BoneSpec {
            name: "boot",
            parent: 0,
            local_pos: [0.0, -1.24, 0.80],
            world_pos: [0.0, -1.24, 0.80],
        },
        BoneSpec {
            name: "spoiler",
            parent: 8,
            local_pos: [0.0, -0.66, 0.14],
            world_pos: [0.0, -1.90, 0.94],
        },
        BoneSpec {
            name: "extra_1",
            parent: 0,
            local_pos: [0.0, -0.10, 1.18],
            world_pos: [0.0, -0.10, 1.18],
        },
    ];

    let shaders = [
        ShaderSpec {
            hash: SHADER_VEHICLE_PAINT,
            params: &[
                (PARAM_DIFFUSE_TEX, "vice_gt_body"),
                (PARAM_BUMP_TEX, "vice_gt_normal"),
                (PARAM_SPEC_TEX, "vice_gt_rough"),
            ],
        },
        ShaderSpec {
            hash: SHADER_VEHICLE_GLASS,
            params: &[],
        },
        ShaderSpec {
            hash: joaat(b"vehicle_trim"),
            params: &[],
        },
        ShaderSpec {
            hash: joaat(b"vehicle_tire"),
            params: &[(PARAM_DIFFUSE_TEX, "vehshare_tire")],
        },
        ShaderSpec {
            hash: joaat(b"vehicle_emissive"),
            params: &[],
        },
    ];

    let mut virt = VirtArena::new(0x100);
    let mut phys = Vec::new();

    let drawable_off = virt.alloc(0x110);
    let groups_off = virt.alloc(bones.len() * 0x70);
    let sg_ptr = write_shader_group(&mut virt, &shaders);
    let sk_ptr = write_skeleton(&mut virt, &bones);
    let name_ptr = virt.write_cstr(name);

    let lod0_parts = vehicle_lod_parts(hi_variant, false);
    let lod1_parts = vehicle_lod_parts(false, true);
    let lod0_ptr = write_lod_group(&mut virt, &mut phys, &lod0_parts);
    let lod1_ptr = write_lod_group(&mut virt, &mut phys, &lod1_parts);

    // Fragment root header
    virt.write_u64(0x18, VIRT_BASE + drawable_off as u64);
    virt.write_u64(0x20, VIRT_BASE + groups_off as u64);
    virt.write_u16(0x30, 1); // 1 drawable
    virt.write_i16(0x34, bones.len() as i16); // groups
    virt.write_u16(0x36, 0); // parts

    // Drawable header
    virt.write_u64(drawable_off + 0x10, sg_ptr);
    virt.write_u64(drawable_off + 0x18, sk_ptr);
    virt.write_f32(drawable_off + 0x28, 0.6); // sphere center Z
    virt.write_f32(drawable_off + 0x2C, 2.5); // radius
    virt.write_f32(drawable_off + 0x30, -1.05);
    virt.write_f32(drawable_off + 0x34, -2.28);
    virt.write_f32(drawable_off + 0x38, 0.0);
    virt.write_f32(drawable_off + 0x40, 1.05);
    virt.write_f32(drawable_off + 0x44, 2.28);
    virt.write_f32(drawable_off + 0x48, 1.28);
    virt.write_u64(drawable_off + 0x50, lod0_ptr);
    virt.write_u64(drawable_off + 0x58, lod1_ptr);
    virt.write_u64(drawable_off + 0xA8, name_ptr);
    virt.write_u64(drawable_off + 0xC0, name_ptr);

    // Fragment groups linked to bones
    for (i, b) in bones.iter().enumerate() {
        let g = groups_off + i * 0x70;
        virt.write_u32(g + 8, joaat(b.name.as_bytes()));
        virt.write_i16(g + 0x10, i as i16);
        virt.write_i16(g + 0x16, b.parent);
    }

    (virt.bytes, phys)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntheticWheelStyle {
    Sport5Spoke,
    DeepDishRetro,
}

/// Build a synthetic RAGE 9 Z-up wheel/rim `.zdr` centered at origin (`radius = 0.34`, `width = 0.24`).
pub fn build_synthetic_wheel_zdr(name: &str, style: SyntheticWheelStyle) -> (Vec<u8>, Vec<u8>) {
    let shaders = [
        ShaderSpec {
            hash: joaat(b"vehicle_tire"),
            params: &[(PARAM_DIFFUSE_TEX, "vehshare_tire")],
        },
        ShaderSpec {
            hash: joaat(b"vehicle_trim"),
            params: &[],
        },
    ];

    let mut tire = MeshPart::new(0, 0);
    tire.add_cylinder_x([0.0, 0.0, 0.0], 0.34, 0.24, 16);

    let mut rim = MeshPart::new(0, 1);
    match style {
        SyntheticWheelStyle::Sport5Spoke => {
            rim.add_cylinder_x([0.0, 0.0, 0.0], 0.22, 0.25, 16);
            // 5 radiating proud spokes on both faces
            for s in 0..5 {
                let a = (s as f32 / 5.0) * std::f32::consts::TAU;
                let (sn, cs) = a.sin_cos();
                rim.add_box([0.132, cs * 0.12, sn * 0.12], [0.024, 0.06, 0.18]);
                rim.add_box([-0.132, cs * 0.12, sn * 0.12], [0.024, 0.06, 0.18]);
            }
        }
        SyntheticWheelStyle::DeepDishRetro => {
            rim.add_cylinder_x([0.0, 0.0, 0.0], 0.24, 0.26, 20);
            rim.add_cylinder_x([0.115, 0.0, 0.0], 0.09, 0.05, 12);
            rim.add_cylinder_x([-0.115, 0.0, 0.0], 0.09, 0.05, 12);
            for s in 0..8 {
                let a = (s as f32 / 8.0) * std::f32::consts::TAU;
                let (sn, cs) = a.sin_cos();
                rim.add_box([0.128, cs * 0.14, sn * 0.14], [0.02, 0.04, 0.08]);
                rim.add_box([-0.128, cs * 0.14, sn * 0.14], [0.02, 0.04, 0.08]);
            }
        }
    }

    let mut virt = VirtArena::new(0x100);
    let mut phys = Vec::new();
    let sg_ptr = write_shader_group(&mut virt, &shaders);
    let name_ptr = virt.write_cstr(name);
    let lod0_ptr = write_lod_group(&mut virt, &mut phys, &[tire, rim]);

    // Drawable root at offset 0x00 (matches decode_drawable_or_dict(..., false)).
    virt.write_u64(0x10, sg_ptr);
    virt.write_f32(0x2C, 0.42);
    virt.write_f32(0x30, -0.14);
    virt.write_f32(0x34, -0.34);
    virt.write_f32(0x38, -0.34);
    virt.write_f32(0x40, 0.14);
    virt.write_f32(0x44, 0.34);
    virt.write_f32(0x48, 0.34);
    virt.write_u64(0x50, lod0_ptr);
    virt.write_u64(0xA8, name_ptr);

    (virt.bytes, phys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_vehicle_zft_decodes_skeleton_shaders_lods_and_hi_delta() {
        let (bv, bp) = build_synthetic_vehicle_zft("vice_gt", false);
        let mut base = Vec::with_capacity(bv.len() + bp.len());
        base.extend_from_slice(&bv);
        base.extend_from_slice(&bp);
        let frag = decode_fragment(&base, bv.len()).unwrap();
        assert_eq!(frag.name, "vice_gt");
        assert_eq!(frag.drawables.len(), 1);
        let d = &frag.drawables[0];
        assert_eq!(d.bones.len(), 11);
        assert_eq!(d.bones[9].name, "spoiler");
        assert_eq!(d.bones[9].parent, Some(8));
        assert_eq!(d.shaders.len(), 5);
        assert_eq!(d.shaders[0].diffuse_name.as_deref(), Some("vice_gt_body"));
        assert_eq!(d.lods.len(), 2);
        assert_eq!(frag.groups.len(), 11);

        let base_tris: usize = d.lods[0]
            .geometries
            .iter()
            .map(|g| g.indices.len() / 3)
            .sum();
        let lod1_tris: usize = d.lods[1]
            .geometries
            .iter()
            .map(|g| g.indices.len() / 3)
            .sum();
        assert!(
            base_tris > lod1_tris,
            "LOD0 ({base_tris}) must exceed LOD1 ({lod1_tris})"
        );

        let (hv, hp) = build_synthetic_vehicle_zft("vice_gt_hi", true);
        let mut hi = Vec::with_capacity(hv.len() + hp.len());
        hi.extend_from_slice(&hv);
        hi.extend_from_slice(&hp);
        let hi_frag = decode_fragment(&hi, hv.len()).unwrap();
        let hi_tris: usize = hi_frag.drawables[0].lods[0]
            .geometries
            .iter()
            .map(|g| g.indices.len() / 3)
            .sum();
        assert!(
            hi_tris > base_tris,
            "_hi ({hi_tris}) must exceed base ({base_tris})"
        );
    }

    #[test]
    fn rejects_corrupt_fragment_counts_without_oom() {
        let (mut virt, phys) = build_synthetic_vehicle_zft("corrupt_car", false);
        virt[0x30..0x32].copy_from_slice(&0xFFFFu16.to_le_bytes());
        let mut buf = Vec::with_capacity(virt.len() + phys.len());
        buf.extend_from_slice(&virt);
        buf.extend_from_slice(&phys);
        assert!(decode_fragment(&buf, virt.len()).is_err());

        let (mut virt2, phys2) = build_synthetic_vehicle_zft("corrupt_car2", false);
        virt2[0x36..0x38].copy_from_slice(&0xFFFFu16.to_le_bytes());
        let mut buf2 = Vec::with_capacity(virt2.len() + phys2.len());
        buf2.extend_from_slice(&virt2);
        buf2.extend_from_slice(&phys2);
        assert!(decode_fragment(&buf2, virt2.len()).is_err());
    }

    #[test]
    fn synthetic_wheel_zdr_decodes() {
        let (wv, wp) = build_synthetic_wheel_zdr("wheel_sport", SyntheticWheelStyle::Sport5Spoke);
        let mut buf = Vec::with_capacity(wv.len() + wp.len());
        buf.extend_from_slice(&wv);
        buf.extend_from_slice(&wp);
        let mesh = crate::model::drawable::decode_drawable_or_dict(&buf, wv.len(), false).unwrap();
        assert_eq!(mesh.drawables.len(), 1);
        assert_eq!(mesh.drawables[0].shaders.len(), 2);
        assert_eq!(mesh.drawables[0].geometries.len(), 2);
    }
}
