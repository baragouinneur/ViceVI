//! Clean-room, strictly read-only RAGE 9 collision bounds decoder (`.zbn` type 6, `.zbd` type 7).
//!
//! Strictly verified-only:
//! - Verified `phBound` header fields (`+0x10` type byte, `+0x14` radius, `+0x20`/`+0x30` box corners,
//!   `+0x40` centroid), retail RAGE 9 `0x06` / classic `0x0A` composite child tables (`+0x70` bounds,
//!   `+0x78`/`+0x80` transforms, `+0x88` child AABBs, `+0x98` count), and `pgDictionary<phBound>`
//!   (`.zbd` `+0x30`/`+0x38`).
//! - Primitive shapes (Sphere, Capsule, Box, Disc, Cylinder) and strict validated `phBoundPolyhedron`
//!   geometry/BVH decoding.
//! - Whenever an undocumented retail RAGE 9 body sub-layout fails strict validation, degrades cleanly
//!   to the verified header AABB (`CollisionShapeKind::AabbFallback`) without guessing bytes.

use crate::model::drawable::{rd16, rd32, rd64, rdf32, voff, voff_opt};
use crate::model::glb::{
    encode_scene_glb, GlbMaterial, GlbNodeData, GlbPrimitiveData, GlbSceneInput, ModelSummary,
};
use crate::{AssetError, AssetResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_DEPTH: usize = 4;
const MAX_BOUNDS: usize = 4096;
const MAX_COLLISION_VERTS: usize = 500_000;
const MAX_COLLISION_POLYS: usize = 500_000;
const MAX_WIREFRAME_SEGMENTS: usize = 120_000;
const MAX_COORD_ABS: f32 = 1.0e6;
const RING_SEGMENTS: usize = 16;

// RGB wire colors: Cyan (box/AABB), Emerald (geometry/BVH), Amber (sphere/capsule/cylinder/disc).
const COLOR_CYAN: [f32; 3] = [0.133, 0.827, 0.933];
const COLOR_EMERALD: [f32; 3] = [0.188, 0.820, 0.345];
const COLOR_AMBER: [f32; 3] = [1.0, 0.839, 0.039];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollisionShapeKind {
    Sphere,
    Capsule,
    Box,
    Geometry,
    Bvh,
    Composite,
    Disc,
    Cylinder,
    AabbFallback,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollisionShapeSummary {
    pub index: usize,
    pub kind: CollisionShapeKind,
    pub raw_type: u8,
    pub aabb_min: [f32; 3],
    pub aabb_max: [f32; 3],
    pub radius: f32,
    pub vertex_count: usize,
    pub edge_count: usize,
    pub child_count: usize,
    pub is_aabb_fallback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollisionOverlayData {
    pub source_name: String,
    pub bound_count: usize,
    pub shape_count: usize,
    pub vertex_count: usize,
    pub edge_count: usize,
    pub aabb_min: [f32; 3],
    pub aabb_max: [f32; 3],
    pub is_z_up: bool,
    pub shapes: Vec<CollisionShapeSummary>,
    /// Flat endpoint triples `[x0, y0, z0, x1, y1, z1, ...]` converted to glTF Y-up when `is_z_up`.
    pub wireframe_segments: Vec<f32>,
    /// Per-endpoint RGB colors matching `wireframe_segments` length.
    #[serde(default)]
    pub wireframe_colors: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct DecodedCollision {
    pub overlay: CollisionOverlayData,
    pub mesh_positions: Vec<[f32; 3]>,
    pub mesh_normals: Vec<[f32; 3]>,
    pub mesh_indices: Vec<u32>,
}

type Mat4 = [f32; 16];

fn mat_identity() -> Mat4 {
    [
        1.0, 0.0, 0.0, 0.0, // col 0
        0.0, 1.0, 0.0, 0.0, // col 1
        0.0, 0.0, 1.0, 0.0, // col 2
        0.0, 0.0, 0.0, 1.0, // col 3
    ]
}

fn mat_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            out[col * 4 + row] = a[row] * b[col * 4]
                + a[4 + row] * b[col * 4 + 1]
                + a[8 + row] * b[col * 4 + 2]
                + a[12 + row] * b[col * 4 + 3];
        }
    }
    out
}

fn mat_transform_point(m: &Mat4, p: [f32; 3]) -> [f32; 3] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

fn is_valid_f32(v: f32) -> bool {
    v.is_finite() && v.abs() <= MAX_COORD_ABS
}

fn is_valid_vec3(v: [f32; 3]) -> bool {
    is_valid_f32(v[0]) && is_valid_f32(v[1]) && is_valid_f32(v[2])
}

fn read_vec3(virt: &[u8], off: usize) -> Option<[f32; 3]> {
    let v = [
        rdf32(virt, off).ok()?,
        rdf32(virt, off + 4).ok()?,
        rdf32(virt, off + 8).ok()?,
    ];
    is_valid_vec3(v).then_some(v)
}

fn read_mat34v(virt: &[u8], off: usize) -> Option<Mat4> {
    if off.checked_add(64).is_none_or(|e| e > virt.len()) {
        return None;
    }
    let mut m = mat_identity();
    for col in 0..4 {
        let base = off + col * 16;
        let x = rdf32(virt, base).ok()?;
        let y = rdf32(virt, base + 4).ok()?;
        let z = rdf32(virt, base + 8).ok()?;
        if !is_valid_vec3([x, y, z]) {
            return None;
        }
        m[col * 4] = x;
        m[col * 4 + 1] = y;
        m[col * 4 + 2] = z;
    }
    // Reject degenerate zero basis matrices.
    let len0 = (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt();
    let len1 = (m[4] * m[4] + m[5] * m[5] + m[6] * m[6]).sqrt();
    let len2 = (m[8] * m[8] + m[9] * m[9] + m[10] * m[10]).sqrt();
    if len0 < 1e-4 || len1 < 1e-4 || len2 < 1e-4 {
        return None;
    }
    Some(m)
}

fn vec3_min(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])]
}

fn vec3_max(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])]
}

fn to_yup(p: [f32; 3], z_up: bool) -> [f32; 3] {
    if z_up {
        [p[0], p[2], -p[1]]
    } else {
        p
    }
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-6 && l.is_finite() {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn tri_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    normalize3([
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ])
}

struct CollisionBuilder {
    z_up: bool,
    shapes: Vec<CollisionShapeSummary>,
    wireframe_segments: Vec<f32>,
    wireframe_colors: Vec<f32>,
    mesh_positions: Vec<[f32; 3]>,
    mesh_normals: Vec<[f32; 3]>,
    mesh_indices: Vec<u32>,
    total_verts: usize,
    total_edges: usize,
    global_min: [f32; 3],
    global_max: [f32; 3],
}

impl CollisionBuilder {
    fn new(z_up: bool) -> Self {
        Self {
            z_up,
            shapes: Vec::new(),
            wireframe_segments: Vec::new(),
            wireframe_colors: Vec::new(),
            mesh_positions: Vec::new(),
            mesh_normals: Vec::new(),
            mesh_indices: Vec::new(),
            total_verts: 0,
            total_edges: 0,
            global_min: [f32::INFINITY; 3],
            global_max: [f32::NEG_INFINITY; 3],
        }
    }

    fn expand_bounds(&mut self, p: [f32; 3]) {
        self.global_min = vec3_min(self.global_min, p);
        self.global_max = vec3_max(self.global_max, p);
    }

    fn push_segment(&mut self, a: [f32; 3], b: [f32; 3], color: [f32; 3]) -> bool {
        if self.wireframe_segments.len() / 6 >= MAX_WIREFRAME_SEGMENTS {
            return false;
        }
        if !is_valid_vec3(a) || !is_valid_vec3(b) {
            return false;
        }
        self.expand_bounds(a);
        self.expand_bounds(b);
        let ay = to_yup(a, self.z_up);
        let by = to_yup(b, self.z_up);
        self.wireframe_segments.extend_from_slice(&ay);
        self.wireframe_segments.extend_from_slice(&by);
        self.wireframe_colors.extend_from_slice(&color);
        self.wireframe_colors.extend_from_slice(&color);
        self.total_edges += 1;
        true
    }

    fn push_tri(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3]) {
        if self.mesh_positions.len() + 3 > MAX_COLLISION_VERTS {
            return;
        }
        let n = tri_normal(a, b, c);
        let base = self.mesh_positions.len() as u32;
        self.mesh_positions.push(a);
        self.mesh_positions.push(b);
        self.mesh_positions.push(c);
        self.mesh_normals.push(n);
        self.mesh_normals.push(n);
        self.mesh_normals.push(n);
        self.mesh_indices
            .extend_from_slice(&[base, base + 1, base + 2]);
    }

    fn push_quad(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) {
        self.push_tri(a, b, c);
        self.push_tri(a, c, d);
    }

    fn emit_box(
        &mut self,
        bmin: [f32; 3],
        bmax: [f32; 3],
        mat: &Mat4,
        color: [f32; 3],
    ) -> (usize, usize, [f32; 3], [f32; 3]) {
        let corners_local = [
            [bmin[0], bmin[1], bmin[2]],
            [bmax[0], bmin[1], bmin[2]],
            [bmax[0], bmax[1], bmin[2]],
            [bmin[0], bmax[1], bmin[2]],
            [bmin[0], bmin[1], bmax[2]],
            [bmax[0], bmin[1], bmax[2]],
            [bmax[0], bmax[1], bmax[2]],
            [bmin[0], bmax[1], bmax[2]],
        ];
        let c: [[f32; 3]; 8] = corners_local.map(|p| mat_transform_point(mat, p));
        let mut wmin = [f32::INFINITY; 3];
        let mut wmax = [f32::NEG_INFINITY; 3];
        for p in c {
            wmin = vec3_min(wmin, p);
            wmax = vec3_max(wmax, p);
        }
        let edges = [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];
        let mut emitted = 0usize;
        for (i, j) in edges {
            if self.push_segment(c[i], c[j], color) {
                emitted += 1;
            }
        }
        // Outward-facing box triangles for standalone GLB export
        self.push_quad(c[4], c[5], c[6], c[7]); // +Z
        self.push_quad(c[3], c[2], c[1], c[0]); // -Z
        self.push_quad(c[2], c[3], c[7], c[6]); // +Y
        self.push_quad(c[0], c[1], c[5], c[4]); // -Y
        self.push_quad(c[1], c[2], c[6], c[5]); // +X
        self.push_quad(c[3], c[0], c[4], c[7]); // -X
        self.total_verts += 8;
        (8, emitted, wmin, wmax)
    }

    fn emit_sphere(
        &mut self,
        center: [f32; 3],
        radius: f32,
        mat: &Mat4,
        color: [f32; 3],
    ) -> (usize, usize, [f32; 3], [f32; 3]) {
        let r = if radius.is_finite() && radius > 1e-4 {
            radius
        } else {
            0.25
        };
        let mut emitted = 0usize;
        let tau = std::f32::consts::TAU;
        // 3 orthogonal rings (XY, XZ, YZ)
        for plane in 0..3 {
            for i in 0..RING_SEGMENTS {
                let a0 = (i as f32 / RING_SEGMENTS as f32) * tau;
                let a1 = ((i + 1) as f32 / RING_SEGMENTS as f32) * tau;
                let (s0, c0) = a0.sin_cos();
                let (s1, c1) = a1.sin_cos();
                let (p0, p1) = match plane {
                    0 => (
                        [center[0] + r * c0, center[1] + r * s0, center[2]],
                        [center[0] + r * c1, center[1] + r * s1, center[2]],
                    ),
                    1 => (
                        [center[0] + r * c0, center[1], center[2] + r * s0],
                        [center[0] + r * c1, center[1], center[2] + r * s1],
                    ),
                    _ => (
                        [center[0], center[1] + r * c0, center[2] + r * s0],
                        [center[0], center[1] + r * c1, center[2] + r * s1],
                    ),
                };
                if self.push_segment(
                    mat_transform_point(mat, p0),
                    mat_transform_point(mat, p1),
                    color,
                ) {
                    emitted += 1;
                }
            }
        }
        // Compact UV-sphere mesh for standalone GLB export
        let lat_n = 8usize;
        let lon_n = 12usize;
        let mut verts = 0usize;
        for lat in 0..lat_n {
            let t0 = (lat as f32 / lat_n as f32) * std::f32::consts::PI;
            let t1 = ((lat + 1) as f32 / lat_n as f32) * std::f32::consts::PI;
            for lon in 0..lon_n {
                let p0 = (lon as f32 / lon_n as f32) * tau;
                let p1 = ((lon + 1) as f32 / lon_n as f32) * tau;
                let pt = |th: f32, ph: f32| {
                    mat_transform_point(
                        mat,
                        [
                            center[0] + r * th.sin() * ph.cos(),
                            center[1] + r * th.sin() * ph.sin(),
                            center[2] + r * th.cos(),
                        ],
                    )
                };
                self.push_quad(pt(t0, p0), pt(t1, p0), pt(t1, p1), pt(t0, p1));
                verts += 4;
            }
        }
        let wc = mat_transform_point(mat, center);
        let wmin = [wc[0] - r, wc[1] - r, wc[2] - r];
        let wmax = [wc[0] + r, wc[1] + r, wc[2] + r];
        self.total_verts += RING_SEGMENTS * 3;
        (verts.min(RING_SEGMENTS * 3), emitted, wmin, wmax)
    }

    fn emit_cylinder_or_capsule(
        &mut self,
        bmin: [f32; 3],
        bmax: [f32; 3],
        radius: f32,
        is_capsule: bool,
        mat: &Mat4,
        color: [f32; 3],
    ) -> (usize, usize, [f32; 3], [f32; 3]) {
        let size = [
            (bmax[0] - bmin[0]).abs(),
            (bmax[1] - bmin[1]).abs(),
            (bmax[2] - bmin[2]).abs(),
        ];
        let center = [
            (bmin[0] + bmax[0]) * 0.5,
            (bmin[1] + bmax[1]) * 0.5,
            (bmin[2] + bmax[2]) * 0.5,
        ];
        // Pick dominant axis (0=X, 1=Y, 2=Z).
        let axis = if size[0] >= size[1] && size[0] >= size[2] {
            0
        } else if size[1] >= size[2] {
            1
        } else {
            2
        };
        let half_ext = size[axis] * 0.5;
        let minor_r = match axis {
            0 => size[1].min(size[2]) * 0.5,
            1 => size[0].min(size[2]) * 0.5,
            _ => size[0].min(size[1]) * 0.5,
        };
        let r = if radius.is_finite() && radius > 1e-4 && radius <= half_ext * 2.0 + 0.05 {
            radius
        } else {
            minor_r.max(0.05)
        };
        let shaft_half = if is_capsule {
            (half_ext - r).max(0.0)
        } else {
            half_ext.max(0.02)
        };

        let make_pt = |axial: f32, u: f32, v: f32| match axis {
            0 => mat_transform_point(mat, [center[0] + axial, center[1] + u, center[2] + v]),
            1 => mat_transform_point(mat, [center[0] + u, center[1] + axial, center[2] + v]),
            _ => mat_transform_point(mat, [center[0] + u, center[1] + v, center[2] + axial]),
        };

        let tau = std::f32::consts::TAU;
        let mut emitted = 0usize;
        let mut wmin = [f32::INFINITY; 3];
        let mut wmax = [f32::NEG_INFINITY; 3];
        for i in 0..RING_SEGMENTS {
            let a0 = (i as f32 / RING_SEGMENTS as f32) * tau;
            let a1 = ((i + 1) as f32 / RING_SEGMENTS as f32) * tau;
            let (s0, c0) = a0.sin_cos();
            let (s1, c1) = a1.sin_cos();
            let t0 = make_pt(shaft_half, r * c0, r * s0);
            let t1 = make_pt(shaft_half, r * c1, r * s1);
            let d0 = make_pt(-shaft_half, r * c0, r * s0);
            let d1 = make_pt(-shaft_half, r * c1, r * s1);
            for p in [t0, t1, d0, d1] {
                wmin = vec3_min(wmin, p);
                wmax = vec3_max(wmax, p);
            }
            if self.push_segment(t0, t1, color) {
                emitted += 1;
            }
            if self.push_segment(d0, d1, color) {
                emitted += 1;
            }
            if i % (RING_SEGMENTS / 4) == 0 && self.push_segment(d0, t0, color) {
                emitted += 1;
            }
            // Side wall + caps
            self.push_quad(d0, d1, t1, t0);
            let top_c = make_pt(shaft_half, 0.0, 0.0);
            let bot_c = make_pt(-shaft_half, 0.0, 0.0);
            self.push_tri(top_c, t0, t1);
            self.push_tri(bot_c, d1, d0);
        }

        if is_capsule {
            // Two orthogonal hemisphere arcs at each end cap
            let half_pi = std::f32::consts::FRAC_PI_2;
            let arc_n = 8usize;
            for sign in [-1.0f32, 1.0f32] {
                for ortho in 0..2 {
                    for i in 0..arc_n {
                        let a0 = -half_pi + (i as f32 / arc_n as f32) * std::f32::consts::PI;
                        let a1 = -half_pi + ((i + 1) as f32 / arc_n as f32) * std::f32::consts::PI;
                        let pt_arc = |ang: f32| {
                            let axial = sign * (shaft_half + r * ang.cos());
                            let rad = r * ang.sin();
                            if ortho == 0 {
                                make_pt(axial, rad, 0.0)
                            } else {
                                make_pt(axial, 0.0, rad)
                            }
                        };
                        let p0 = pt_arc(a0);
                        let p1 = pt_arc(a1);
                        wmin = vec3_min(wmin, p0);
                        wmax = vec3_max(wmax, p0);
                        wmin = vec3_min(wmin, p1);
                        wmax = vec3_max(wmax, p1);
                        if self.push_segment(p0, p1, color) {
                            emitted += 1;
                        }
                    }
                }
            }
        }

        self.total_verts += RING_SEGMENTS * 2;
        (RING_SEGMENTS * 2, emitted, wmin, wmax)
    }

    #[allow(clippy::too_many_arguments)]
    fn push_shape(
        &mut self,
        kind: CollisionShapeKind,
        raw_type: u8,
        aabb_min: [f32; 3],
        aabb_max: [f32; 3],
        radius: f32,
        vertex_count: usize,
        edge_count: usize,
        child_count: usize,
        is_aabb_fallback: bool,
    ) {
        let index = self.shapes.len();
        self.shapes.push(CollisionShapeSummary {
            index,
            kind,
            raw_type,
            aabb_min: if aabb_min[0].is_finite() {
                aabb_min
            } else {
                [0.0; 3]
            },
            aabb_max: if aabb_max[0].is_finite() {
                aabb_max
            } else {
                [0.0; 3]
            },
            radius: if radius.is_finite() { radius } else { 0.0 },
            vertex_count,
            edge_count,
            child_count,
            is_aabb_fallback,
        });
    }
}

fn try_decode_polyhedron(
    virt: &[u8],
    off: usize,
    raw_type: u8,
    mat: &Mat4,
    builder: &mut CollisionBuilder,
) -> Option<(usize, usize, [f32; 3], [f32; 3])> {
    if off.checked_add(0xF0).is_none_or(|e| e > virt.len()) {
        return None;
    }
    let polys_ptr = rd64(virt, off + 0x90).ok()?;
    let verts_ptr = rd64(virt, off + 0xA0).ok()?;
    let quantum = read_vec3(virt, off + 0xB0)?;
    let vert_offset = read_vec3(virt, off + 0xC0)?;
    let num_verts = rd32(virt, off + 0xD4).ok()? as usize;
    let num_polys = rd32(virt, off + 0xEC).ok()? as usize;

    if num_verts == 0
        || num_verts > MAX_COLLISION_VERTS
        || num_polys == 0
        || num_polys > MAX_COLLISION_POLYS
    {
        return None;
    }
    if quantum[0].abs() < 1e-8 || quantum[1].abs() < 1e-8 || quantum[2].abs() < 1e-8 {
        return None;
    }
    let verts_off = voff_opt(verts_ptr, virt.len())?;
    let polys_off = voff_opt(polys_ptr, virt.len())?;
    let verts_bytes = num_verts.checked_mul(6)?;
    let polys_bytes = num_polys.checked_mul(16)?;
    if verts_off.checked_add(verts_bytes)? > virt.len()
        || polys_off.checked_add(polys_bytes)? > virt.len()
    {
        return None;
    }

    let mut world_verts = Vec::with_capacity(num_verts);
    let mut wmin = [f32::INFINITY; 3];
    let mut wmax = [f32::NEG_INFINITY; 3];
    for i in 0..num_verts {
        let vo = verts_off + i * 6;
        let qx = rd16(virt, vo).ok()? as i16 as f32;
        let qy = rd16(virt, vo + 2).ok()? as i16 as f32;
        let qz = rd16(virt, vo + 4).ok()? as i16 as f32;
        let local = [
            qx * quantum[0] + vert_offset[0],
            qy * quantum[1] + vert_offset[1],
            qz * quantum[2] + vert_offset[2],
        ];
        if !is_valid_vec3(local) {
            return None;
        }
        let wp = mat_transform_point(mat, local);
        if !is_valid_vec3(wp) {
            return None;
        }
        wmin = vec3_min(wmin, wp);
        wmax = vec3_max(wmax, wp);
        world_verts.push(wp);
    }

    let mut edge_set: HashSet<(usize, usize)> = HashSet::new();
    let mut tris: Vec<(usize, usize, usize)> = Vec::new();
    let mut prim_edges = 0usize;

    for i in 0..num_polys {
        let po = polys_off + i * 16;
        let ptype = virt[po] & 0x07;
        match ptype {
            0 => {
                // Triangle polygon
                let v0 = (rd16(virt, po + 4).ok()? & 0x7FFF) as usize;
                let v1 = (rd16(virt, po + 6).ok()? & 0x7FFF) as usize;
                let v2 = (rd16(virt, po + 8).ok()? & 0x7FFF) as usize;
                if v0 >= num_verts || v1 >= num_verts || v2 >= num_verts {
                    return None;
                }
                tris.push((v0, v1, v2));
                for (a, b) in [(v0, v1), (v1, v2), (v2, v0)] {
                    let key = if a < b { (a, b) } else { (b, a) };
                    edge_set.insert(key);
                }
            }
            1 => {
                // Embedded sphere primitive
                let center_i = rd16(virt, po + 4).ok()? as usize;
                let r = rdf32(virt, po + 8).ok().unwrap_or(0.25);
                if center_i >= num_verts || !r.is_finite() || r < 0.0 || r > MAX_COORD_ABS {
                    return None;
                }
                let (_, e, _, _) =
                    builder.emit_sphere(world_verts[center_i], r, &mat_identity(), COLOR_AMBER);
                prim_edges += e;
            }
            2 | 4 => {
                // Embedded capsule / cylinder primitive
                let v0 = rd16(virt, po + 4).ok()? as usize;
                let v1 = rd16(virt, po + 6).ok()? as usize;
                let r = rdf32(virt, po + 8).ok().unwrap_or(0.15);
                if v0 >= num_verts || v1 >= num_verts || !r.is_finite() {
                    return None;
                }
                let pmin = vec3_min(world_verts[v0], world_verts[v1]);
                let pmax = vec3_max(world_verts[v0], world_verts[v1]);
                let (_, e, _, _) = builder.emit_cylinder_or_capsule(
                    pmin,
                    pmax,
                    r,
                    ptype == 2,
                    &mat_identity(),
                    COLOR_AMBER,
                );
                prim_edges += e;
            }
            3 => {
                // Embedded box primitive (4 vertex corners)
                let v0 = rd16(virt, po + 4).ok()? as usize;
                let v1 = rd16(virt, po + 6).ok()? as usize;
                let v2 = rd16(virt, po + 8).ok()? as usize;
                let v3 = rd16(virt, po + 10).ok()? as usize;
                if v0 >= num_verts || v1 >= num_verts || v2 >= num_verts || v3 >= num_verts {
                    return None;
                }
                let bmin = vec3_min(
                    vec3_min(world_verts[v0], world_verts[v1]),
                    vec3_min(world_verts[v2], world_verts[v3]),
                );
                let bmax = vec3_max(
                    vec3_max(world_verts[v0], world_verts[v1]),
                    vec3_max(world_verts[v2], world_verts[v3]),
                );
                let (_, e, _, _) = builder.emit_box(bmin, bmax, &mat_identity(), COLOR_CYAN);
                prim_edges += e;
            }
            _ => {
                // Unknown polygon tag -> bail cleanly to verified header AABB fallback.
                return None;
            }
        }
    }

    if edge_set.is_empty() && prim_edges == 0 {
        return None;
    }

    let mut emitted_edges = prim_edges;
    for (a, b) in edge_set {
        if builder.push_segment(world_verts[a], world_verts[b], COLOR_EMERALD) {
            emitted_edges += 1;
        }
    }
    for (a, b, c) in tris {
        builder.push_tri(world_verts[a], world_verts[b], world_verts[c]);
    }
    builder.total_verts += num_verts;

    let kind = if raw_type == 8 {
        CollisionShapeKind::Bvh
    } else {
        CollisionShapeKind::Geometry
    };
    builder.push_shape(
        kind,
        raw_type,
        wmin,
        wmax,
        0.0,
        num_verts,
        emitted_edges,
        0,
        false,
    );
    Some((num_verts, emitted_edges, wmin, wmax))
}

fn decode_bound_at(
    virt: &[u8],
    off: usize,
    parent_mat: &Mat4,
    depth: usize,
    visited: &mut HashSet<usize>,
    builder: &mut CollisionBuilder,
) -> AssetResult<()> {
    if depth > MAX_DEPTH {
        return Err(AssetError::InvalidFormat(
            "collision composite nesting exceeds depth cap".into(),
        ));
    }
    if off.checked_add(0x70).is_none_or(|e| e > virt.len()) {
        return Err(AssetError::InvalidFormat("phBound header truncated".into()));
    }
    if !visited.insert(off) {
        return Err(AssetError::InvalidFormat(
            "cyclic collision bound reference".into(),
        ));
    }

    let raw_type = virt[off + 0x10];
    let radius = rdf32(virt, off + 0x14).unwrap_or(0.0);
    let corner_a = read_vec3(virt, off + 0x20);
    let corner_b = read_vec3(virt, off + 0x30);
    let centroid = read_vec3(virt, off + 0x40).unwrap_or([0.0; 3]);

    let (local_min, local_max, has_aabb) = match (corner_a, corner_b) {
        (Some(a), Some(b)) => (vec3_min(a, b), vec3_max(a, b), true),
        _ => ([0.0; 3], [0.0; 3], false),
    };

    match raw_type {
        // Retail RAGE 9 (`0x06`) or classic RAGE (`0x0A`) composite bounds.
        0x06 | 0x0A => {
            let mut decoded_children = 0usize;
            if off.checked_add(0x9C).is_some_and(|e| e <= virt.len()) {
                let num_bounds = rd16(virt, off + 0x98).unwrap_or(0) as usize;
                let bounds_ptr = rd64(virt, off + 0x70).unwrap_or(0);
                if (1..=MAX_BOUNDS).contains(&num_bounds) {
                    if let Some(bounds_off) = voff_opt(bounds_ptr, virt.len()) {
                        let ptr_bytes = num_bounds.saturating_mul(8);
                        if bounds_off
                            .checked_add(ptr_bytes)
                            .is_some_and(|e| e <= virt.len())
                        {
                            let matrices_off = rd64(virt, off + 0x78)
                                .ok()
                                .and_then(|p| voff_opt(p, virt.len()))
                                .or_else(|| {
                                    rd64(virt, off + 0x80)
                                        .ok()
                                        .and_then(|p| voff_opt(p, virt.len()))
                                })
                                .filter(|&mo| {
                                    mo.checked_add(num_bounds.saturating_mul(64))
                                        .is_some_and(|e| e <= virt.len())
                                });
                            let aabbs_off = rd64(virt, off + 0x88)
                                .ok()
                                .and_then(|p| voff_opt(p, virt.len()))
                                .filter(|&ao| {
                                    ao.checked_add(num_bounds.saturating_mul(32))
                                        .is_some_and(|e| e <= virt.len())
                                });

                            for i in 0..num_bounds {
                                let child_mat = matrices_off
                                    .and_then(|mo| read_mat34v(virt, mo + i * 64))
                                    .map(|lm| mat_mul(parent_mat, &lm))
                                    .unwrap_or(*parent_mat);
                                let child_ptr = rd64(virt, bounds_off + i * 8).unwrap_or(0);
                                let mut child_ok = false;
                                if let Some(child_off) = voff_opt(child_ptr, virt.len()) {
                                    if decode_bound_at(
                                        virt,
                                        child_off,
                                        &child_mat,
                                        depth + 1,
                                        visited,
                                        builder,
                                    )
                                    .is_ok()
                                    {
                                        child_ok = true;
                                        decoded_children += 1;
                                    }
                                }
                                if !child_ok {
                                    if let Some(ao) = aabbs_off {
                                        let ca = read_vec3(virt, ao + i * 32);
                                        let cb = read_vec3(virt, ao + i * 32 + 16);
                                        if let (Some(a), Some(b)) = (ca, cb) {
                                            let bmin = vec3_min(a, b);
                                            let bmax = vec3_max(a, b);
                                            let (vc, ec, wmin, wmax) = builder
                                                .emit_box(bmin, bmax, parent_mat, COLOR_CYAN);
                                            builder.push_shape(
                                                CollisionShapeKind::AabbFallback,
                                                raw_type,
                                                wmin,
                                                wmax,
                                                0.0,
                                                vc,
                                                ec,
                                                0,
                                                true,
                                            );
                                            decoded_children += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if decoded_children == 0 {
                if has_aabb {
                    let (vc, ec, wmin, wmax) =
                        builder.emit_box(local_min, local_max, parent_mat, COLOR_CYAN);
                    builder.push_shape(
                        CollisionShapeKind::AabbFallback,
                        raw_type,
                        wmin,
                        wmax,
                        radius,
                        vc,
                        ec,
                        0,
                        true,
                    );
                } else {
                    visited.remove(&off);
                    return Err(AssetError::Unverified(
                        "composite collision bound has no valid children or AABB".into(),
                    ));
                }
            } else {
                let wmin = if has_aabb {
                    vec3_min(
                        mat_transform_point(parent_mat, local_min),
                        mat_transform_point(parent_mat, local_max),
                    )
                } else {
                    builder.global_min
                };
                let wmax = if has_aabb {
                    vec3_max(
                        mat_transform_point(parent_mat, local_min),
                        mat_transform_point(parent_mat, local_max),
                    )
                } else {
                    builder.global_max
                };
                builder.push_shape(
                    CollisionShapeKind::Composite,
                    raw_type,
                    wmin,
                    wmax,
                    radius,
                    0,
                    0,
                    decoded_children,
                    false,
                );
            }
        }
        // Sphere
        0 => {
            let (vc, ec, wmin, wmax) =
                builder.emit_sphere(centroid, radius, parent_mat, COLOR_AMBER);
            builder.push_shape(
                CollisionShapeKind::Sphere,
                raw_type,
                wmin,
                wmax,
                radius,
                vc,
                ec,
                0,
                false,
            );
        }
        // Capsule
        1 => {
            let (bmin, bmax) = if has_aabb {
                (local_min, local_max)
            } else {
                let r = radius.max(0.1);
                (
                    [centroid[0] - r, centroid[1] - r, centroid[2] - r * 2.0],
                    [centroid[0] + r, centroid[1] + r, centroid[2] + r * 2.0],
                )
            };
            let (vc, ec, wmin, wmax) =
                builder.emit_cylinder_or_capsule(bmin, bmax, radius, true, parent_mat, COLOR_AMBER);
            builder.push_shape(
                CollisionShapeKind::Capsule,
                raw_type,
                wmin,
                wmax,
                radius,
                vc,
                ec,
                0,
                false,
            );
        }
        // Box
        3 => {
            if !has_aabb {
                visited.remove(&off);
                return Err(AssetError::InvalidFormat(
                    "box collision bound missing valid AABB".into(),
                ));
            }
            let (vc, ec, wmin, wmax) =
                builder.emit_box(local_min, local_max, parent_mat, COLOR_CYAN);
            builder.push_shape(
                CollisionShapeKind::Box,
                raw_type,
                wmin,
                wmax,
                radius,
                vc,
                ec,
                0,
                false,
            );
        }
        // Disc / Cylinder
        12 | 13 => {
            let kind = if raw_type == 12 {
                CollisionShapeKind::Disc
            } else {
                CollisionShapeKind::Cylinder
            };
            let (bmin, bmax) = if has_aabb {
                (local_min, local_max)
            } else {
                let r = radius.max(0.1);
                (
                    [centroid[0] - r, centroid[1] - r, centroid[2] - 0.1],
                    [centroid[0] + r, centroid[1] + r, centroid[2] + 0.1],
                )
            };
            let (vc, ec, wmin, wmax) = builder.emit_cylinder_or_capsule(
                bmin,
                bmax,
                radius,
                false,
                parent_mat,
                COLOR_AMBER,
            );
            builder.push_shape(kind, raw_type, wmin, wmax, radius, vc, ec, 0, false);
        }
        // Geometry / BVH polyhedron
        4 | 8 => {
            if try_decode_polyhedron(virt, off, raw_type, parent_mat, builder).is_none() {
                if has_aabb {
                    let (vc, ec, wmin, wmax) =
                        builder.emit_box(local_min, local_max, parent_mat, COLOR_CYAN);
                    builder.push_shape(
                        CollisionShapeKind::AabbFallback,
                        raw_type,
                        wmin,
                        wmax,
                        radius,
                        vc,
                        ec,
                        0,
                        true,
                    );
                } else {
                    visited.remove(&off);
                    return Err(AssetError::Unverified(
                        "collision polyhedron/BVH could not be validated".into(),
                    ));
                }
            }
        }
        // Any other unverified raw_type with valid finite header AABB degrades safely.
        _ => {
            if has_aabb {
                let (vc, ec, wmin, wmax) =
                    builder.emit_box(local_min, local_max, parent_mat, COLOR_CYAN);
                builder.push_shape(
                    CollisionShapeKind::AabbFallback,
                    raw_type,
                    wmin,
                    wmax,
                    radius,
                    vc,
                    ec,
                    0,
                    true,
                );
            } else {
                visited.remove(&off);
                return Err(AssetError::Unverified(format!(
                    "unverified collision bound type 0x{raw_type:02X} without valid AABB"
                )));
            }
        }
    }

    visited.remove(&off);
    Ok(())
}

/// Decode a read-only RAGE 9 `.zbn` (`is_dict = false`) or `.zbd` (`is_dict = true`) collision resource.
pub fn decode_collision(
    data: &[u8],
    virtual_size: usize,
    is_dict: bool,
    source_name: &str,
) -> AssetResult<DecodedCollision> {
    let vsize = if virtual_size == 0 && data.len() >= 0x70 {
        data.len()
    } else if virtual_size >= 0x40 && virtual_size <= data.len() {
        virtual_size
    } else {
        return Err(AssetError::InvalidFormat(
            "collision virtual block too small or out of range".into(),
        ));
    };
    let virt = &data[..vsize];
    let mut builder = CollisionBuilder::new(true);
    let mut visited = HashSet::new();
    let ident = mat_identity();
    let mut bound_count = 0usize;

    if is_dict {
        let values_ptr = rd64(virt, 0x30)?;
        let count = rd16(virt, 0x38)? as usize;
        if count == 0 || count > MAX_BOUNDS {
            return Err(AssetError::InvalidFormat(
                "bound dictionary count out of range".into(),
            ));
        }
        let arr_off = voff(values_ptr, vsize)?;
        let arr_end = arr_off.checked_add(count * 8).ok_or_else(|| {
            AssetError::InvalidFormat("bound dictionary pointer table overflow".into())
        })?;
        if arr_end > vsize {
            return Err(AssetError::InvalidFormat(
                "bound dictionary pointer table truncated".into(),
            ));
        }
        for i in 0..count {
            let ptr = rd64(virt, arr_off + i * 8)?;
            if let Some(child_off) = voff_opt(ptr, vsize) {
                if decode_bound_at(virt, child_off, &ident, 0, &mut visited, &mut builder).is_ok() {
                    bound_count += 1;
                }
            }
        }
        if bound_count == 0 {
            return Err(AssetError::Unverified(
                "no decodable collision bounds inside .zbd dictionary".into(),
            ));
        }
    } else {
        decode_bound_at(virt, 0, &ident, 0, &mut visited, &mut builder)?;
        bound_count = 1;
    }

    if builder.shapes.is_empty() {
        return Err(AssetError::Unverified(
            "collision payload yielded zero shapes".into(),
        ));
    }

    let aabb_min = if builder.global_min[0].is_finite() {
        builder.global_min
    } else {
        [0.0; 3]
    };
    let aabb_max = if builder.global_max[0].is_finite() {
        builder.global_max
    } else {
        [0.0; 3]
    };

    Ok(DecodedCollision {
        overlay: CollisionOverlayData {
            source_name: source_name.to_string(),
            bound_count,
            shape_count: builder.shapes.len(),
            vertex_count: builder.total_verts,
            edge_count: builder.total_edges,
            aabb_min,
            aabb_max,
            is_z_up: true,
            shapes: builder.shapes,
            wireframe_segments: builder.wireframe_segments,
            wireframe_colors: builder.wireframe_colors,
        },
        mesh_positions: builder.mesh_positions,
        mesh_normals: builder.mesh_normals,
        mesh_indices: builder.mesh_indices,
    })
}

/// Export a decoded collision resource as a standalone glTF 2.0 binary (`.glb`) for preview/export.
pub fn collision_to_glb(decoded: &DecodedCollision) -> AssetResult<(Vec<u8>, ModelSummary)> {
    let mut positions = decoded.mesh_positions.clone();
    let mut normals = decoded.mesh_normals.clone();
    let mut indices = decoded.mesh_indices.clone();

    if positions.is_empty() || indices.is_empty() {
        let mut fallback = CollisionBuilder::new(false);
        fallback.emit_box(
            decoded.overlay.aabb_min,
            decoded.overlay.aabb_max,
            &mat_identity(),
            COLOR_CYAN,
        );
        positions = fallback.mesh_positions;
        normals = fallback.mesh_normals;
        indices = fallback.mesh_indices;
    }

    let mat = GlbMaterial {
        name: "collision_bounds".into(),
        role: "collision".into(),
        shader_index: 0,
        base_color_factor: [0.13, 0.83, 0.93, 0.55],
        base_color_image: None,
        normal_image: None,
        metallic_roughness_image: None,
        metallic_factor: 0.0,
        roughness_factor: 0.65,
        emissive_factor: [0.0, 0.0, 0.0],
        alpha_mode: Some("BLEND".into()),
        double_sided: true,
    };
    let node = GlbNodeData {
        name: decoded.overlay.source_name.clone(),
        translation: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        children: Vec::new(),
        primitives: vec![GlbPrimitiveData {
            positions,
            normals,
            uvs: Vec::new(),
            indices,
            material_index: Some(0),
        }],
        part_id: None,
        bone_name: None,
        category: Some("collision".into()),
    };

    let (glb, mut summary) = encode_scene_glb(&GlbSceneInput {
        nodes: vec![node],
        root_nodes: vec![0],
        images: Vec::new(),
        materials: vec![mat],
        z_up: decoded.overlay.is_z_up,
        lod_count: 1,
        bone_count: 0,
        is_vehicle: false,
        has_hi_variant: false,
        bcpack_missing: false,
        names: vec![decoded.overlay.source_name.clone()],
        aabb_override: Some((decoded.overlay.aabb_min, decoded.overlay.aabb_max)),
    })?;
    summary.is_collision = true;
    summary.collision_shape_count = decoded.overlay.shape_count;
    Ok((glb, summary))
}

// ---------------------------------------------------------------------------
// Synthetic collision builders for Dev Sandbox & unit tests (zero copyrighted bytes)
// ---------------------------------------------------------------------------

const VIRT_BASE: u64 = 0x5000_0000;

struct ColArena {
    bytes: Vec<u8>,
}

impl ColArena {
    fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    fn alloc(&mut self, size: usize) -> usize {
        let off = self.bytes.len().next_multiple_of(16);
        self.bytes.resize(off + size.next_multiple_of(16), 0);
        off
    }

    fn w_u8(&mut self, off: usize, v: u8) {
        self.bytes[off] = v;
    }

    fn w_u16(&mut self, off: usize, v: u16) {
        self.bytes[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }

    fn w_u32(&mut self, off: usize, v: u32) {
        self.bytes[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn w_u64(&mut self, off: usize, v: u64) {
        self.bytes[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }

    fn w_f32(&mut self, off: usize, v: f32) {
        self.bytes[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn w_vec3(&mut self, off: usize, v: [f32; 3]) {
        self.w_f32(off, v[0]);
        self.w_f32(off + 4, v[1]);
        self.w_f32(off + 8, v[2]);
    }

    fn w_mat34_translation(&mut self, off: usize, t: [f32; 3]) {
        self.w_f32(off, 1.0);
        self.w_f32(off + 20, 1.0);
        self.w_f32(off + 40, 1.0);
        self.w_f32(off + 48, t[0]);
        self.w_f32(off + 52, t[1]);
        self.w_f32(off + 56, t[2]);
        self.w_f32(off + 60, 1.0);
    }

    fn write_bound_header(
        &mut self,
        off: usize,
        raw_type: u8,
        bmin: [f32; 3],
        bmax: [f32; 3],
        radius: f32,
        centroid: [f32; 3],
    ) {
        self.w_u8(off + 0x10, raw_type);
        self.w_u8(off + 0x11, 0x01);
        self.w_f32(off + 0x14, radius);
        self.w_vec3(off + 0x20, bmax);
        self.w_f32(off + 0x2C, 0.005);
        self.w_vec3(off + 0x30, bmin);
        self.w_u32(off + 0x3C, 1);
        self.w_vec3(off + 0x40, centroid);
        self.w_vec3(off + 0x50, centroid);
    }

    fn add_box_bound(&mut self, bmin: [f32; 3], bmax: [f32; 3]) -> usize {
        let off = self.alloc(0x70);
        let c = [
            (bmin[0] + bmax[0]) * 0.5,
            (bmin[1] + bmax[1]) * 0.5,
            (bmin[2] + bmax[2]) * 0.5,
        ];
        let hx = (bmax[0] - bmin[0]) * 0.5;
        let hy = (bmax[1] - bmin[1]) * 0.5;
        let hz = (bmax[2] - bmin[2]) * 0.5;
        let r = (hx * hx + hy * hy + hz * hz).sqrt();
        self.write_bound_header(off, 3, bmin, bmax, r, c);
        off
    }

    fn add_sphere_bound(&mut self, center: [f32; 3], radius: f32) -> usize {
        let off = self.alloc(0x70);
        let bmin = [center[0] - radius, center[1] - radius, center[2] - radius];
        let bmax = [center[0] + radius, center[1] + radius, center[2] + radius];
        self.write_bound_header(off, 0, bmin, bmax, radius, center);
        off
    }

    fn add_capsule_bound(&mut self, bmin: [f32; 3], bmax: [f32; 3], radius: f32) -> usize {
        let off = self.alloc(0x70);
        let c = [
            (bmin[0] + bmax[0]) * 0.5,
            (bmin[1] + bmax[1]) * 0.5,
            (bmin[2] + bmax[2]) * 0.5,
        ];
        self.write_bound_header(off, 1, bmin, bmax, radius, c);
        off
    }

    fn add_polyhedron_prism(&mut self, verts: &[[f32; 3]], tris: &[(u16, u16, u16)]) -> usize {
        let off = self.alloc(0x100);
        let mut bmin = [f32::INFINITY; 3];
        let mut bmax = [f32::NEG_INFINITY; 3];
        for v in verts {
            bmin = vec3_min(bmin, *v);
            bmax = vec3_max(bmax, *v);
        }
        let center = [
            (bmin[0] + bmax[0]) * 0.5,
            (bmin[1] + bmax[1]) * 0.5,
            (bmin[2] + bmax[2]) * 0.5,
        ];
        let quantum = [0.001f32, 0.001f32, 0.001f32];
        let vert_offset = center;
        let verts_off = self.alloc(verts.len() * 6);
        for (i, v) in verts.iter().enumerate() {
            let qx = (((v[0] - vert_offset[0]) / quantum[0]).round() as i16) as u16;
            let qy = (((v[1] - vert_offset[1]) / quantum[1]).round() as i16) as u16;
            let qz = (((v[2] - vert_offset[2]) / quantum[2]).round() as i16) as u16;
            self.w_u16(verts_off + i * 6, qx);
            self.w_u16(verts_off + i * 6 + 2, qy);
            self.w_u16(verts_off + i * 6 + 4, qz);
        }
        let polys_off = self.alloc(tris.len() * 16);
        for (i, &(a, b, c)) in tris.iter().enumerate() {
            let po = polys_off + i * 16;
            self.w_u8(po, 0); // triangle
            self.w_u16(po + 4, a);
            self.w_u16(po + 6, b);
            self.w_u16(po + 8, c);
        }
        let r = ((bmax[0] - bmin[0]).powi(2)
            + (bmax[1] - bmin[1]).powi(2)
            + (bmax[2] - bmin[2]).powi(2))
        .sqrt()
            * 0.5;
        self.write_bound_header(off, 4, bmin, bmax, r, center);
        self.w_u64(off + 0x90, VIRT_BASE + polys_off as u64);
        self.w_u64(off + 0xA0, VIRT_BASE + verts_off as u64);
        self.w_vec3(off + 0xB0, quantum);
        self.w_vec3(off + 0xC0, vert_offset);
        self.w_u32(off + 0xD4, verts.len() as u32);
        self.w_u32(off + 0xEC, tris.len() as u32);
        off
    }
}

/// Build a synthetic retail-shaped RAGE 9 `phBoundComposite` (`.zbn`, raw type `0x06`)
/// matching `build_synthetic_vehicle_zft("vice_gt", ...)` dimensions.
pub fn build_synthetic_vehicle_zbn() -> (Vec<u8>, Vec<u8>) {
    let mut arena = ColArena::new();
    let root_off = arena.alloc(0xA0);

    // Child 0: Lower chassis box
    let c0 = arena.add_box_bound([-0.89, -2.14, 0.24], [0.89, 2.14, 0.68]);
    // Child 1: Cabin sloped wedge polyhedron
    let cabin_verts = [
        [-0.84, -1.62, 0.66],
        [0.84, -1.62, 0.66],
        [0.84, 0.64, 0.66],
        [-0.84, 0.64, 0.66],
        [-0.63, -1.16, 1.18],
        [0.63, -1.16, 1.18],
        [0.63, 0.16, 1.18],
        [-0.63, 0.16, 1.18],
    ];
    let cabin_tris = [
        (0, 1, 2),
        (0, 2, 3), // bottom
        (4, 6, 5),
        (4, 7, 6), // top
        (2, 6, 7),
        (2, 7, 3), // front windshield
        (0, 4, 5),
        (0, 5, 1), // rear
        (1, 5, 6),
        (1, 6, 2), // right
        (0, 3, 7),
        (0, 7, 4), // left
    ];
    let c1 = arena.add_polyhedron_prism(&cabin_verts, &cabin_tris);
    // Child 2..5: Four wheel cylinders/capsules placed via Mat34V child transforms
    let wheel_pos = [
        [-0.86f32, 1.32, 0.34],
        [0.86, 1.32, 0.34],
        [-0.88, -1.30, 0.35],
        [0.88, -1.30, 0.35],
    ];
    let c2 = arena.add_capsule_bound([-0.14, -0.34, -0.34], [0.14, 0.34, 0.34], 0.34);
    let c3 = arena.add_capsule_bound([-0.14, -0.34, -0.34], [0.14, 0.34, 0.34], 0.34);
    let c4 = arena.add_capsule_bound([-0.15, -0.35, -0.35], [0.15, 0.35, 0.35], 0.35);
    let c5 = arena.add_capsule_bound([-0.15, -0.35, -0.35], [0.15, 0.35, 0.35], 0.35);

    let children = [c0, c1, c2, c3, c4, c5];
    let translations = [
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        wheel_pos[0],
        wheel_pos[1],
        wheel_pos[2],
        wheel_pos[3],
    ];
    let aabbs = [
        ([-0.89, -2.14, 0.24], [0.89, 2.14, 0.68]),
        ([-0.84, -1.62, 0.66], [0.84, 0.64, 1.18]),
        ([-1.00, 0.98, 0.00], [-0.72, 1.66, 0.68]),
        ([0.72, 0.98, 0.00], [1.00, 1.66, 0.68]),
        ([-1.03, -1.65, 0.00], [-0.73, -0.95, 0.70]),
        ([0.73, -1.65, 0.00], [1.03, -0.95, 0.70]),
    ];

    let arr_off = arena.alloc(children.len() * 8);
    let mats_off = arena.alloc(children.len() * 64);
    let aabbs_off = arena.alloc(children.len() * 32);
    for (i, &ch) in children.iter().enumerate() {
        arena.w_u64(arr_off + i * 8, VIRT_BASE + ch as u64);
        arena.w_mat34_translation(mats_off + i * 64, translations[i]);
        arena.w_vec3(aabbs_off + i * 32, aabbs[i].0);
        arena.w_vec3(aabbs_off + i * 32 + 16, aabbs[i].1);
    }

    arena.write_bound_header(
        root_off,
        0x06,
        [-1.03, -2.18, 0.0],
        [1.03, 2.18, 1.18],
        2.52,
        [0.0, 0.0, 0.56],
    );
    arena.w_u64(root_off + 0x70, VIRT_BASE + arr_off as u64);
    arena.w_u64(root_off + 0x78, VIRT_BASE + mats_off as u64);
    arena.w_u64(root_off + 0x80, VIRT_BASE + mats_off as u64);
    arena.w_u64(root_off + 0x88, VIRT_BASE + aabbs_off as u64);
    arena.w_u16(root_off + 0x98, children.len() as u16);
    arena.w_u16(root_off + 0x9A, children.len() as u16);
    arena.w_u32(root_off + 0x9C, 5);

    (arena.bytes, Vec::new())
}

/// Build a synthetic `pgDictionary<phBound>` (`.zbd`, type 7) holding a geometry prism,
/// a box bound, and a sphere bound.
pub fn build_synthetic_bounds_zbd() -> (Vec<u8>, Vec<u8>) {
    let mut arena = ColArena::new();
    let dict_off = arena.alloc(0x40);
    let arr_off = arena.alloc(3 * 8);

    let prism_verts = [
        [-0.8, -0.8, 0.0],
        [0.8, -0.8, 0.0],
        [0.8, 0.8, 0.0],
        [-0.8, 0.8, 0.0],
        [0.0, 0.0, 1.6],
    ];
    let prism_tris = [
        (0, 2, 1),
        (0, 3, 2),
        (0, 1, 4),
        (1, 2, 4),
        (2, 3, 4),
        (3, 0, 4),
    ];
    let b0 = arena.add_polyhedron_prism(&prism_verts, &prism_tris);
    let b1 = arena.add_box_bound([1.4, -0.5, 0.0], [2.4, 0.5, 1.0]);
    let b2 = arena.add_sphere_bound([-2.0, 0.0, 0.65], 0.65);

    arena.w_u64(arr_off, VIRT_BASE + b0 as u64);
    arena.w_u64(arr_off + 8, VIRT_BASE + b1 as u64);
    arena.w_u64(arr_off + 16, VIRT_BASE + b2 as u64);

    arena.w_u64(dict_off + 0x30, VIRT_BASE + arr_off as u64);
    arena.w_u16(dict_off + 0x38, 3);
    arena.w_u16(dict_off + 0x3A, 3);

    (arena.bytes, Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_synthetic_vehicle_zbn_composite_and_exports_glb() {
        let (virt, phys) = build_synthetic_vehicle_zbn();
        let mut buf = virt.clone();
        buf.extend_from_slice(&phys);
        let decoded = decode_collision(&buf, virt.len(), false, "vice_gt.zbn").unwrap();
        assert_eq!(decoded.overlay.bound_count, 1);
        assert!(decoded
            .overlay
            .shapes
            .iter()
            .any(|s| s.kind == CollisionShapeKind::Composite));
        assert!(decoded
            .overlay
            .shapes
            .iter()
            .any(|s| s.kind == CollisionShapeKind::Box));
        assert!(decoded
            .overlay
            .shapes
            .iter()
            .any(|s| s.kind == CollisionShapeKind::Geometry));
        assert!(decoded
            .overlay
            .shapes
            .iter()
            .any(|s| s.kind == CollisionShapeKind::Capsule));
        assert!(!decoded.overlay.wireframe_segments.is_empty());
        assert_eq!(
            decoded.overlay.wireframe_segments.len(),
            decoded.overlay.wireframe_colors.len()
        );
        let (glb, summary) = collision_to_glb(&decoded).unwrap();
        assert_eq!(&glb[0..4], b"glTF");
        assert!(summary.is_collision);
        assert!(summary.triangle_count > 0);
    }

    #[test]
    fn decodes_synthetic_bounds_zbd_dictionary() {
        let (virt, phys) = build_synthetic_bounds_zbd();
        let mut buf = virt.clone();
        buf.extend_from_slice(&phys);
        let decoded = decode_collision(&buf, virt.len(), true, "demo_bounds.zbd").unwrap();
        assert_eq!(decoded.overlay.bound_count, 3);
        assert!(decoded
            .overlay
            .shapes
            .iter()
            .any(|s| s.kind == CollisionShapeKind::Geometry));
        assert!(decoded
            .overlay
            .shapes
            .iter()
            .any(|s| s.kind == CollisionShapeKind::Box));
        assert!(decoded
            .overlay
            .shapes
            .iter()
            .any(|s| s.kind == CollisionShapeKind::Sphere));
    }

    #[test]
    fn unknown_body_degrades_safely_to_aabb_fallback() {
        let mut buf = vec![0u8; 0xA0];
        buf[0x10] = 0x06; // retail composite with null children
        buf[0x14..0x18].copy_from_slice(&2.0f32.to_le_bytes());
        buf[0x20..0x24].copy_from_slice(&1.0f32.to_le_bytes());
        buf[0x24..0x28].copy_from_slice(&2.0f32.to_le_bytes());
        buf[0x28..0x2C].copy_from_slice(&1.5f32.to_le_bytes());
        buf[0x30..0x34].copy_from_slice(&(-1.0f32).to_le_bytes());
        buf[0x34..0x38].copy_from_slice(&(-2.0f32).to_le_bytes());
        buf[0x38..0x3C].copy_from_slice(&0.0f32.to_le_bytes());

        let decoded = decode_collision(&buf, buf.len(), false, "retail_stub.zbn").unwrap();
        assert_eq!(decoded.overlay.shape_count, 1);
        assert_eq!(
            decoded.overlay.shapes[0].kind,
            CollisionShapeKind::AabbFallback
        );
        assert!(decoded.overlay.shapes[0].is_aabb_fallback);
        assert_eq!(decoded.overlay.edge_count, 12);
    }

    #[test]
    fn rejects_cyclic_and_non_finite_bounds() {
        // Self-referencing composite must terminate cleanly via visited cycle guard.
        let mut cyc = vec![0u8; 0xB0];
        cyc[0x10] = 0x06;
        cyc[0x20..0x24].copy_from_slice(&1.0f32.to_le_bytes());
        cyc[0x30..0x34].copy_from_slice(&(-1.0f32).to_le_bytes());
        cyc[0x70..0x78].copy_from_slice(&(VIRT_BASE + 0xA0).to_le_bytes());
        cyc[0x98..0x9A].copy_from_slice(&1u16.to_le_bytes());
        cyc[0xA0..0xA8].copy_from_slice(&VIRT_BASE.to_le_bytes()); // points back to self
        let dec = decode_collision(&cyc, cyc.len(), false, "cycle.zbn").unwrap();
        assert_eq!(dec.overlay.shapes[0].kind, CollisionShapeKind::AabbFallback);

        // NaN bounds without valid fallback rejected cleanly.
        let mut bad = vec![0u8; 0x80];
        bad[0x10] = 3;
        bad[0x20..0x24].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode_collision(&bad, bad.len(), false, "nan.zbn").is_err());
    }
}
