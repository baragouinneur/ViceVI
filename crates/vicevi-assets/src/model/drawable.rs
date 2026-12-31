//! Clean-room RAGE 9 Drawable (`.zdr`) and Drawable Dictionary (`.zdd`) parser
//! strictly following verified public RAGE 9 layout specifications.
//!
//! Supports LOD0–LOD3 (`+0x50/+0x58/+0x60/+0x68`), shader groups (`+0x10`),
//! embedded texture dictionaries, `crSkeletonData` bones (`+0x18`), joint turn
//! limits (`+0x90`), vertex skinning (streams 20/16), retail & legacy vertex
//! formats, and clustered meshlet indices.
//!
//! Read-only in v0.5.0 (`SpecCoverage::Partial`). Unrecognized layouts fail
//! cleanly so callers degrade to `UnverifiedRaw` without guessing fields.

use crate::texture::ztd::ZtdDictionary;
use crate::{AssetError, AssetResult};
use serde::{Deserialize, Serialize};
use vicevi_rpf9::joaat;

pub(crate) const VIRT_BASE: u64 = 0x5000_0000;
pub(crate) const PHYS_BASE: u64 = 0x6000_0000;

/// `joaat("DiffuseTex")`: primary base-color shader texture parameter.
pub const PARAM_DIFFUSE_TEX: u32 = 0xC8E8_C282;
/// `joaat("BumpTex")`: tangent-space normal map shader texture parameter.
pub const PARAM_BUMP_TEX: u32 = 0x1E77_BF4C;
/// `joaat("SpecularTex")`: specular/roughness shader texture parameter.
pub const PARAM_SPEC_TEX: u32 = 0x2B51_70FD;
/// Sentinel texture hash used by RAGE 9 shaders when a slot has no texture.
pub const NO_TEXTURE_HASH: u64 = 0x5D7A_3A87_CC19_967D;
/// Known retail RAGE 9 vehicle body paint shader hash.
pub const SHADER_VEHICLE_PAINT: u32 = 0x4AA3_8282;
/// Known retail RAGE 9 vehicle window glass shader hash.
pub const SHADER_VEHICLE_GLASS: u32 = 0xFA9C_C069;

const MAX_VERTICES: usize = 5_000_000;
const MAX_MODELS_PER_LOD: usize = 256;
const MAX_GEOMS_PER_MODEL: usize = 1024;
const MAX_BONES: usize = 4096;
const MAX_EMBEDDED_TEX_DECODE: usize = 64;
const MAX_EMBEDDED_TEX_DIM: u16 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShaderRole {
    Paint,
    PaintSecondary,
    Glass,
    Wheel,
    Trim,
    Emissive,
    Standard,
}

impl ShaderRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Paint => "paint",
            Self::PaintSecondary => "paint_secondary",
            Self::Glass => "glass",
            Self::Wheel => "wheel",
            Self::Trim => "trim",
            Self::Emissive => "emissive",
            Self::Standard => "standard",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderTextureRef {
    pub param_hash: u32,
    pub texture_hash: u64,
    pub texture_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecodedShader {
    pub index: usize,
    pub name_hash: u32,
    pub role: ShaderRole,
    pub diffuse_hash: Option<u64>,
    pub diffuse_name: Option<String>,
    pub bump_hash: Option<u64>,
    pub bump_name: Option<String>,
    pub spec_hash: Option<u64>,
    pub spec_name: Option<String>,
    pub all_textures: Vec<ShaderTextureRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecodedBone {
    pub index: usize,
    pub name: String,
    pub hash: u32,
    pub parent: Option<usize>,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub inverse_bind: [f32; 16],
    pub free_flags: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecodedJointLimit {
    pub bone_hash: u32,
    pub turn_axes: String,
    pub turn_min: [f32; 3],
    pub turn_max: [f32; 3],
}

#[derive(Debug, Clone)]
pub struct EmbeddedTexture {
    pub name: String,
    pub hash: u32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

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
    pub shader_index: usize,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[u8; 4]>,
    pub rigid_bone_index: Option<u16>,
}

#[derive(Debug, Clone)]
pub struct DecodedLod {
    pub lod_index: u8,
    pub geometries: Vec<DecodedGeometry>,
}

#[derive(Debug, Clone)]
pub struct DecodedDrawable {
    pub info: DrawableHeaderInfo,
    /// Mirror of LOD0 geometries for backward compatibility with existing callers.
    pub geometries: Vec<DecodedGeometry>,
    pub lods: Vec<DecodedLod>,
    pub shaders: Vec<DecodedShader>,
    pub embedded_ztd: Option<ZtdDictionary>,
    pub embedded_textures: Vec<EmbeddedTexture>,
    pub bones: Vec<DecodedBone>,
    pub joint_limits: Vec<DecodedJointLimit>,
    pub is_z_up: bool,
}

#[derive(Debug, Clone)]
pub struct DecodedMesh {
    pub drawables: Vec<DecodedDrawable>,
}

pub(crate) fn rd16(b: &[u8], o: usize) -> AssetResult<u16> {
    Ok(u16::from_le_bytes(
        b.get(o..o + 2)
            .ok_or_else(|| AssetError::InvalidFormat("drawable EOF u16".into()))?
            .try_into()
            .unwrap(),
    ))
}

pub(crate) fn rdi16(b: &[u8], o: usize) -> AssetResult<i16> {
    Ok(rd16(b, o)? as i16)
}

pub(crate) fn rd32(b: &[u8], o: usize) -> AssetResult<u32> {
    Ok(u32::from_le_bytes(
        b.get(o..o + 4)
            .ok_or_else(|| AssetError::InvalidFormat("drawable EOF u32".into()))?
            .try_into()
            .unwrap(),
    ))
}

pub(crate) fn rd64(b: &[u8], o: usize) -> AssetResult<u64> {
    Ok(u64::from_le_bytes(
        b.get(o..o + 8)
            .ok_or_else(|| AssetError::InvalidFormat("drawable EOF u64".into()))?
            .try_into()
            .unwrap(),
    ))
}

pub(crate) fn rdf32(b: &[u8], o: usize) -> AssetResult<f32> {
    Ok(f32::from_bits(rd32(b, o)?))
}

pub(crate) fn voff(ptr: u64, vsize: usize) -> AssetResult<usize> {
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

pub(crate) fn voff_opt(ptr: u64, vsize: usize) -> Option<usize> {
    if !(VIRT_BASE..PHYS_BASE).contains(&ptr) {
        return None;
    }
    let rel = (ptr - VIRT_BASE) as usize;
    (rel < vsize).then_some(rel)
}

pub(crate) fn poff(ptr: u64, psize: usize) -> AssetResult<usize> {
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

pub(crate) fn read_cstr_at(buf: &[u8], off: usize, max_len: usize) -> Option<String> {
    let slice = buf.get(off..)?;
    let cap = slice.len().min(max_len);
    let end = slice[..cap].iter().position(|&b| b == 0).unwrap_or(cap);
    if end == 0 {
        return None;
    }
    let s = std::str::from_utf8(&slice[..end]).ok()?;
    s.chars().all(|c| !c.is_control()).then(|| s.to_string())
}

pub(crate) fn classify_shader_role(name_hash: u32) -> ShaderRole {
    if name_hash == SHADER_VEHICLE_PAINT {
        ShaderRole::Paint
    } else if name_hash == SHADER_VEHICLE_GLASS {
        ShaderRole::Glass
    } else if name_hash == joaat(b"vehicle_paint_secondary")
        || name_hash == joaat(b"paint_secondary")
    {
        ShaderRole::PaintSecondary
    } else if name_hash == joaat(b"vehicle_tire") || name_hash == joaat(b"vehicle_wheel") {
        ShaderRole::Wheel
    } else if name_hash == joaat(b"vehicle_trim") {
        ShaderRole::Trim
    } else if name_hash == joaat(b"vehicle_emissive") {
        ShaderRole::Emissive
    } else {
        ShaderRole::Standard
    }
}

pub(crate) fn compute_rigid_bone(joints: &[[u16; 4]], weights: &[[u8; 4]]) -> Option<u16> {
    let mut chosen: Option<u16> = None;
    for (j, w) in joints.iter().zip(weights.iter()) {
        let mut vert_bone: Option<u16> = None;
        for k in 0..4 {
            if w[k] > 0 {
                match vert_bone {
                    None => vert_bone = Some(j[k]),
                    Some(prev) if prev == j[k] => {}
                    Some(_) => return None,
                }
            }
        }
        if let Some(b) = vert_bone {
            match chosen {
                None => chosen = Some(b),
                Some(prev) if prev == b => {}
                Some(_) => return None,
            }
        }
    }
    chosen
}

fn is_spec_param(param: u32) -> bool {
    param == PARAM_SPEC_TEX
        || param == joaat(b"speculartex")
        || param == joaat(b"roughnesstex")
        || param == joaat(b"detailtex")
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
        if count > 4096 {
            return Err(AssetError::InvalidFormat(
                "drawable dictionary count exceeds limit".into(),
            ));
        }
        let arr_off = voff(values_ptr, virtual_size)?;
        for i in 0..count {
            let d_ptr = rd64(virt, arr_off + i * 8)?;
            let d_off = voff(d_ptr, virtual_size)?;
            drawables.push(decode_single_drawable_at(virt, phys, d_off, false)?);
        }
    } else {
        drawables.push(decode_single_drawable_at(virt, phys, 0, false)?);
    }

    if drawables.is_empty()
        || drawables
            .iter()
            .all(|d| d.geometries.is_empty() && d.lods.is_empty())
    {
        return Err(AssetError::Unverified(
            "no decodable LOD0 geometry found".into(),
        ));
    }
    Ok(DecodedMesh { drawables })
}

fn parse_shader_group(
    virt: &[u8],
    phys: &[u8],
    sg_off: usize,
) -> (
    Vec<DecodedShader>,
    Option<ZtdDictionary>,
    Vec<EmbeddedTexture>,
) {
    let mut shaders = Vec::new();
    let mut embedded_ztd = None;
    let mut embedded_textures = Vec::new();

    if let Ok(emb_ptr) = rd64(virt, sg_off + 0x08) {
        if let Some(emb_off) = voff_opt(emb_ptr, virt.len()) {
            if let Ok(dict) = ZtdDictionary::parse_at(virt, phys, emb_off) {
                for tex in dict.textures.iter().take(MAX_EMBEDDED_TEX_DECODE) {
                    if tex.width == 0
                        || tex.height == 0
                        || tex.width > MAX_EMBEDDED_TEX_DIM
                        || tex.height > MAX_EMBEDDED_TEX_DIM
                    {
                        continue;
                    }
                    if let Ok(rgba) = dict.decode_rgba_split(phys, tex.index) {
                        embedded_textures.push(EmbeddedTexture {
                            name: tex.name.clone(),
                            hash: tex.hash,
                            width: tex.width as u32,
                            height: tex.height as u32,
                            rgba,
                        });
                    }
                }
                embedded_ztd = Some(dict);
            }
        }
    }

    let (Ok(arr_ptr), Ok(count)) = (rd64(virt, sg_off + 0x10), rd16(virt, sg_off + 0x18)) else {
        return (shaders, embedded_ztd, embedded_textures);
    };
    let count = (count as usize).min(512);
    let Some(arr_off) = voff_opt(arr_ptr, virt.len()) else {
        return (shaders, embedded_ztd, embedded_textures);
    };

    for i in 0..count {
        let Some(s_off) = rd64(virt, arr_off + i * 8)
            .ok()
            .and_then(|p| voff_opt(p, virt.len()))
        else {
            continue;
        };
        let Ok(name_hash) = rd32(virt, s_off) else {
            continue;
        };
        let role = classify_shader_role(name_hash);
        let texs_off = rd64(virt, s_off + 0x10)
            .ok()
            .and_then(|p| voff_opt(p, virt.len()));
        let params_off = rd64(virt, s_off + 0x20)
            .ok()
            .and_then(|p| voff_opt(p, virt.len()));

        let mut all_textures = Vec::new();
        let mut diffuse_hash = None;
        let mut diffuse_name = None;
        let mut bump_hash = None;
        let mut bump_name = None;
        let mut spec_hash = None;
        let mut spec_name = None;

        if let Some(po) = params_off {
            let pcount = virt.get(po + 1).copied().unwrap_or(0) as usize;
            for k in 0..pcount.min(64) {
                let e = po + 8 + k * 8;
                let (Ok(param_hash), Ok(slot_raw)) = (rd32(virt, e), rd32(virt, e + 4)) else {
                    break;
                };
                let slot = (slot_raw / 4) as usize;
                let mut tex_hash = NO_TEXTURE_HASH;
                let mut tex_name = None;
                if let Some(to) = texs_off {
                    if let Some(t_obj) = rd64(virt, to + slot * 8)
                        .ok()
                        .and_then(|p| voff_opt(p, virt.len()))
                    {
                        if let Some(nr) = rd64(virt, t_obj + 0x30)
                            .ok()
                            .and_then(|p| voff_opt(p, virt.len()))
                        {
                            if let Ok(h64) = rd64(virt, nr + 8) {
                                tex_hash = h64;
                            }
                            // Synthetic fixtures append a printable C-string at nr + 16;
                            // retail files store either a C-string at nr + 8 or only the u64 hash.
                            tex_name = read_cstr_at(virt, nr + 16, 128).or_else(|| {
                                read_cstr_at(virt, nr + 8, 128).filter(|s| {
                                    s.len() >= 3
                                        && s.bytes().all(|b| {
                                            b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
                                        })
                                })
                            });
                        }
                    }
                }
                if tex_hash != NO_TEXTURE_HASH && tex_hash != 0 {
                    all_textures.push(ShaderTextureRef {
                        param_hash,
                        texture_hash: tex_hash,
                        texture_name: tex_name.clone(),
                    });
                    if param_hash == PARAM_DIFFUSE_TEX || param_hash == joaat(b"diffusetex") {
                        diffuse_hash = Some(tex_hash);
                        diffuse_name = tex_name;
                    } else if param_hash == PARAM_BUMP_TEX || param_hash == joaat(b"bumptex") {
                        bump_hash = Some(tex_hash);
                        bump_name = tex_name;
                    } else if is_spec_param(param_hash) && spec_hash.is_none() {
                        spec_hash = Some(tex_hash);
                        spec_name = tex_name;
                    }
                }
            }
        }

        shaders.push(DecodedShader {
            index: i,
            name_hash,
            role,
            diffuse_hash,
            diffuse_name,
            bump_hash,
            bump_name,
            spec_hash,
            spec_name,
            all_textures,
        });
    }

    (shaders, embedded_ztd, embedded_textures)
}

fn parse_skeleton(virt: &[u8], skel_off: usize) -> AssetResult<Vec<DecodedBone>> {
    let bones_ptr = rd64(virt, skel_off + 0x28)?;
    let inv_ptr = rd64(virt, skel_off + 0x30)?;
    let count = rd16(virt, skel_off + 0x6C)? as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    if count > MAX_BONES {
        return Err(AssetError::InvalidFormat(
            "skeleton bone count overflow".into(),
        ));
    }
    let bones_off = voff(bones_ptr, virt.len())?;
    let inv_off = voff(inv_ptr, virt.len())?;
    let bones_end = bones_off
        .checked_add(count * 0x50)
        .ok_or_else(|| AssetError::InvalidFormat("bones range overflow".into()))?;
    let inv_end = inv_off
        .checked_add(count * 0x40)
        .ok_or_else(|| AssetError::InvalidFormat("inverse bind range overflow".into()))?;
    if bones_end > virt.len() || inv_end > virt.len() {
        return Err(AssetError::InvalidFormat("skeleton array truncated".into()));
    }

    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let b = bones_off + i * 0x50;
        let parent_i16 = rdi16(virt, b + 0x46)?;
        if (parent_i16 as i32) >= (i as i32) {
            return Err(AssetError::InvalidFormat(format!(
                "bone {i} parent {parent_i16} must precede child"
            )));
        }
        let parent = usize::try_from(parent_i16).ok();
        let name = rd64(virt, b + 0x30)
            .ok()
            .and_then(|p| voff_opt(p, virt.len()))
            .and_then(|no| read_cstr_at(virt, no, 128))
            .unwrap_or_else(|| format!("bone_{i}"));
        let rotation = [
            rdf32(virt, b)?,
            rdf32(virt, b + 4)?,
            rdf32(virt, b + 8)?,
            rdf32(virt, b + 12)?,
        ];
        let translation = [
            rdf32(virt, b + 0x10)?,
            rdf32(virt, b + 0x14)?,
            rdf32(virt, b + 0x18)?,
        ];
        let hash = rd32(virt, b + 0x1C)?;
        let scale = [
            rdf32(virt, b + 0x20)?,
            rdf32(virt, b + 0x24)?,
            rdf32(virt, b + 0x28)?,
        ];
        let free_flags = rd32(virt, b + 0x40)?;
        let mut inverse_bind = [0.0f32; 16];
        for (k, slot) in inverse_bind.iter_mut().enumerate() {
            *slot = rdf32(virt, inv_off + i * 0x40 + k * 4)?;
        }
        out.push(DecodedBone {
            index: i,
            name,
            hash,
            parent,
            translation,
            rotation,
            scale,
            inverse_bind,
            free_flags,
        });
    }
    Ok(out)
}

fn parse_joint_limits(
    virt: &[u8],
    joints_off: usize,
    bones: &[DecodedBone],
) -> Vec<DecodedJointLimit> {
    let mut out = Vec::new();
    let (Ok(turn_count), Ok(turn_ptr)) =
        (rd32(virt, joints_off + 0x2C), rd64(virt, joints_off + 0x30))
    else {
        return out;
    };
    let count = (turn_count as usize).min(256);
    let Some(arr_off) = voff_opt(turn_ptr, virt.len()) else {
        return out;
    };
    for i in 0..count {
        let e = arr_off + i * 0x30;
        if e + 0x24 > virt.len() {
            break;
        }
        let (Ok(bone_hash), Ok(mn0), Ok(mn1), Ok(mn2), Ok(mx0), Ok(mx1), Ok(mx2)) = (
            rd32(virt, e + 0x20),
            rdf32(virt, e),
            rdf32(virt, e + 4),
            rdf32(virt, e + 8),
            rdf32(virt, e + 0x10),
            rdf32(virt, e + 0x14),
            rdf32(virt, e + 0x18),
        ) else {
            break;
        };
        let free = bones
            .iter()
            .find(|b| b.hash == bone_hash)
            .map(|b| b.free_flags)
            .unwrap_or(0);
        let axes: String = ['x', 'y', 'z']
            .into_iter()
            .enumerate()
            .filter(|(k, _)| (free >> k) & 1 != 0)
            .map(|(_, c)| c)
            .collect();
        out.push(DecodedJointLimit {
            bone_hash,
            turn_axes: axes,
            turn_min: [mn0, mn1, mn2],
            turn_max: [mx0, mx1, mx2],
        });
    }
    out
}

fn read_lod_models(virt: &[u8], lod_ptr: u64) -> Option<Vec<usize>> {
    let lo = voff_opt(lod_ptr, virt.len())?;
    let models_ptr = rd64(virt, lo).ok()?;
    let model_count = rd16(virt, lo + 8).ok()? as usize;
    if model_count == 0 || model_count > MAX_MODELS_PER_LOD {
        return None;
    }
    let mo_arr = voff_opt(models_ptr, virt.len())?;
    let mut models = Vec::with_capacity(model_count);
    for mi in 0..model_count {
        let mo = voff_opt(rd64(virt, mo_arr + mi * 8).ok()?, virt.len())?;
        models.push(mo);
    }
    Some(models)
}

fn model_geometry_list(virt: &[u8], phys: &[u8], mo: usize) -> Option<Vec<(usize, usize)>> {
    let geoms_ptr = rd64(virt, mo + 0x08).ok()?;
    let ga = voff_opt(geoms_ptr, virt.len())?;
    let g_count_retail = rd16(virt, mo + 0x36).unwrap_or(0) as usize;
    let g_count_legacy = rd16(virt, mo + 0x10).unwrap_or(0) as usize;
    let geom_count = if (1..=MAX_GEOMS_PER_MODEL).contains(&g_count_retail) {
        g_count_retail
    } else if (1..=MAX_GEOMS_PER_MODEL).contains(&g_count_legacy) {
        g_count_legacy
    } else {
        return None;
    };
    let map_off = rd64(virt, mo + 0x20)
        .ok()
        .and_then(|p| voff_opt(p, virt.len()));

    let mut out = Vec::with_capacity(geom_count);
    for gi in 0..geom_count {
        let go = voff_opt(rd64(virt, ga + gi * 8).ok()?, virt.len())?;
        // Light sanity check on vertex/index buffers before accepting model.
        let vb = voff_opt(rd64(virt, go + 0x08).ok()?, virt.len())?;
        let _ = poff(rd64(virt, vb + 0x18).ok()?, phys.len()).ok()?;
        let shader_idx = map_off
            .and_then(|m| rd16(virt, m + gi * 2).ok())
            .unwrap_or(0) as usize;
        out.push((go, shader_idx));
    }
    Some(out)
}

fn bind_geometry_bones(
    virt: &[u8],
    mo: usize,
    bones: &mut Vec<DecodedBone>,
    geom: &mut DecodedGeometry,
) {
    if geom.joints.is_empty() {
        return;
    }
    let hash_list = virt
        .get(mo + 0x31)
        .filter(|&&f| f & 0x34 == 4)
        .and_then(|_| rd64(virt, mo + 0x28).ok())
        .and_then(|p| voff_opt(p, virt.len()));

    if hash_list.is_none() && bones.is_empty() {
        geom.joints.clear();
        geom.weights.clear();
        geom.rigid_bone_index = None;
        return;
    }

    if let Some(list_off) = hash_list {
        let count = rd16(virt, mo + 0x14).unwrap_or(0) as usize;
        let mut places: Vec<Option<u16>> = vec![None; count.min(MAX_BONES)];
        for (js, ws) in geom.joints.iter_mut().zip(geom.weights.iter()) {
            for k in 0..4 {
                if ws[k] == 0 {
                    continue;
                }
                let raw_j = js[k] as usize;
                if let Some(slot) = places.get_mut(raw_j) {
                    if slot.is_none() {
                        if let Ok(bh) = rd32(virt, list_off + raw_j * 4) {
                            let idx =
                                bones.iter().position(|b| b.hash == bh).unwrap_or_else(|| {
                                    let new_idx = bones.len();
                                    bones.push(DecodedBone {
                                        index: new_idx,
                                        name: format!("bone_0x{bh:08x}"),
                                        hash: bh,
                                        parent: None,
                                        translation: [0.0; 3],
                                        rotation: [0.0, 0.0, 0.0, 1.0],
                                        scale: [1.0; 3],
                                        inverse_bind: [
                                            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                                            0.0, 0.0, 0.0, 0.0, 1.0,
                                        ],
                                        free_flags: 0,
                                    });
                                    new_idx
                                });
                            *slot = Some(idx as u16);
                        }
                    }
                    if let Some(mapped) = *slot {
                        js[k] = mapped;
                    }
                }
            }
        }
    }

    geom.rigid_bone_index = compute_rigid_bone(&geom.joints, &geom.weights);
}

pub(crate) fn decode_single_drawable_at(
    virt: &[u8],
    phys: &[u8],
    off: usize,
    is_z_up: bool,
) -> AssetResult<DecodedDrawable> {
    if off.checked_add(0xB8).is_none_or(|e| e > virt.len()) {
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

    let name = rd64(virt, off + 0xA8)
        .ok()
        .and_then(|p| voff_opt(p, virt.len()))
        .and_then(|no| read_cstr_at(virt, no, 128))
        .or_else(|| {
            rd64(virt, off + 0xC0)
                .ok()
                .and_then(|p| voff_opt(p, virt.len()))
                .and_then(|no| read_cstr_at(virt, no, 128))
        })
        .unwrap_or_else(|| "drawable".to_string());

    let (shaders, embedded_ztd, embedded_textures) = rd64(virt, off + 0x10)
        .ok()
        .and_then(|p| voff_opt(p, virt.len()))
        .map(|sg| parse_shader_group(virt, phys, sg))
        .unwrap_or_default();

    let mut bones = rd64(virt, off + 0x18)
        .ok()
        .and_then(|p| voff_opt(p, virt.len()))
        .and_then(|sk| parse_skeleton(virt, sk).ok())
        .unwrap_or_default();

    let joint_limits = rd64(virt, off + 0x90)
        .ok()
        .and_then(|p| voff_opt(p, virt.len()))
        .map(|jo| parse_joint_limits(virt, jo, &bones))
        .unwrap_or_default();

    // Parse LOD0–LOD3 at +0x50, +0x58, +0x60, +0x68.
    let mut lods = Vec::new();
    let mut saw_z_up_hint = is_z_up || !bones.is_empty() || !shaders.is_empty();
    for (lod_idx, ptr_off) in [0x50usize, 0x58, 0x60, 0x68].into_iter().enumerate() {
        let Ok(lod_ptr) = rd64(virt, off + ptr_off) else {
            continue;
        };
        let Some(models) = read_lod_models(virt, lod_ptr) else {
            continue;
        };
        let mut lod_geoms = Vec::new();
        for mo in models {
            let Some(geoms_list) = model_geometry_list(virt, phys, mo) else {
                continue;
            };
            for (go, shader_idx) in geoms_list {
                if let Ok((mut geom, used_retail)) = decode_geometry(virt, phys, go, shader_idx) {
                    if used_retail {
                        saw_z_up_hint = true;
                    }
                    bind_geometry_bones(virt, mo, &mut bones, &mut geom);
                    lod_geoms.push(geom);
                }
            }
        }
        if !lod_geoms.is_empty() {
            lods.push(DecodedLod {
                lod_index: lod_idx as u8,
                geometries: lod_geoms,
            });
        }
    }

    let geometries = lods
        .first()
        .map(|l| l.geometries.clone())
        .unwrap_or_default();

    Ok(DecodedDrawable {
        info: DrawableHeaderInfo {
            name,
            sphere_center,
            sphere_radius,
            aabb_min,
            aabb_max,
        },
        geometries,
        lods,
        shaders,
        embedded_ztd,
        embedded_textures,
        bones,
        joint_limits,
        is_z_up: saw_z_up_hint,
    })
}

/// Scan a virtual/physical block at 16-byte alignment for RAGE 9 drawables
/// (matches retail `.zft` / `.zdd` structures cleanly).
pub(crate) fn scan_drawables_in_block(
    virt: &[u8],
    phys: &[u8],
    is_z_up: bool,
) -> AssetResult<Vec<DecodedDrawable>> {
    let mut out = Vec::new();
    let mut first_shaders: Option<(
        Vec<DecodedShader>,
        Option<ZtdDictionary>,
        Vec<EmbeddedTexture>,
    )> = None;
    let limit = virt.len().saturating_sub(0x60);
    for o in (0..limit).step_by(16) {
        let Ok(lod0_ptr) = rd64(virt, o + 0x50) else {
            continue;
        };
        let Some(models) = read_lod_models(virt, lod0_ptr) else {
            continue;
        };
        // Reject false positives where +0x40 already points to a model list (i.e. +0x50 is actually LOD2).
        if let Ok(prev_ptr) = rd64(virt, o + 0x40) {
            if (VIRT_BASE..PHYS_BASE).contains(&prev_ptr)
                && read_lod_models(virt, prev_ptr).is_some()
            {
                continue;
            }
        }
        if !models
            .iter()
            .all(|&mo| model_geometry_list(virt, phys, mo).is_some())
        {
            continue;
        }
        let sg_ptr = rd64(virt, o + 0x10).unwrap_or(1);
        if sg_ptr != 0 && voff_opt(sg_ptr, virt.len()).is_none() {
            continue;
        }
        let Ok(mut d) = decode_single_drawable_at(virt, phys, o, is_z_up) else {
            continue;
        };
        if d.geometries.is_empty() {
            continue;
        }
        if d.shaders.is_empty() && sg_ptr == 0 {
            if let Some((ref sh, ref ez, ref et)) = first_shaders {
                d.shaders = sh.clone();
                d.embedded_ztd = ez.clone();
                d.embedded_textures = et.clone();
            }
        } else if first_shaders.is_none() && !d.shaders.is_empty() {
            first_shaders = Some((
                d.shaders.clone(),
                d.embedded_ztd.clone(),
                d.embedded_textures.clone(),
            ));
        }
        out.push(d);
    }
    Ok(out)
}

/// Returns `(DecodedGeometry, used_retail_layout)`.
fn decode_geometry(
    virt: &[u8],
    phys: &[u8],
    go: usize,
    shader_index: usize,
) -> AssetResult<(DecodedGeometry, bool)> {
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

    let vdata = &phys[vb_phys_off..];
    if vdata.len() < 0x80 {
        return Err(AssetError::InvalidFormat(
            "vertex graphics header truncated".into(),
        ));
    }

    // Index descriptor + clustered meshlet index decode.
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

    let layout_vcount = (rd32(virt, lo + 0x138)? >> 10) as usize;
    let vb_vcount = rd32(virt, vb_off + 0x08).unwrap_or(0) as usize;
    let vertex_count = if layout_vcount > 0 && layout_vcount <= MAX_VERTICES {
        layout_vcount
    } else if vb_vcount > 0 && vb_vcount <= MAX_VERTICES {
        vb_vcount
    } else {
        return Err(AssetError::InvalidFormat("invalid vertex count".into()));
    };

    let ib_declared_len = (rd32(virt, ib_off + 0x08).unwrap_or(0) as usize)
        .saturating_mul((rd16(virt, ib_off + 0x0C).unwrap_or(0) & 0xFFF) as usize);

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
    if cluster_count == 0 || total_index_bytes > idata.len() {
        return Err(AssetError::InvalidFormat(
            "index graphics buffer truncated".into(),
        ));
    }

    let wide_refs = ref_count > 0
        && ib_declared_len >= ref_base.saturating_add(ref_count.saturating_mul(4))
        && ref_base
            .checked_add(ref_count.saturating_mul(4))
            .is_some_and(|e| e <= idata.len())
        && ib_declared_len <= idata.len();

    let read_ref = |idx: usize| -> AssetResult<u32> {
        if wide_refs {
            rd32(idata, ref_base + idx * 4)
        } else {
            Ok(rd16(idata, ref_base + idx * 2)? as u32)
        }
    };

    // Detect legacy explicit cluster IDs (bits 21..31 non-zero) vs retail wrapping (u16 v_start @ +4, u16 t_start @ +6).
    let mut has_explicit_cluster_id = false;
    for ti in 0..tri_count {
        let tw = rd32(idata, tri_base + ti * 4)?;
        if ((tw >> 21) & 0x7FF) != 0 {
            has_explicit_cluster_id = true;
            break;
        }
    }

    let index_cap = tri_count
        .checked_mul(3)
        .ok_or_else(|| AssetError::InvalidFormat("triangle index allocation overflow".into()))?;
    let mut indices = Vec::with_capacity(index_cap);

    if has_explicit_cluster_id {
        let mut cluster_ref_starts = Vec::with_capacity(cluster_count);
        let mut running_ref = 0usize;
        for ci in 0..cluster_count {
            let explicit_start = rd32(idata, cluster_base + ci * 16)? as usize;
            let start = if ci == 0 || explicit_start < ref_count {
                explicit_start
            } else {
                running_ref
            };
            cluster_ref_starts.push(start);
            running_ref = running_ref.max(start);
        }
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
                let gv = read_ref(rbase + local)?;
                if gv as usize >= vertex_count {
                    return Err(AssetError::InvalidFormat(
                        "triangle vertex index out of bounds".into(),
                    ));
                }
                indices.push(gv);
            }
        }
    } else {
        let mut starts = Vec::with_capacity(cluster_count);
        let mut last = (0usize, 0usize);
        for ci in 0..cluster_count {
            let co = cluster_base + ci * 16;
            let mut v_start = rd16(idata, co + 4)? as usize;
            let mut t_start = rd16(idata, co + 6)? as usize;
            while v_start < last.0 {
                v_start += 1 << 16;
            }
            while t_start < last.1 {
                t_start += 1 << 16;
            }
            starts.push((v_start, t_start));
            last = (v_start, t_start);
        }
        for ci in 0..cluster_count {
            let (vb0, t0) = starts[ci];
            let (vb1, t1) = if ci + 1 < cluster_count {
                starts[ci + 1]
            } else {
                (ref_count, tri_count)
            };
            if t0 > t1 || t1 > tri_count || vb0 > vb1 || vb1 > ref_count {
                return Err(AssetError::InvalidFormat(
                    "meshlet bounds out of range".into(),
                ));
            }
            for ti in t0..t1 {
                let tw = rd32(idata, tri_base + ti * 4)?;
                for local in [
                    (tw & 0x7F) as usize,
                    ((tw >> 7) & 0x7F) as usize,
                    ((tw >> 14) & 0x7F) as usize,
                ] {
                    if local >= vb1 - vb0 {
                        return Err(AssetError::InvalidFormat(
                            "meshlet local index out of range".into(),
                        ));
                    }
                    let gv = read_ref(vb0 + local)?;
                    if gv as usize >= vertex_count {
                        return Err(AssetError::InvalidFormat(
                            "triangle vertex index out of bounds".into(),
                        ));
                    }
                    indices.push(gv);
                }
            }
        }
    }

    // Attempt retail declaration-table vertex decode first; fall back to legacy 16-descriptor table.
    let psize_decl = virt[lo + 0xD0];
    let pty_decl = virt[lo + 0x104];
    let mut used_retail = false;

    let (positions, normals, uvs, joints, weights) = match (psize_decl, pty_decl) {
        (8, 0x10) | (12, 6) => {
            used_retail = true;
            let pos = decode_positions_retail(virt, vdata, lo, vertex_count, psize_decl, pty_decl)?;
            let nrm = decode_normals_retail(virt, vdata, lo, vertex_count).unwrap_or_default();
            let uv = decode_uvs_retail(virt, vdata, lo, vertex_count).unwrap_or_default();
            let (j, w) = decode_skin_retail(virt, vdata, lo, vertex_count).unwrap_or_default();
            (pos, nrm, uv, j, w)
        }
        _ => {
            let (pos, nrm, uv) = decode_vertices_legacy(virt, vdata, lo, vertex_count)?;
            (pos, nrm, uv, Vec::new(), Vec::new())
        }
    };

    let rigid_bone_index = compute_rigid_bone(&joints, &weights);

    Ok((
        DecodedGeometry {
            positions,
            normals,
            uvs,
            indices,
            shader_index,
            joints,
            weights,
            rigid_bone_index,
        },
        used_retail,
    ))
}

fn decode_positions_retail(
    virt: &[u8],
    vdata: &[u8],
    decl: usize,
    n: usize,
    psize: u8,
    pty: u8,
) -> AssetResult<Vec<[f32; 3]>> {
    let pos_off = rd32(virt, decl)? as usize;
    let need = n
        .checked_mul(psize as usize)
        .and_then(|b| pos_off.checked_add(b))
        .ok_or_else(|| AssetError::InvalidFormat("vertex position overflow".into()))?;
    if need > vdata.len() {
        return Err(AssetError::InvalidFormat(
            "vertex position buffer truncated".into(),
        ));
    }
    let mut positions = Vec::with_capacity(n);
    match (psize, pty) {
        (8, 0x10) => {
            let o = [
                rdf32(vdata, 0x60)?,
                rdf32(vdata, 0x64)?,
                rdf32(vdata, 0x68)?,
            ];
            let s = [
                rdf32(vdata, 0x70)?,
                rdf32(vdata, 0x74)?,
                rdf32(vdata, 0x78)?,
            ];
            let order: [usize; 3] = match rd32(vdata, 0x6C)? {
                0 => [2, 1, 0],
                1 => [1, 2, 0],
                2 => [0, 1, 2],
                m => {
                    return Err(AssetError::Unverified(format!(
                        "unknown quantized position axis order {m}"
                    )));
                }
            };
            for i in 0..n {
                let q = rd64(vdata, pos_off + i * 8)?;
                let f = [
                    ((q >> 8) & 0xFF_FFFF) as f32,
                    ((((q >> 32) & 0xFFFF) << 8) | (q & 0xFF)) as f32,
                    (q >> 48) as f32,
                ];
                let v = [f[0] * s[0] + o[0], f[1] * s[1] + o[1], f[2] * s[2] + o[2]];
                let p = [v[order[0]], v[order[1]], v[order[2]]];
                if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
                    return Err(AssetError::InvalidFormat(
                        "non-finite quantized vertex position".into(),
                    ));
                }
                positions.push(p);
            }
        }
        (12, 6) => {
            for i in 0..n {
                let o = pos_off + i * 12;
                let p = [rdf32(vdata, o)?, rdf32(vdata, o + 4)?, rdf32(vdata, o + 8)?];
                if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
                    return Err(AssetError::InvalidFormat(
                        "non-finite float3 vertex position".into(),
                    ));
                }
                positions.push(p);
            }
        }
        _ => {
            return Err(AssetError::Unverified(
                "unsupported retail position format".into(),
            ));
        }
    }
    Ok(positions)
}

fn decode_normals_retail(
    virt: &[u8],
    vdata: &[u8],
    decl: usize,
    n: usize,
) -> AssetResult<Vec<[f32; 3]>> {
    let size = virt[decl + 0xD0 + 4];
    let ty = virt[decl + 0x104 + 4];
    if size == 0 {
        return Ok(Vec::new());
    }
    let at = rd32(virt, decl + 4 * 4)? as usize;
    let need = n
        .checked_mul(size as usize)
        .and_then(|b| at.checked_add(b))
        .ok_or_else(|| AssetError::InvalidFormat("normal buffer overflow".into()))?;
    if need > vdata.len() {
        return Ok(Vec::new());
    }
    let field = |w: u32, k: u32, bits: u32| {
        ((w >> (bits * k)) & ((1 << bits) - 1)) as f32 / ((1 << bits) - 1) as f32 * 2.0 - 1.0
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let v = match (size, ty) {
            (4, 0x29) => {
                let w = rd32(vdata, at + i * 4)?;
                let bits = if (w >> 31) == 1 { 10 } else { 8 };
                let (x, y) = (field(w, 0, bits), field(w, 1, bits));
                let z = 1.0 - x.abs() - y.abs();
                let fold = (-z).max(0.0);
                [x - fold.copysign(x), y - fold.copysign(y), z]
            }
            (4, 0x18) => {
                let w = rd32(vdata, at + i * 4)?;
                [field(w, 0, 10), field(w, 1, 10), field(w, 2, 10)]
            }
            (12, 6) => [
                rdf32(vdata, at + i * 12)?,
                rdf32(vdata, at + i * 12 + 4)?,
                rdf32(vdata, at + i * 12 + 8)?,
            ],
            _ => return Ok(Vec::new()),
        };
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if len > 1e-6 && len.is_finite() {
            out.push([v[0] / len, v[1] / len, v[2] / len]);
        } else {
            out.push([0.0, 0.0, 1.0]);
        }
    }
    Ok(out)
}

fn decode_uvs_retail(
    virt: &[u8],
    vdata: &[u8],
    decl: usize,
    n: usize,
) -> AssetResult<Vec<[f32; 2]>> {
    let s = 28usize;
    let size = virt[decl + 0xD0 + s];
    let ty = virt[decl + 0x104 + s];
    if size == 0 {
        return Ok(Vec::new());
    }
    let at = rd32(virt, decl + s * 4)? as usize;
    let need = n
        .checked_mul(size as usize)
        .and_then(|b| at.checked_add(b))
        .ok_or_else(|| AssetError::InvalidFormat("UV buffer overflow".into()))?;
    if need > vdata.len() {
        return Ok(Vec::new());
    }
    let mut out = Vec::with_capacity(n);
    match (size, ty) {
        (4, 0x26) => {
            for i in 0..n {
                let u = rdi16(vdata, at + i * 4)? as f32 / 8192.0;
                let v = rdi16(vdata, at + i * 4 + 2)? as f32 / 8192.0;
                out.push([u, v]);
            }
        }
        (8, 0x10) => {
            for i in 0..n {
                out.push([rdf32(vdata, at + i * 8)?, rdf32(vdata, at + i * 8 + 4)?]);
            }
        }
        _ => return Ok(Vec::new()),
    }
    Ok(out)
}

type SkinStreams = (Vec<[u16; 4]>, Vec<[u8; 4]>);
type LegacyVertexStreams = (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>);

fn decode_skin_retail(
    virt: &[u8],
    vdata: &[u8],
    decl: usize,
    n: usize,
) -> AssetResult<SkinStreams> {
    let j_size = virt[decl + 0xD0 + 20];
    let j_ty = virt[decl + 0x104 + 20];
    if j_size == 0 {
        return Ok((Vec::new(), Vec::new()));
    }
    let (width, count) = match (j_size, j_ty) {
        (1, 0x3E) => (1usize, 1usize),
        (2, 0x39) => (2, 1),
        (4, 0x1E) => (1, 4),
        (8, 0x0C) => (2, 4),
        (16, 0x03) => (4, 4),
        _ => return Ok((Vec::new(), Vec::new())),
    };
    let jo = rd32(virt, decl + 20 * 4)? as usize;
    let w_size = virt[decl + 0xD0 + 16];
    let w_ty = virt[decl + 0x104 + 16];
    if !matches!((w_size, w_ty), (0, _) | (4, 0x1C)) {
        return Ok((Vec::new(), Vec::new()));
    }
    let wo = rd32(virt, decl + 16 * 4)? as usize;
    if jo
        .checked_add(n.saturating_mul(j_size as usize))
        .is_none_or(|e| e > vdata.len())
    {
        return Ok((Vec::new(), Vec::new()));
    }
    if w_size != 0
        && wo
            .checked_add(n.saturating_mul(4))
            .is_none_or(|e| e > vdata.len())
    {
        return Ok((Vec::new(), Vec::new()));
    }

    let mut joints = vec![[0u16; 4]; n];
    let mut weights = vec![[0u8; 4]; n];
    for i in 0..n {
        for k in 0..count {
            let w = if w_size == 0 {
                [255u8, 0, 0, 0][k]
            } else {
                vdata[wo + i * 4 + k]
            };
            let at = jo + i * (j_size as usize) + k * width;
            let j = match width {
                1 => vdata[at] as u16,
                2 => rd16(vdata, at)?,
                _ => (rd32(vdata, at)? & 0xFFF) as u16,
            };
            joints[i][k] = if w == 0 { 0 } else { j };
            weights[i][k] = w;
        }
    }
    Ok((joints, weights))
}

fn decode_vertices_legacy(
    virt: &[u8],
    vdata: &[u8],
    lo: usize,
    vertex_count: usize,
) -> AssetResult<LegacyVertexStreams> {
    let mut pos_desc: Option<(u32, usize, usize)> = None;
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

    let (pos_kind, pos_size, pos_off) = pos_desc.ok_or_else(|| {
        AssetError::Unverified(
            "drawable vertex buffer missing recognized position descriptor".into(),
        )
    })?;
    let positions = if pos_size == 12 || pos_kind == 3 {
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

    Ok((positions, normals, uvs))
}

/// Build a valid minimal synthetic `.zdr` resource `(virtual_bytes, physical_bytes)` (a unit pyramid)
/// using format-99 float3 positions and clustered indices.
pub fn build_synthetic_zdr(name: &str) -> (Vec<u8>, Vec<u8>) {
    let verts: [[f32; 3]; 4] = [
        [0.0, 1.0, 0.0],
        [-0.866, -0.5, 0.5],
        [0.866, -0.5, 0.5],
        [0.0, -0.5, -1.0],
    ];
    let tris: [[usize; 3]; 4] = [[0, 1, 2], [0, 2, 3], [0, 3, 1], [1, 3, 2]];

    let mut phys = vec![0u8; 0x200];
    let desc0 = 3u32 | (12u32 << 3) | (0x80u32 << 7);
    phys[0..4].copy_from_slice(&desc0.to_le_bytes());
    for (i, v) in verts.iter().enumerate() {
        let o = 0x80 + i * 12;
        phys[o..o + 4].copy_from_slice(&v[0].to_le_bytes());
        phys[o + 4..o + 8].copy_from_slice(&v[1].to_le_bytes());
        phys[o + 8..o + 12].copy_from_slice(&v[2].to_le_bytes());
    }

    let ib = 0x100usize;
    phys[ib..ib + 4].copy_from_slice(&0x8000_0001u32.to_le_bytes());
    phys[ib + 4..ib + 8].copy_from_slice(&(tris.len() as u32).to_le_bytes());
    phys[ib + 8..ib + 12].copy_from_slice(&(verts.len() as u32).to_le_bytes());
    phys[ib + 12..ib + 16].copy_from_slice(&0u32.to_le_bytes());
    for (i, t) in tris.iter().enumerate() {
        let w = (t[0] as u32) | ((t[1] as u32) << 7) | ((t[2] as u32) << 14);
        let o = ib + 12 + 16 + i * 4;
        phys[o..o + 4].copy_from_slice(&w.to_le_bytes());
    }
    let remap_off = ib + 12 + 16 + tris.len() * 4;
    for i in 0..verts.len() {
        phys[remap_off + i * 2..remap_off + i * 2 + 2].copy_from_slice(&(i as u16).to_le_bytes());
    }

    let mut virt = vec![0u8; 0x500];
    virt[0x2C..0x30].copy_from_slice(&1.2f32.to_le_bytes());
    virt[0x30..0x34].copy_from_slice(&(-1.0f32).to_le_bytes());
    virt[0x34..0x38].copy_from_slice(&(-0.5f32).to_le_bytes());
    virt[0x38..0x3C].copy_from_slice(&(-1.0f32).to_le_bytes());
    virt[0x40..0x44].copy_from_slice(&1.0f32.to_le_bytes());
    virt[0x44..0x48].copy_from_slice(&1.0f32.to_le_bytes());
    virt[0x48..0x4C].copy_from_slice(&0.5f32.to_le_bytes());
    virt[0x50..0x58].copy_from_slice(&(VIRT_BASE + 0x100).to_le_bytes());
    virt[0xA8..0xB0].copy_from_slice(&(VIRT_BASE + 0x480).to_le_bytes());

    virt[0x100..0x108].copy_from_slice(&(VIRT_BASE + 0x120).to_le_bytes());
    virt[0x108..0x10A].copy_from_slice(&1u16.to_le_bytes());
    virt[0x10A..0x10C].copy_from_slice(&1u16.to_le_bytes());
    virt[0x120..0x128].copy_from_slice(&(VIRT_BASE + 0x130).to_le_bytes());

    virt[0x138..0x140].copy_from_slice(&(VIRT_BASE + 0x180).to_le_bytes());
    virt[0x140..0x142].copy_from_slice(&1u16.to_le_bytes());
    virt[0x142..0x144].copy_from_slice(&1u16.to_le_bytes());
    virt[0x180..0x188].copy_from_slice(&(VIRT_BASE + 0x190).to_le_bytes());

    virt[0x198..0x1A0].copy_from_slice(&(VIRT_BASE + 0x240).to_le_bytes());
    virt[0x1D0..0x1D8].copy_from_slice(&(VIRT_BASE + 0x400).to_le_bytes());
    virt[0x220..0x228].copy_from_slice(&(VIRT_BASE + 0x2A0).to_le_bytes());

    virt[0x248..0x24C].copy_from_slice(&(verts.len() as u32).to_le_bytes());
    virt[0x24C..0x24E].copy_from_slice(&12u16.to_le_bytes());
    virt[0x258..0x260].copy_from_slice(&PHYS_BASE.to_le_bytes());
    virt[0x280..0x288].copy_from_slice(&(VIRT_BASE + 0x2A0).to_le_bytes());

    virt[0x2A0..0x2A4].copy_from_slice(&0x80u32.to_le_bytes());
    for sem in [4usize, 28usize] {
        virt[0x2A0 + sem * 4..0x2A0 + sem * 4 + 4].copy_from_slice(&0x80u32.to_le_bytes());
    }
    virt[0x2A0 + 0x138..0x2A0 + 0x13C]
        .copy_from_slice(&(((verts.len() as u32) << 10) | 1).to_le_bytes());

    virt[0x400..0x408].copy_from_slice(&(VIRT_BASE + 0x420).to_le_bytes());
    virt[0x408..0x40A].copy_from_slice(&1u16.to_le_bytes());
    virt[0x40A..0x40C].copy_from_slice(&(tris.len() as u16).to_le_bytes());
    virt[0x40C..0x410].copy_from_slice(&((verts.len() as u32) << 8).to_le_bytes());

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
        let orig_layout_word = virt[0x2A0 + 0x138..0x2A0 + 0x13C].to_vec();
        virt[0x2A0 + 0x138..0x2A0 + 0x13C]
            .copy_from_slice(&((0x005F_FFFFu32 << 10) | 1).to_le_bytes());
        let mut combined = Vec::with_capacity(virt.len() + phys.len());
        combined.extend_from_slice(&virt);
        combined.extend_from_slice(&phys);
        assert!(decode_drawable_or_dict(&combined, virt.len(), false).is_err());

        virt[0x2A0 + 0x138..0x2A0 + 0x13C].copy_from_slice(&orig_layout_word);
        virt[0x408..0x40A].copy_from_slice(&0xFFFFu16.to_le_bytes());
        let mut combined2 = Vec::with_capacity(virt.len() + phys.len());
        combined2.extend_from_slice(&virt);
        combined2.extend_from_slice(&phys);
        assert!(decode_drawable_or_dict(&combined2, virt.len(), false).is_err());
    }
}
