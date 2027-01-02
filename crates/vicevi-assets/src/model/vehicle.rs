//! Full RAGE 9 vehicle assembly engine & multi-source PBR texture resolution chain.
//!
//! Texture resolution order:
//! 1. Embedded texture dictionary inside `.zdr`/`.zft` shader group
//! 2. Companion `.ztd` (`<stem>.ztd`, `<stem>+hi.ztd`, `vehshare.ztd`, etc.)
//! 3. `.ttpf` stores (`data/ttdb/*.ttpf`) using optional `bcpack-tables.bin`
//! 4. Clean neutral gray fallback (never crashes; reports `bcpack_missing` when blocked)

use crate::model::collision::CollisionOverlayData;
use crate::model::drawable::{
    DecodedBone, DecodedDrawable, DecodedGeometry, DecodedJointLimit, EmbeddedTexture, ShaderRole,
};
use crate::model::glb::{
    encode_scene_glb, GlbImage, GlbMaterial, GlbNodeData, GlbPrimitiveData, GlbSceneInput,
    ModelSummary,
};
use crate::texture::codec::encode_png_rgba;
use crate::texture::ttpf::{BcPackTables, TtpfStore};
use crate::texture::ztd::ZtdDictionary;
use crate::{base64_encode, AssetError, AssetResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use vicevi_rpf9::{joaat, name64};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureSourceKind {
    Embedded,
    CompanionZtd,
    Ttpf,
    Fallback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoneCategory {
    Door,
    Hood,
    Trunk,
    Wheel,
    Extra,
    Chassis,
    Other,
}

impl BoneCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Door => "door",
            Self::Hood => "hood",
            Self::Trunk => "trunk",
            Self::Wheel => "wheel",
            Self::Extra => "extra",
            Self::Chassis => "chassis",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PaintRecipe {
    #[default]
    Metallic,
    Matte,
    Pearlescent,
    Chrome,
    TwoTone,
    Livery,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioBoneInfo {
    pub index: usize,
    pub name: String,
    pub parent: Option<usize>,
    pub category: BoneCategory,
    pub articulation_axis: Option<String>,
    pub min_angle_deg: f32,
    pub max_angle_deg: f32,
    pub default_angle_deg: f32,
    pub local_pos: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioPartInfo {
    pub id: String,
    pub name: String,
    pub bone_name: Option<String>,
    pub category: BoneCategory,
    pub default_visible: bool,
    pub triangle_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioTextureLink {
    pub slot: String, // "diffuse" | "normal" | "roughness"
    pub source: TextureSourceKind,
    pub texture_name: String,
    pub archive_path: Option<String>,
    pub entry_name64_hex: Option<String>,
    pub entry_type_id: Option<u8>,
    pub entry_display_name: Option<String>,
    pub texture_index: Option<usize>,
    pub bcpack_blocked: bool,
    pub editable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioMaterialInfo {
    pub index: usize,
    pub name: String,
    pub role: String,
    pub diffuse_source: TextureSourceKind,
    pub normal_source: TextureSourceKind,
    pub roughness_source: TextureSourceKind,
    pub diffuse_name: Option<String>,
    pub bcpack_blocked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diffuse_link: Option<StudioTextureLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_link: Option<StudioTextureLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roughness_link: Option<StudioTextureLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioLiveryInfo {
    pub id: String,
    pub name: String,
    pub png_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioRimInfo {
    pub id: String,
    pub name: String,
    pub archive_path: String,
    pub entry_name64_hex: String,
    pub type_id: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TextureResolutionReport {
    pub embedded: usize,
    pub companion_ztd: usize,
    pub ttpf: usize,
    pub fallback: usize,
    pub bcpack_blocked: usize,
}

impl TextureResolutionReport {
    fn record(&mut self, src: TextureSourceKind, blocked: bool) {
        match src {
            TextureSourceKind::Embedded => self.embedded += 1,
            TextureSourceKind::CompanionZtd => self.companion_ztd += 1,
            TextureSourceKind::Ttpf => self.ttpf += 1,
            TextureSourceKind::Fallback => self.fallback += 1,
        }
        if blocked {
            self.bcpack_blocked += 1;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RimOverrideSpec {
    pub id: String,
    pub name: String,
    pub archive_path: String,
    pub entry_name64_hex: String,
    pub type_id: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehicleExportOptions {
    /// `"raw"` (untouched source pose/paint) or `"assembled"` (pose, hidden parts, paint, livery, rims baked in).
    pub mode: String,
    #[serde(default)]
    pub lod_index: u8,
    #[serde(default)]
    pub use_hi_variant: bool,
    #[serde(default)]
    pub bone_angles_deg: HashMap<String, f32>,
    #[serde(default)]
    pub hidden_parts: Vec<String>,
    #[serde(default)]
    pub paint_recipe: PaintRecipe,
    #[serde(default = "default_primary_hex")]
    pub primary_hex: String,
    #[serde(default = "default_secondary_hex")]
    pub secondary_hex: String,
    #[serde(default = "default_pearl_hex")]
    pub pearlescent_hex: String,
    #[serde(default)]
    pub livery_id: Option<String>,
    #[serde(default)]
    pub rim_override: Option<RimOverrideSpec>,
}

fn default_primary_hex() -> String {
    "#d8e32f".into()
}
fn default_secondary_hex() -> String {
    "#18181b".into()
}
fn default_pearl_hex() -> String {
    "#ff4fd8".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehicleStudioPayload {
    pub summary: ModelSummary,
    pub glb_base64: String,
    pub available_lods: Vec<u8>,
    pub active_lod: u8,
    pub has_hi_variant: bool,
    pub using_hi_variant: bool,
    pub is_vehicle: bool,
    pub bones: Vec<StudioBoneInfo>,
    pub parts: Vec<StudioPartInfo>,
    pub materials: Vec<StudioMaterialInfo>,
    pub liveries: Vec<StudioLiveryInfo>,
    pub available_rims: Vec<StudioRimInfo>,
    pub active_rim_id: Option<String>,
    pub bcpack_missing: bool,
    pub bcpack_missing_count: usize,
    pub texture_sources: TextureResolutionReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collision: Option<CollisionOverlayData>,
}

#[derive(Debug, Clone)]
pub struct ResolvedTexture {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub source: TextureSourceKind,
    pub label: String,
    pub bcpack_blocked: bool,
    pub archive_path: Option<String>,
    pub entry_name64_hex: Option<String>,
    pub entry_type_id: Option<u8>,
    pub entry_display_name: Option<String>,
    pub texture_index: Option<usize>,
    pub editable: bool,
}

pub struct CompanionZtd {
    pub name: String,
    pub dict: ZtdDictionary,
    pub data: Vec<u8>,
    pub archive_path: Option<String>,
    pub entry_name64_hex: Option<String>,
    pub entry_type_id: Option<u8>,
}

pub struct TtpfCatalogSource {
    pub disk_path: PathBuf,
    pub archive_path: String,
    pub entry_name64_hex: String,
    pub staged_bytes: Option<Vec<u8>>,
}

#[derive(Default)]
pub struct TextureCatalog {
    pub embedded: Vec<EmbeddedTexture>,
    pub companions: Vec<CompanionZtd>,
    pub ttpf_paths: Vec<PathBuf>,
    pub ttpf_sources: Vec<TtpfCatalogSource>,
}

impl TextureCatalog {
    pub fn add_embedded(&mut self, textures: &[EmbeddedTexture]) {
        self.embedded.extend(textures.iter().cloned());
    }

    pub fn add_companion_ztd(
        &mut self,
        name: impl Into<String>,
        dict: ZtdDictionary,
        data: Vec<u8>,
    ) {
        self.companions.push(CompanionZtd {
            name: name.into(),
            dict,
            data,
            archive_path: None,
            entry_name64_hex: None,
            entry_type_id: Some(5),
        });
    }

    pub fn add_companion_ztd_with_source(
        &mut self,
        name: impl Into<String>,
        dict: ZtdDictionary,
        data: Vec<u8>,
        archive_path: String,
        entry_name64_hex: String,
        entry_type_id: u8,
    ) {
        self.companions.push(CompanionZtd {
            name: name.into(),
            dict,
            data,
            archive_path: Some(archive_path),
            entry_name64_hex: Some(entry_name64_hex),
            entry_type_id: Some(entry_type_id),
        });
    }

    pub fn add_ttpf_paths(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        self.ttpf_paths.extend(paths);
    }

    pub fn add_ttpf_source(&mut self, source: TtpfCatalogSource) {
        self.ttpf_sources.push(source);
    }

    fn name_matches(tex_name: &str, hash64: u64, hint: Option<&str>) -> bool {
        let lower = tex_name.to_ascii_lowercase();
        let stem = lower.rsplit('/').next().unwrap_or(&lower);
        let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s);
        if name64(&lower) == hash64 || name64(stem) == hash64 {
            return true;
        }
        if let Some(h) = hint {
            let hl = h.to_ascii_lowercase();
            if lower == hl || stem == hl {
                return true;
            }
        }
        false
    }

    /// Resolve a shader texture through: Embedded → Companion `.ztd` → `.ttpf` → neutral gray Fallback.
    pub fn resolve(
        &self,
        hash64: u64,
        name_hint: Option<&str>,
        bcpack_tables: Option<&BcPackTables>,
    ) -> ResolvedTexture {
        // 1. Embedded texture dictionary inside .zdr/.zft
        for (idx, tex) in self.embedded.iter().enumerate() {
            if Self::name_matches(&tex.name, hash64, name_hint)
                || name_hint.is_some_and(|h| joaat(h.to_ascii_lowercase().as_bytes()) == tex.hash)
            {
                return ResolvedTexture {
                    rgba: tex.rgba.clone(),
                    width: tex.width,
                    height: tex.height,
                    source: TextureSourceKind::Embedded,
                    label: tex.name.clone(),
                    bcpack_blocked: false,
                    archive_path: None,
                    entry_name64_hex: None,
                    entry_type_id: None,
                    entry_display_name: None,
                    texture_index: Some(idx),
                    editable: false,
                };
            }
        }

        // 2. Companion .ztd dictionaries (<stem>.ztd, +hi.ztd, vehshare.ztd)
        for comp in &self.companions {
            for tex in &comp.dict.textures {
                let matched = Self::name_matches(&tex.name, hash64, name_hint)
                    || name_hint
                        .is_some_and(|h| joaat(h.to_ascii_lowercase().as_bytes()) == tex.hash);
                if matched {
                    if let Ok(rgba) = comp.dict.decode_rgba(&comp.data, tex.index) {
                        return ResolvedTexture {
                            rgba,
                            width: tex.width as u32,
                            height: tex.height as u32,
                            source: TextureSourceKind::CompanionZtd,
                            label: tex.name.clone(),
                            bcpack_blocked: false,
                            archive_path: comp.archive_path.clone(),
                            entry_name64_hex: comp.entry_name64_hex.clone(),
                            entry_type_id: comp.entry_type_id,
                            entry_display_name: Some(comp.name.clone()),
                            texture_index: Some(tex.index),
                            editable: true,
                        };
                    }
                }
            }
        }

        // 3. `.ttpf` texture stores (with optional BCPack tables and staged overrides)
        let mut bcpack_blocked = false;
        let mut blocked_link: Option<(String, String, String, usize)> = None;
        for src in &self.ttpf_sources {
            let store = if let Some(ref staged) = src.staged_bytes {
                let Ok(s) = TtpfStore::from_bytes(staged.clone()) else {
                    continue;
                };
                s
            } else {
                let Ok(s) = TtpfStore::open(&src.disk_path) else {
                    continue;
                };
                s
            };
            let Ok(texs) = store.textures() else {
                continue;
            };
            if let Some((tidx, tex)) = texs.iter().enumerate().find(|(_, t)| t.hash == hash64) {
                let is_editable = !store.has_bcpack_chunks()
                    && store.file_len() <= TtpfStore::MAX_EDITABLE_TTPF_BYTES;
                let disp = src
                    .archive_path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&src.archive_path)
                    .to_string();
                match store.decode_texture_rgba(tex, bcpack_tables) {
                    Ok(rgba) => {
                        return ResolvedTexture {
                            rgba,
                            width: tex.width,
                            height: tex.height,
                            source: TextureSourceKind::Ttpf,
                            label: name_hint
                                .map(str::to_string)
                                .unwrap_or_else(|| format!("0x{hash64:016x}")),
                            bcpack_blocked: false,
                            archive_path: Some(src.archive_path.clone()),
                            entry_name64_hex: Some(src.entry_name64_hex.clone()),
                            entry_type_id: Some(0xFF),
                            entry_display_name: Some(disp),
                            texture_index: Some(tidx),
                            editable: is_editable,
                        };
                    }
                    Err(e) => {
                        let msg = e.to_string().to_ascii_lowercase();
                        if msg.contains("bcpack") {
                            bcpack_blocked = true;
                            blocked_link = Some((
                                src.archive_path.clone(),
                                src.entry_name64_hex.clone(),
                                disp,
                                tidx,
                            ));
                            break;
                        }
                    }
                }
            }
        }
        if !bcpack_blocked {
            for path in &self.ttpf_paths {
                let Ok(store) = TtpfStore::open(path) else {
                    continue;
                };
                let Ok(texs) = store.textures() else {
                    continue;
                };
                if let Some((tidx, tex)) = texs.iter().find(|t| t.hash == hash64).map(|t| {
                    let i = texs.iter().position(|x| x.hash == t.hash).unwrap_or(0);
                    (i, t)
                }) {
                    let is_editable = !store.has_bcpack_chunks()
                        && store.file_len() <= TtpfStore::MAX_EDITABLE_TTPF_BYTES;
                    match store.decode_texture_rgba(tex, bcpack_tables) {
                        Ok(rgba) => {
                            return ResolvedTexture {
                                rgba,
                                width: tex.width,
                                height: tex.height,
                                source: TextureSourceKind::Ttpf,
                                label: name_hint
                                    .map(str::to_string)
                                    .unwrap_or_else(|| format!("0x{hash64:016x}")),
                                bcpack_blocked: false,
                                archive_path: None,
                                entry_name64_hex: None,
                                entry_type_id: Some(0xFF),
                                entry_display_name: path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .map(str::to_string),
                                texture_index: Some(tidx),
                                editable: is_editable,
                            };
                        }
                        Err(e) => {
                            let msg = e.to_string().to_ascii_lowercase();
                            if msg.contains("bcpack") {
                                bcpack_blocked = true;
                                break;
                            }
                        }
                    }
                }
            }
        }

        // 4. Clean neutral gray fallback (still exposes linked BCPack .ttpf for inspection if known)
        let (w, h) = (8u32, 8u32);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            rgba.extend_from_slice(&[168, 172, 180, 255]);
        }
        let (ap, hx, disp, tidx) = match blocked_link {
            Some((a, h, d, i)) => (Some(a), Some(h), Some(d), Some(i)),
            None => (None, None, None, None),
        };
        ResolvedTexture {
            rgba,
            width: w,
            height: h,
            source: TextureSourceKind::Fallback,
            label: name_hint
                .map(str::to_string)
                .unwrap_or_else(|| format!("0x{hash64:016x}")),
            bcpack_blocked,
            archive_path: ap,
            entry_name64_hex: hx,
            entry_type_id: tidx.map(|_| 0xFF),
            entry_display_name: disp,
            texture_index: tidx,
            editable: false,
        }
    }

    /// Detect liveries inside companion `.ztd` dictionaries by naming convention.
    pub fn detect_liveries(&self) -> Vec<(StudioLiveryInfo, Vec<u8>, u32, u32)> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for comp in &self.companions {
            for tex in &comp.dict.textures {
                let lower = tex.name.to_ascii_lowercase();
                let is_livery = lower.contains("livery")
                    || lower.contains("sign_")
                    || lower.contains("decal")
                    || lower.contains("paintjob")
                    || lower.contains("stripe");
                if !is_livery || !seen.insert(lower.clone()) {
                    continue;
                }
                if let Ok(rgba) = comp.dict.decode_rgba(&comp.data, tex.index) {
                    if let Ok(png) = encode_png_rgba(&rgba, tex.width as u32, tex.height as u32) {
                        out.push((
                            StudioLiveryInfo {
                                id: tex.name.clone(),
                                name: tex.name.clone(),
                                png_base64: base64_encode(&png),
                            },
                            rgba,
                            tex.width as u32,
                            tex.height as u32,
                        ));
                    }
                }
            }
        }
        out
    }
}

/// Convert grayscale BC4/roughness RGBA bytes to a glTF `metallicRoughnessTexture`
/// (`R = 255`, `G = roughness`, `B = metallic_const`, `A = 255`).
pub fn pack_roughness_to_gltf_mr(rgba: &[u8], w: u32, h: u32, metallic_const: u8) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    for (dst, src) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(rgba.as_chunks::<4>().0.iter())
    {
        dst[0] = 255;
        dst[1] = src[0];
        dst[2] = metallic_const;
        dst[3] = 255;
    }
    out
}

/// Alpha-composite a livery overlay over a paint-tinted base texture (nearest-neighbor resize).
pub fn composite_livery_over_albedo(
    base_rgba: &[u8],
    bw: u32,
    bh: u32,
    livery_rgba: &[u8],
    lw: u32,
    lh: u32,
    paint_rgb: [u8; 3],
) -> Vec<u8> {
    let mut out = vec![0u8; (bw * bh * 4) as usize];
    if bw == 0 || bh == 0 {
        return out;
    }
    for y in 0..bh {
        for x in 0..bw {
            let bi = ((y * bw + x) * 4) as usize;
            let (br, bg, bb) = if bi + 3 < base_rgba.len() {
                (
                    (base_rgba[bi] as f32 / 255.0) * (paint_rgb[0] as f32 / 255.0),
                    (base_rgba[bi + 1] as f32 / 255.0) * (paint_rgb[1] as f32 / 255.0),
                    (base_rgba[bi + 2] as f32 / 255.0) * (paint_rgb[2] as f32 / 255.0),
                )
            } else {
                (
                    paint_rgb[0] as f32 / 255.0,
                    paint_rgb[1] as f32 / 255.0,
                    paint_rgb[2] as f32 / 255.0,
                )
            };
            let (mut r, mut g, mut b) = (br, bg, bb);
            if lw > 0 && lh > 0 {
                let lx = (x * lw) / bw;
                let ly = (y * lh) / bh;
                let li = ((ly * lw + lx) * 4) as usize;
                if li + 3 < livery_rgba.len() {
                    let a = livery_rgba[li + 3] as f32 / 255.0;
                    r = (livery_rgba[li] as f32 / 255.0) * a + r * (1.0 - a);
                    g = (livery_rgba[li + 1] as f32 / 255.0) * a + g * (1.0 - a);
                    b = (livery_rgba[li + 2] as f32 / 255.0) * a + b * (1.0 - a);
                }
            }
            out[bi] = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
            out[bi + 1] = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
            out[bi + 2] = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
            out[bi + 3] = 255;
        }
    }
    out
}

pub fn classify_bone_category(name: &str) -> BoneCategory {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("door_") || lower.contains("_door") {
        BoneCategory::Door
    } else if lower == "bonnet" || lower.contains("hood") {
        BoneCategory::Hood
    } else if lower == "boot" || lower.contains("trunk") || lower.contains("tailgate") {
        BoneCategory::Trunk
    } else if lower.starts_with("wheel_") || lower == "wheel" || lower.contains("rim") {
        BoneCategory::Wheel
    } else if lower.starts_with("extra_")
        || lower.contains("spoiler")
        || lower.contains("wing")
        || lower.contains("bumper")
        || lower.contains("skirt")
        || lower.contains("scoop")
        || lower.contains("rollcage")
    {
        BoneCategory::Extra
    } else if lower == "chassis" || lower == "bodyshell" {
        BoneCategory::Chassis
    } else {
        BoneCategory::Other
    }
}

pub fn detect_is_vehicle(drawables: &[DecodedDrawable]) -> bool {
    let mut has_wheel = false;
    let mut has_body_part = false;
    let mut has_vehicle_shader = false;
    for d in drawables {
        for b in &d.bones {
            match classify_bone_category(&b.name) {
                BoneCategory::Wheel => has_wheel = true,
                BoneCategory::Door
                | BoneCategory::Hood
                | BoneCategory::Trunk
                | BoneCategory::Chassis => {
                    has_body_part = true;
                }
                _ => {}
            }
        }
        for s in &d.shaders {
            if matches!(
                s.role,
                ShaderRole::Paint
                    | ShaderRole::PaintSecondary
                    | ShaderRole::Glass
                    | ShaderRole::Wheel
            ) {
                has_vehicle_shader = true;
            }
        }
    }
    has_wheel || (has_body_part && has_vehicle_shader)
}

fn build_studio_bones(
    bones: &[DecodedBone],
    joint_limits: &[DecodedJointLimit],
) -> Vec<StudioBoneInfo> {
    bones
        .iter()
        .map(|b| {
            let category = classify_bone_category(&b.name);
            let lower = b.name.to_ascii_lowercase();
            let (mut axis, mut min_deg, mut max_deg) = match category {
                BoneCategory::Door => {
                    let left = lower.contains("dside") || b.translation[0] < 0.0;
                    if left {
                        (Some("z".to_string()), 0.0, -65.0)
                    } else {
                        (Some("z".to_string()), 0.0, 65.0)
                    }
                }
                BoneCategory::Hood => (Some("x".to_string()), 0.0, 52.0),
                BoneCategory::Trunk => (Some("x".to_string()), 0.0, -58.0),
                BoneCategory::Wheel if lower.ends_with("_lf") || lower.ends_with("_rf") => {
                    (Some("z".to_string()), -30.0, 30.0)
                }
                _ => (None, 0.0, 0.0),
            };

            if let Some(lim) = joint_limits.iter().find(|l| l.bone_hash == b.hash) {
                if let Some(ch) = lim.turn_axes.chars().next() {
                    let idx = match ch {
                        'x' => 0,
                        'y' => 1,
                        _ => 2,
                    };
                    let mn = lim.turn_min[idx].to_degrees();
                    let mx = lim.turn_max[idx].to_degrees();
                    if (mx - mn).abs() > 1.0 && mn.is_finite() && mx.is_finite() {
                        axis = Some(ch.to_string());
                        min_deg = mn;
                        max_deg = mx;
                    }
                }
            }

            StudioBoneInfo {
                index: b.index,
                name: b.name.clone(),
                parent: b.parent,
                category,
                articulation_axis: axis,
                min_angle_deg: min_deg,
                max_angle_deg: max_deg,
                default_angle_deg: 0.0,
                local_pos: b.translation,
            }
        })
        .collect()
}

fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(216);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(227);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(47);
        [r, g, b]
    } else {
        [216, 227, 47]
    }
}

fn srgb_to_linear(c: u8) -> f32 {
    let x = c as f32 / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (ax, ay, az, aw) = (a[0], a[1], a[2], a[3]);
    let (bx, by, bz, bw) = (b[0], b[1], b[2], b[3]);
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn axis_angle_quat(axis: &str, deg: f32) -> [f32; 4] {
    let half = deg.to_radians() * 0.5;
    let (s, c) = half.sin_cos();
    match axis {
        "x" => [s, 0.0, 0.0, c],
        "y" => [0.0, s, 0.0, c],
        _ => [0.0, 0.0, s, c],
    }
}

fn transform_point_inv_bind(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

fn transform_normal_inv_bind(m: &[f32; 16], n: [f32; 3]) -> [f32; 3] {
    let v = [
        m[0] * n[0] + m[4] * n[1] + m[8] * n[2],
        m[1] * n[0] + m[5] * n[1] + m[9] * n[2],
        m[2] * n[0] + m[6] * n[1] + m[10] * n[2],
    ];
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-6 && len.is_finite() {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        n
    }
}

fn wheel_radius_from_geoms(geoms: &[&GlbPrimitiveData]) -> f32 {
    let mut rmax = 0.0f32;
    for g in geoms {
        for p in &g.positions {
            rmax = rmax.max((p[1] * p[1] + p[2] * p[2]).sqrt());
        }
    }
    if rmax > 0.08 && rmax.is_finite() {
        rmax
    } else {
        0.34
    }
}

fn wheel_radius_from_drawable(d: &DecodedDrawable) -> f32 {
    let mut rmax = 0.0f32;
    for g in &d.geometries {
        for p in &g.positions {
            rmax = rmax.max((p[1] * p[1] + p[2] * p[2]).sqrt());
        }
    }
    if rmax > 0.08 && rmax.is_finite() {
        rmax
    } else {
        0.34
    }
}

fn scaled_rim_primitives(
    rim: &DecodedDrawable,
    target_radius: f32,
    mirror_x: bool,
    material_offset: usize,
) -> Vec<GlbPrimitiveData> {
    let rim_radius = wheel_radius_from_drawable(rim);
    let scale = target_radius / rim_radius;
    let sx = if mirror_x { -scale } else { scale };
    rim.geometries
        .iter()
        .filter(|g| !g.positions.is_empty() && !g.indices.is_empty())
        .map(|g| {
            let positions = g
                .positions
                .iter()
                .map(|p| [p[0] * sx, p[1] * scale, p[2] * scale])
                .collect();
            let normals = g
                .normals
                .iter()
                .map(|n| [if mirror_x { -n[0] } else { n[0] }, n[1], n[2]])
                .collect();
            let mut indices = g.indices.clone();
            if mirror_x {
                for tri in indices.as_chunks_mut::<3>().0 {
                    tri.swap(1, 2);
                }
            }
            let mat_idx = if g.shader_index < rim.shaders.len() {
                Some(material_offset + g.shader_index)
            } else if !rim.shaders.is_empty() {
                Some(material_offset)
            } else {
                None
            };
            GlbPrimitiveData {
                positions,
                normals,
                uvs: g.uvs.clone(),
                indices,
                material_index: mat_idx,
            }
        })
        .collect()
}

pub struct StudioBuildParams<'a> {
    pub drawables: &'a [DecodedDrawable],
    pub catalog: &'a TextureCatalog,
    pub bcpack_tables: Option<&'a BcPackTables>,
    pub lod_index: u8,
    pub has_hi_variant: bool,
    pub using_hi_variant: bool,
    pub available_rims: Vec<StudioRimInfo>,
    pub rim_override: Option<(&'a StudioRimInfo, &'a DecodedDrawable)>,
    pub export_options: Option<&'a VehicleExportOptions>,
    pub collision: Option<CollisionOverlayData>,
}

fn make_texture_link(slot: &str, res: &ResolvedTexture) -> StudioTextureLink {
    StudioTextureLink {
        slot: slot.to_string(),
        source: res.source,
        texture_name: res.label.clone(),
        archive_path: res.archive_path.clone(),
        entry_name64_hex: res.entry_name64_hex.clone(),
        entry_type_id: res.entry_type_id,
        entry_display_name: res.entry_display_name.clone(),
        texture_index: res.texture_index,
        bcpack_blocked: res.bcpack_blocked,
        editable: res.editable,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_shader_materials(
    drawable: &DecodedDrawable,
    catalog: &TextureCatalog,
    bcpack_tables: Option<&BcPackTables>,
    export_opts: Option<&VehicleExportOptions>,
    liveries: &[(StudioLiveryInfo, Vec<u8>, u32, u32)],
    images: &mut Vec<GlbImage>,
    materials: &mut Vec<GlbMaterial>,
    mat_infos: &mut Vec<StudioMaterialInfo>,
    tex_report: &mut TextureResolutionReport,
    mat_prefix: &str,
) -> (usize, bool) {
    let base_offset = materials.len();
    let mut any_bcpack_missing = false;
    let assembled = export_opts.is_some_and(|o| o.mode.eq_ignore_ascii_case("assembled"));

    for sh in &drawable.shaders {
        let mut diff_src = TextureSourceKind::Fallback;
        let mut norm_src = TextureSourceKind::Fallback;
        let mut rough_src = TextureSourceKind::Fallback;
        let mut diffuse_link: Option<StudioTextureLink> = None;
        let mut normal_link: Option<StudioTextureLink> = None;
        let mut roughness_link: Option<StudioTextureLink> = None;
        let mut blocked = false;
        let mut base_color_image = None;
        let mut normal_image = None;
        let mut metallic_roughness_image = None;

        let (mut base_factor, mut metallic, mut roughness, mut emissive, alpha_mode, double_sided) =
            match sh.role {
                ShaderRole::Paint => (
                    [0.85f32, 0.88, 0.90, 1.0],
                    0.65f32,
                    0.25f32,
                    [0.0; 3],
                    None,
                    false,
                ),
                ShaderRole::PaintSecondary => {
                    ([0.14, 0.14, 0.17, 1.0], 0.55, 0.30, [0.0; 3], None, false)
                }
                ShaderRole::Glass => (
                    [0.08, 0.10, 0.14, 0.48],
                    0.15,
                    0.08,
                    [0.0; 3],
                    Some("BLEND".into()),
                    true,
                ),
                ShaderRole::Wheel => ([0.16, 0.16, 0.18, 1.0], 0.05, 0.78, [0.0; 3], None, false),
                ShaderRole::Trim => ([0.18, 0.19, 0.22, 1.0], 0.45, 0.42, [0.0; 3], None, false),
                ShaderRole::Emissive => (
                    [1.0, 0.32, 0.72, 1.0],
                    0.0,
                    0.15,
                    [0.95, 0.22, 0.62],
                    None,
                    false,
                ),
                ShaderRole::Standard => ([0.82, 0.84, 0.86, 1.0], 0.1, 0.55, [0.0; 3], None, false),
            };

        if let Some(opts) = export_opts {
            if assembled {
                let p_rgb = parse_hex_rgb(&opts.primary_hex);
                let s_rgb = parse_hex_rgb(&opts.secondary_hex);
                let p_lin = [
                    srgb_to_linear(p_rgb[0]),
                    srgb_to_linear(p_rgb[1]),
                    srgb_to_linear(p_rgb[2]),
                    1.0,
                ];
                let s_lin = [
                    srgb_to_linear(s_rgb[0]),
                    srgb_to_linear(s_rgb[1]),
                    srgb_to_linear(s_rgb[2]),
                    1.0,
                ];
                if sh.role == ShaderRole::Paint {
                    base_factor = p_lin;
                    match opts.paint_recipe {
                        PaintRecipe::Metallic => {
                            metallic = 0.72;
                            roughness = 0.22;
                        }
                        PaintRecipe::Matte => {
                            metallic = 0.05;
                            roughness = 0.82;
                        }
                        PaintRecipe::Pearlescent => {
                            metallic = 0.78;
                            roughness = 0.18;
                        }
                        PaintRecipe::Chrome => {
                            metallic = 1.0;
                            roughness = 0.05;
                        }
                        PaintRecipe::TwoTone => {
                            metallic = 0.7;
                            roughness = 0.22;
                        }
                        PaintRecipe::Livery => {
                            metallic = 0.55;
                            roughness = 0.26;
                        }
                    }
                } else if sh.role == ShaderRole::PaintSecondary {
                    base_factor = if opts.paint_recipe == PaintRecipe::TwoTone {
                        s_lin
                    } else {
                        p_lin
                    };
                }
            }
        }

        // Diffuse texture
        let mut resolved_diff: Option<ResolvedTexture> = None;
        if let Some(dh) = sh.diffuse_hash {
            let res = catalog.resolve(dh, sh.diffuse_name.as_deref(), bcpack_tables);
            diff_src = res.source;
            diffuse_link = Some(make_texture_link("diffuse", &res));
            blocked |= res.bcpack_blocked;
            tex_report.record(res.source, res.bcpack_blocked);
            if res.source != TextureSourceKind::Fallback {
                resolved_diff = Some(res);
            }
        }

        if sh.role == ShaderRole::Paint && assembled {
            if let Some(opts) = export_opts {
                if opts.paint_recipe == PaintRecipe::Livery {
                    let liv = opts
                        .livery_id
                        .as_deref()
                        .and_then(|id| liveries.iter().find(|(info, ..)| info.id == id))
                        .or_else(|| liveries.first());
                    if let Some((_, l_rgba, lw, lh)) = liv {
                        let p_rgb = parse_hex_rgb(&opts.primary_hex);
                        let (bw, bh, b_rgba) = if let Some(ref rd) = resolved_diff {
                            (rd.width, rd.height, rd.rgba.as_slice())
                        } else {
                            (*lw, *lh, &[][..])
                        };
                        let comp =
                            composite_livery_over_albedo(b_rgba, bw, bh, l_rgba, *lw, *lh, p_rgb);
                        if let Ok(png) = encode_png_rgba(&comp, bw, bh) {
                            base_color_image = Some(images.len());
                            images.push(GlbImage {
                                name: format!("{mat_prefix}_s{}_livery", sh.index),
                                png_bytes: png,
                            });
                            base_factor = [1.0, 1.0, 1.0, 1.0];
                        }
                    }
                }
            }
        }
        if base_color_image.is_none() {
            if let Some(ref rd) = resolved_diff {
                if let Ok(png) = encode_png_rgba(&rd.rgba, rd.width, rd.height) {
                    base_color_image = Some(images.len());
                    images.push(GlbImage {
                        name: format!("{mat_prefix}_s{}_diffuse", sh.index),
                        png_bytes: png,
                    });
                    if (sh.role == ShaderRole::Paint && !assembled)
                        || matches!(sh.role, ShaderRole::Wheel | ShaderRole::Standard)
                    {
                        base_factor = [1.0, 1.0, 1.0, 1.0];
                    }
                }
            }
        }

        // Normal map
        if let Some(bh) = sh.bump_hash {
            let res = catalog.resolve(bh, sh.bump_name.as_deref(), bcpack_tables);
            norm_src = res.source;
            normal_link = Some(make_texture_link("normal", &res));
            blocked |= res.bcpack_blocked;
            tex_report.record(res.source, res.bcpack_blocked);
            if res.source != TextureSourceKind::Fallback {
                if let Ok(png) = encode_png_rgba(&res.rgba, res.width, res.height) {
                    normal_image = Some(images.len());
                    images.push(GlbImage {
                        name: format!("{mat_prefix}_s{}_normal", sh.index),
                        png_bytes: png,
                    });
                }
            }
        }

        // Roughness / Specular map -> glTF metallicRoughnessTexture
        if let Some(rh) = sh.spec_hash {
            let res = catalog.resolve(rh, sh.spec_name.as_deref(), bcpack_tables);
            rough_src = res.source;
            roughness_link = Some(make_texture_link("roughness", &res));
            blocked |= res.bcpack_blocked;
            tex_report.record(res.source, res.bcpack_blocked);
            if res.source != TextureSourceKind::Fallback {
                let metal_u8 = (metallic * 255.0).round().clamp(0.0, 255.0) as u8;
                let mr = pack_roughness_to_gltf_mr(&res.rgba, res.width, res.height, metal_u8);
                if let Ok(png) = encode_png_rgba(&mr, res.width, res.height) {
                    metallic_roughness_image = Some(images.len());
                    images.push(GlbImage {
                        name: format!("{mat_prefix}_s{}_mr", sh.index),
                        png_bytes: png,
                    });
                    if !assembled {
                        roughness = 1.0;
                    }
                }
            }
        }

        // Make emissive slightly glow on neutral lights while preserving headlight/taillight tone.
        if sh.role == ShaderRole::Emissive {
            emissive = [0.95, 0.25, 0.65];
        }

        any_bcpack_missing |= blocked;
        let mat_name = format!("{mat_prefix}_shader{}_{}", sh.index, sh.role.as_str());
        materials.push(GlbMaterial {
            name: mat_name.clone(),
            role: sh.role.as_str().into(),
            shader_index: sh.index,
            base_color_factor: base_factor,
            base_color_image,
            normal_image,
            metallic_roughness_image,
            metallic_factor: metallic,
            roughness_factor: roughness,
            emissive_factor: emissive,
            alpha_mode,
            double_sided,
        });
        mat_infos.push(StudioMaterialInfo {
            index: materials.len() - 1,
            name: mat_name,
            role: sh.role.as_str().into(),
            diffuse_source: diff_src,
            normal_source: norm_src,
            roughness_source: rough_src,
            diffuse_name: sh.diffuse_name.clone(),
            bcpack_blocked: blocked,
            diffuse_link,
            normal_link,
            roughness_link,
        });
    }

    (base_offset, any_bcpack_missing)
}

/// Build a textured PBR glTF 2.0 `.glb` + complete Studio 3D metadata payload.
pub fn build_vehicle_studio_glb(
    params: StudioBuildParams<'_>,
) -> AssetResult<(Vec<u8>, VehicleStudioPayload)> {
    if params.drawables.is_empty() {
        return Err(AssetError::Unverified("no drawables to assemble".into()));
    }

    let is_vehicle = detect_is_vehicle(params.drawables);
    let assembled = params
        .export_options
        .is_some_and(|o| o.mode.eq_ignore_ascii_case("assembled"));
    let hidden_set: HashSet<String> = if assembled {
        params
            .export_options
            .map(|o| o.hidden_parts.iter().cloned().collect())
            .unwrap_or_default()
    } else {
        HashSet::new()
    };

    // Determine available LOD indices across drawables.
    let mut avail_lods = Vec::new();
    for d in params.drawables {
        for lod in &d.lods {
            if !avail_lods.contains(&lod.lod_index) {
                avail_lods.push(lod.lod_index);
            }
        }
    }
    if avail_lods.is_empty() {
        avail_lods.push(0);
    }
    avail_lods.sort();
    let active_lod = if avail_lods.contains(&params.lod_index) {
        params.lod_index
    } else {
        avail_lods[0]
    };

    let liveries_full = params.catalog.detect_liveries();
    let liveries_info: Vec<StudioLiveryInfo> = liveries_full
        .iter()
        .map(|(info, ..)| info.clone())
        .collect();

    let mut images = Vec::new();
    let mut materials = Vec::new();
    let mut mat_infos = Vec::new();
    let mut tex_report = TextureResolutionReport::default();
    let mut bcpack_missing = false;

    // Optional rim override materials
    let rim_mat_offset = if let Some((rim_info, rim_drawable)) = params.rim_override {
        let (off, miss) = push_shader_materials(
            rim_drawable,
            params.catalog,
            params.bcpack_tables,
            params.export_options,
            &liveries_full,
            &mut images,
            &mut materials,
            &mut mat_infos,
            &mut tex_report,
            &format!("rim_{}", rim_info.id),
        );
        bcpack_missing |= miss;
        Some(off)
    } else {
        None
    };

    let mut nodes: Vec<GlbNodeData> = Vec::new();
    let mut root_nodes: Vec<usize> = Vec::new();
    let mut studio_bones: Vec<StudioBoneInfo> = Vec::new();
    let mut studio_parts: Vec<StudioPartInfo> = Vec::new();
    let mut names = Vec::new();
    let mut z_up = false;
    let mut total_bone_count = 0usize;

    for (di, drawable) in params.drawables.iter().enumerate() {
        names.push(drawable.info.name.clone());
        z_up |= drawable.is_z_up;

        let (mat_offset, miss) = push_shader_materials(
            drawable,
            params.catalog,
            params.bcpack_tables,
            params.export_options,
            &liveries_full,
            &mut images,
            &mut materials,
            &mut mat_infos,
            &mut tex_report,
            &format!("d{di}"),
        );
        bcpack_missing |= miss;

        let geoms: &[DecodedGeometry] = drawable
            .lods
            .iter()
            .find(|l| l.lod_index == active_lod)
            .or_else(|| drawable.lods.first())
            .map(|l| l.geometries.as_slice())
            .unwrap_or(&drawable.geometries);

        let local_bones = build_studio_bones(&drawable.bones, &drawable.joint_limits);
        total_bone_count += local_bones.len();
        let has_bones = !drawable.bones.is_empty();

        if has_bones {
            let base_node_idx = nodes.len();
            let mut bone_children: Vec<Vec<usize>> = vec![Vec::new(); drawable.bones.len()];
            for b in &drawable.bones {
                if let Some(p) = b.parent {
                    if p < bone_children.len() {
                        bone_children[p].push(base_node_idx + b.index);
                    }
                }
            }

            // Bucket geometries by their rigid bone index (fallback 0).
            let mut bone_geoms: Vec<Vec<GlbPrimitiveData>> = vec![Vec::new(); drawable.bones.len()];
            let mut unskinned_geoms: Vec<GlbPrimitiveData> = Vec::new();
            for geom in geoms {
                if geom.positions.is_empty() || geom.indices.is_empty() {
                    continue;
                }
                let mat_idx = if geom.shader_index < drawable.shaders.len() {
                    Some(mat_offset + geom.shader_index)
                } else {
                    None
                };
                if let Some(bi) = geom.rigid_bone_index.map(usize::from) {
                    if let Some(bone) = drawable.bones.get(bi) {
                        let positions = geom
                            .positions
                            .iter()
                            .map(|&p| transform_point_inv_bind(&bone.inverse_bind, p))
                            .collect();
                        let normals = geom
                            .normals
                            .iter()
                            .map(|&n| transform_normal_inv_bind(&bone.inverse_bind, n))
                            .collect();
                        bone_geoms[bi].push(GlbPrimitiveData {
                            positions,
                            normals,
                            uvs: geom.uvs.clone(),
                            indices: geom.indices.clone(),
                            material_index: mat_idx,
                        });
                        continue;
                    }
                }
                unskinned_geoms.push(GlbPrimitiveData {
                    positions: geom.positions.clone(),
                    normals: geom.normals.clone(),
                    uvs: geom.uvs.clone(),
                    indices: geom.indices.clone(),
                    material_index: mat_idx,
                });
            }

            for (bi, b) in drawable.bones.iter().enumerate() {
                let sb = &local_bones[bi];
                let mut prims = std::mem::take(&mut bone_geoms[bi]);

                // Attach swapped rims onto `wheel_*` bone nodes.
                if sb.category == BoneCategory::Wheel {
                    if let (Some((_, rim_drawable)), Some(r_off)) =
                        (params.rim_override, rim_mat_offset)
                    {
                        let refs: Vec<&GlbPrimitiveData> = prims.iter().collect();
                        let target_r = wheel_radius_from_geoms(&refs);
                        let mirror_x = b.translation[0] < 0.0;
                        prims = scaled_rim_primitives(rim_drawable, target_r, mirror_x, r_off);
                    }
                }

                let tri_count: usize = prims.iter().map(|p| p.indices.len() / 3).sum();
                let part_id = format!("part_{}", b.name);
                if tri_count > 0 {
                    studio_parts.push(StudioPartInfo {
                        id: part_id.clone(),
                        name: b.name.clone(),
                        bone_name: Some(b.name.clone()),
                        category: sb.category,
                        default_visible: true,
                        triangle_count: tri_count,
                    });
                }

                // Omit hidden parts only when exporting assembled `.glb`.
                if assembled && (hidden_set.contains(&part_id) || hidden_set.contains(&b.name)) {
                    prims.clear();
                }

                let mut rotation = b.rotation;
                if assembled {
                    if let (Some(opts), Some(axis)) =
                        (params.export_options, sb.articulation_axis.as_deref())
                    {
                        if let Some(&deg) = opts.bone_angles_deg.get(&b.name) {
                            if deg.abs() > 0.001 {
                                rotation = quat_mul(rotation, axis_angle_quat(axis, deg));
                            }
                        }
                    }
                }

                let node_idx = nodes.len();
                nodes.push(GlbNodeData {
                    name: format!("bone::{}", b.name),
                    translation: b.translation,
                    rotation,
                    scale: b.scale,
                    children: std::mem::take(&mut bone_children[bi]),
                    primitives: prims,
                    part_id: Some(part_id),
                    bone_name: Some(b.name.clone()),
                    category: Some(sb.category.as_str().into()),
                });
                if b.parent.is_none() {
                    root_nodes.push(node_idx);
                }
            }

            if !unskinned_geoms.is_empty() {
                let tri_count: usize = unskinned_geoms.iter().map(|p| p.indices.len() / 3).sum();
                let part_id = format!("part_d{di}_mesh");
                studio_parts.push(StudioPartInfo {
                    id: part_id.clone(),
                    name: drawable.info.name.clone(),
                    bone_name: None,
                    category: BoneCategory::Chassis,
                    default_visible: true,
                    triangle_count: tri_count,
                });
                let prims = if assembled && hidden_set.contains(&part_id) {
                    Vec::new()
                } else {
                    unskinned_geoms
                };
                let idx = nodes.len();
                nodes.push(GlbNodeData {
                    name: format!("part::{part_id}"),
                    translation: [0.0; 3],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0; 3],
                    children: Vec::new(),
                    primitives: prims,
                    part_id: Some(part_id),
                    bone_name: None,
                    category: Some("chassis".into()),
                });
                root_nodes.push(idx);
            }

            if di == 0 {
                studio_bones = local_bones;
            }
        } else {
            let primitives: Vec<GlbPrimitiveData> = geoms
                .iter()
                .filter(|g| !g.positions.is_empty() && !g.indices.is_empty())
                .map(|g| GlbPrimitiveData {
                    positions: g.positions.clone(),
                    normals: g.normals.clone(),
                    uvs: g.uvs.clone(),
                    indices: g.indices.clone(),
                    material_index: if g.shader_index < drawable.shaders.len() {
                        Some(mat_offset + g.shader_index)
                    } else {
                        None
                    },
                })
                .collect();
            let tri_count: usize = primitives.iter().map(|p| p.indices.len() / 3).sum();
            let part_id = format!("part_{}", drawable.info.name);
            studio_parts.push(StudioPartInfo {
                id: part_id.clone(),
                name: drawable.info.name.clone(),
                bone_name: None,
                category: BoneCategory::Other,
                default_visible: true,
                triangle_count: tri_count,
            });
            let idx = nodes.len();
            nodes.push(GlbNodeData {
                name: drawable.info.name.clone(),
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
                children: Vec::new(),
                primitives,
                part_id: Some(part_id),
                bone_name: None,
                category: Some("other".into()),
            });
            root_nodes.push(idx);
        }
    }

    let (glb, summary) = encode_scene_glb(&GlbSceneInput {
        nodes,
        root_nodes,
        images,
        materials,
        z_up,
        lod_count: avail_lods.len(),
        bone_count: total_bone_count,
        is_vehicle,
        has_hi_variant: params.has_hi_variant,
        bcpack_missing,
        names,
        aabb_override: None,
    })?;

    let payload = VehicleStudioPayload {
        summary,
        glb_base64: base64_encode(&glb),
        available_lods: avail_lods,
        active_lod,
        has_hi_variant: params.has_hi_variant,
        using_hi_variant: params.using_hi_variant,
        is_vehicle,
        bones: studio_bones,
        parts: studio_parts,
        materials: mat_infos,
        liveries: liveries_info,
        available_rims: params.available_rims,
        active_rim_id: params.rim_override.map(|(r, _)| r.id.clone()),
        bcpack_missing,
        bcpack_missing_count: tex_report.bcpack_blocked,
        texture_sources: tex_report,
        collision: params.collision,
    };

    Ok((glb, payload))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::drawable::decode_drawable_or_dict;
    use crate::model::fragment::{
        build_synthetic_vehicle_zft, build_synthetic_wheel_zdr, decode_fragment,
        SyntheticWheelStyle,
    };

    fn parse_glb_json(glb: &[u8]) -> serde_json::Value {
        assert_eq!(&glb[0..4], b"glTF");
        let jlen = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        serde_json::from_slice(&glb[20..20 + jlen]).unwrap()
    }

    #[test]
    fn texture_resolution_chain_embedded_companion_fallback_and_bcpack_flag() {
        let mut catalog = TextureCatalog::default();
        // 1. Embedded wins over companion
        catalog.add_embedded(&[EmbeddedTexture {
            name: "vice_gt_body".into(),
            hash: joaat(b"vice_gt_body"),
            width: 4,
            height: 4,
            rgba: vec![255; 4 * 4 * 4],
        }]);
        let rgba_c = vec![128; 8 * 8 * 4];
        let (zv, zp) = ZtdDictionary::build_multi_synthetic(&[
            ("vice_gt_body", 8, 8, 98, &rgba_c),
            ("vice_gt_normal", 8, 8, 83, &rgba_c),
        ])
        .unwrap();
        let mut zbuf = zv.clone();
        zbuf.extend_from_slice(&zp);
        let zdict = ZtdDictionary::parse(&zbuf, zv.len()).unwrap();
        catalog.add_companion_ztd_with_source(
            "vehicles/vice_gt.ztd",
            zdict,
            zbuf,
            "vehicles.rpf".into(),
            "0x0011223344556677".into(),
            5,
        );

        let r1 = catalog.resolve(name64("vice_gt_body"), Some("vice_gt_body"), None);
        assert_eq!(r1.source, TextureSourceKind::Embedded);
        assert!(!r1.editable);

        let r2 = catalog.resolve(name64("vice_gt_normal"), Some("vice_gt_normal"), None);
        assert_eq!(r2.source, TextureSourceKind::CompanionZtd);
        assert_eq!(r2.archive_path.as_deref(), Some("vehicles.rpf"));
        assert_eq!(r2.texture_index, Some(1));
        assert!(r2.editable);

        let r3 = catalog.resolve(name64("does_not_exist"), Some("does_not_exist"), None);
        assert_eq!(r3.source, TextureSourceKind::Fallback);
    }

    #[test]
    fn vehicle_studio_glb_raw_vs_assembled_and_rim_swap() {
        let (bv, bp) = build_synthetic_vehicle_zft("vice_gt", false);
        let mut vbuf = bv.clone();
        vbuf.extend_from_slice(&bp);
        let frag = decode_fragment(&vbuf, bv.len()).unwrap();

        let (wv, wp) = build_synthetic_wheel_zdr("wheel_sport", SyntheticWheelStyle::Sport5Spoke);
        let mut wbuf = wv.clone();
        wbuf.extend_from_slice(&wp);
        let wheel_mesh = decode_drawable_or_dict(&wbuf, wv.len(), false).unwrap();

        let body_rgba = vec![200u8; 8 * 8 * 4];
        let liv_rgba: Vec<u8> = (0..8 * 8)
            .flat_map(|i| {
                if i % 2 == 0 {
                    [255, 40, 180, 220]
                } else {
                    [0, 0, 0, 0]
                }
            })
            .collect();
        let (zv, zp) = ZtdDictionary::build_multi_synthetic(&[
            ("vice_gt_body", 8, 8, 98, &body_rgba),
            ("vice_gt_livery_1", 8, 8, 98, &liv_rgba),
        ])
        .unwrap();
        let mut zbuf = zv.clone();
        zbuf.extend_from_slice(&zp);
        let zdict = ZtdDictionary::parse(&zbuf, zv.len()).unwrap();

        let mut catalog = TextureCatalog::default();
        catalog.add_companion_ztd("vice_gt.ztd", zdict, zbuf);

        let rim_info = StudioRimInfo {
            id: "wheel_sport".into(),
            name: "wheel_sport".into(),
            archive_path: "vehicles.rpf".into(),
            entry_name64_hex: "0000000000000000".into(),
            type_id: 2,
        };

        // Raw studio build
        let (raw_glb, raw_payload) = build_vehicle_studio_glb(StudioBuildParams {
            drawables: &frag.drawables,
            catalog: &catalog,
            bcpack_tables: None,
            lod_index: 0,
            has_hi_variant: true,
            using_hi_variant: false,
            available_rims: vec![rim_info.clone()],
            rim_override: None,
            export_options: None,
            collision: None,
        })
        .unwrap();
        assert!(raw_payload.is_vehicle);
        assert_eq!(raw_payload.bones.len(), 11);
        assert_eq!(raw_payload.liveries.len(), 1);
        assert!(raw_payload.materials[0].diffuse_link.is_some());
        let raw_json = parse_glb_json(&raw_glb);
        assert!(raw_json["materials"].as_array().unwrap().len() >= 5);
        assert!(!raw_json["images"].as_array().unwrap().is_empty());

        // Assembled export: open left door, hide extra_1, livery paint, swap rims
        let mut angles = HashMap::new();
        angles.insert("door_dside_f".into(), -50.0);
        let opts = VehicleExportOptions {
            mode: "assembled".into(),
            lod_index: 0,
            use_hi_variant: false,
            bone_angles_deg: angles,
            hidden_parts: vec!["part_extra_1".into()],
            paint_recipe: PaintRecipe::Livery,
            primary_hex: "#112233".into(),
            secondary_hex: "#ff4fd8".into(),
            pearlescent_hex: "#00ffff".into(),
            livery_id: Some("vice_gt_livery_1".into()),
            rim_override: None,
        };
        let (asm_glb, asm_payload) = build_vehicle_studio_glb(StudioBuildParams {
            drawables: &frag.drawables,
            catalog: &catalog,
            bcpack_tables: None,
            lod_index: 0,
            has_hi_variant: true,
            using_hi_variant: false,
            available_rims: vec![rim_info.clone()],
            rim_override: Some((&rim_info, &wheel_mesh.drawables[0])),
            export_options: Some(&opts),
            collision: None,
        })
        .unwrap();
        let asm_json = parse_glb_json(&asm_glb);
        let nodes = asm_json["nodes"].as_array().unwrap();
        let door = nodes
            .iter()
            .find(|n| n["name"] == "bone::door_dside_f")
            .unwrap();
        assert!(
            door.get("rotation").is_some(),
            "posed door must store rotation"
        );
        let extra = nodes.iter().find(|n| n["name"] == "bone::extra_1").unwrap();
        assert!(
            extra.get("mesh").is_none(),
            "hidden extra_1 mesh must be omitted"
        );
        assert!(asm_payload.summary.triangle_count > raw_payload.summary.triangle_count);
    }
}
