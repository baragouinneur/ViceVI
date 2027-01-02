//! Pure-Rust glTF 2.0 binary (`.glb`) writer used as the unified pipeline
//! feeding both the React/Three.js 3D viewport and `.glb` file export.
//!
//! Supports full PBR materials, embedded PNG textures, bone/part node
//! hierarchies, Z-up → Y-up conversion, and glTF `extras` metadata.

use crate::model::drawable::DecodedMesh;
use crate::{AssetError, AssetResult};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelSummary {
    pub drawable_count: usize,
    pub primitive_count: usize,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub aabb_min: [f32; 3],
    pub aabb_max: [f32; 3],
    pub names: Vec<String>,
    #[serde(default)]
    pub lod_count: usize,
    #[serde(default)]
    pub bone_count: usize,
    #[serde(default)]
    pub material_count: usize,
    #[serde(default)]
    pub is_vehicle: bool,
    #[serde(default)]
    pub has_hi_variant: bool,
    #[serde(default)]
    pub bcpack_missing: bool,
    #[serde(default)]
    pub is_collision: bool,
    #[serde(default)]
    pub collision_shape_count: usize,
}

#[derive(Debug, Clone)]
pub struct GlbImage {
    pub name: String,
    pub png_bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct GlbMaterial {
    pub name: String,
    pub role: String,
    pub shader_index: usize,
    pub base_color_factor: [f32; 4],
    pub base_color_image: Option<usize>,
    pub normal_image: Option<usize>,
    pub metallic_roughness_image: Option<usize>,
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub emissive_factor: [f32; 3],
    pub alpha_mode: Option<String>,
    pub double_sided: bool,
}

#[derive(Debug, Clone)]
pub struct GlbPrimitiveData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub material_index: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct GlbNodeData {
    pub name: String,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub children: Vec<usize>,
    pub primitives: Vec<GlbPrimitiveData>,
    pub part_id: Option<String>,
    pub bone_name: Option<String>,
    pub category: Option<String>,
}

#[derive(Debug, Clone)]
pub struct GlbSceneInput {
    pub nodes: Vec<GlbNodeData>,
    pub root_nodes: Vec<usize>,
    pub images: Vec<GlbImage>,
    pub materials: Vec<GlbMaterial>,
    pub z_up: bool,
    pub lod_count: usize,
    pub bone_count: usize,
    pub is_vehicle: bool,
    pub has_hi_variant: bool,
    pub bcpack_missing: bool,
    pub names: Vec<String>,
    pub aabb_override: Option<([f32; 3], [f32; 3])>,
}

fn append_bytes(bin: &mut Vec<u8>, bytes: &[u8]) -> (usize, usize) {
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let off = bin.len();
    bin.extend_from_slice(bytes);
    (off, bytes.len())
}

/// Encode a rich hierarchical PBR glTF 2.0 binary (`.glb`).
pub fn encode_scene_glb(input: &GlbSceneInput) -> AssetResult<(Vec<u8>, ModelSummary)> {
    let mut bin = Vec::<u8>::new();
    let mut buffer_views = Vec::new();
    let mut accessors = Vec::new();
    let mut meshes_json = Vec::new();
    let mut nodes_json = Vec::with_capacity(input.nodes.len() + 1);
    let mut images_json = Vec::with_capacity(input.images.len());
    let mut textures_json = Vec::with_capacity(input.images.len());
    let mut materials_json = Vec::with_capacity(input.materials.len());

    // Embedded PNG images + textures (single shared repeat/linear sampler when any image exists).
    for img in &input.images {
        let (ioff, ilen) = append_bytes(&mut bin, &img.png_bytes);
        let bv = buffer_views.len();
        buffer_views.push(json!({
            "buffer": 0,
            "byteOffset": ioff,
            "byteLength": ilen
        }));
        let img_idx = images_json.len();
        images_json.push(json!({
            "name": img.name,
            "mimeType": "image/png",
            "bufferView": bv
        }));
        textures_json.push(json!({
            "source": img_idx,
            "sampler": 0
        }));
    }

    for mat in &input.materials {
        let mut pbr = serde_json::Map::new();
        pbr.insert("baseColorFactor".into(), json!(mat.base_color_factor));
        pbr.insert("metallicFactor".into(), json!(mat.metallic_factor));
        pbr.insert("roughnessFactor".into(), json!(mat.roughness_factor));
        if let Some(img_i) = mat.base_color_image {
            pbr.insert("baseColorTexture".into(), json!({ "index": img_i }));
        }
        if let Some(mr_i) = mat.metallic_roughness_image {
            pbr.insert("metallicRoughnessTexture".into(), json!({ "index": mr_i }));
        }

        let mut mobj = serde_json::Map::new();
        mobj.insert("name".into(), json!(mat.name));
        mobj.insert("pbrMetallicRoughness".into(), json!(pbr));
        if let Some(norm_i) = mat.normal_image {
            mobj.insert("normalTexture".into(), json!({ "index": norm_i }));
        }
        if mat.emissive_factor.iter().any(|&v| v > 0.0) {
            mobj.insert("emissiveFactor".into(), json!(mat.emissive_factor));
        }
        if let Some(ref alpha_mode) = mat.alpha_mode {
            mobj.insert("alphaMode".into(), json!(alpha_mode));
        }
        if mat.double_sided {
            mobj.insert("doubleSided".into(), json!(true));
        }
        mobj.insert(
            "extras".into(),
            json!({
                "role": mat.role,
                "shaderIndex": mat.shader_index
            }),
        );
        materials_json.push(json!(mobj));
    }

    let mut total_verts = 0usize;
    let mut total_tris = 0usize;
    let mut total_prims = 0usize;
    let mut global_min = [f32::INFINITY; 3];
    let mut global_max = [f32::NEG_INFINITY; 3];

    for node in &input.nodes {
        let mut primitives_json = Vec::new();
        for geom in &node.primitives {
            if geom.positions.is_empty() || geom.indices.is_empty() {
                continue;
            }
            let mut pmin = [f32::INFINITY; 3];
            let mut pmax = [f32::NEG_INFINITY; 3];
            let mut pos_bytes = Vec::with_capacity(geom.positions.len() * 12);
            for p in &geom.positions {
                for c in 0..3 {
                    pmin[c] = pmin[c].min(p[c]);
                    pmax[c] = pmax[c].max(p[c]);
                    global_min[c] = global_min[c].min(p[c]);
                    global_max[c] = global_max[c].max(p[c]);
                    pos_bytes.extend_from_slice(&p[c].to_le_bytes());
                }
            }
            let (poff, plen) = append_bytes(&mut bin, &pos_bytes);
            let pos_bv = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0, "byteOffset": poff, "byteLength": plen, "target": 34962
            }));
            let pos_acc = accessors.len();
            accessors.push(json!({
                "bufferView": pos_bv,
                "componentType": 5126, // FLOAT
                "count": geom.positions.len(),
                "type": "VEC3",
                "min": pmin,
                "max": pmax
            }));

            let mut attrs = serde_json::Map::new();
            attrs.insert("POSITION".into(), json!(pos_acc));

            if geom.normals.len() == geom.positions.len() {
                let mut nbytes = Vec::with_capacity(geom.normals.len() * 12);
                for n in &geom.normals {
                    for comp in n {
                        nbytes.extend_from_slice(&comp.to_le_bytes());
                    }
                }
                let (noff, nlen) = append_bytes(&mut bin, &nbytes);
                let nbv = buffer_views.len();
                buffer_views.push(json!({
                    "buffer": 0, "byteOffset": noff, "byteLength": nlen, "target": 34962
                }));
                let nacc = accessors.len();
                accessors.push(json!({
                    "bufferView": nbv,
                    "componentType": 5126,
                    "count": geom.normals.len(),
                    "type": "VEC3"
                }));
                attrs.insert("NORMAL".into(), json!(nacc));
            }

            if geom.uvs.len() == geom.positions.len() {
                let mut ubytes = Vec::with_capacity(geom.uvs.len() * 8);
                for uv in &geom.uvs {
                    ubytes.extend_from_slice(&uv[0].to_le_bytes());
                    ubytes.extend_from_slice(&uv[1].to_le_bytes());
                }
                let (uoff, ulen) = append_bytes(&mut bin, &ubytes);
                let ubv = buffer_views.len();
                buffer_views.push(json!({
                    "buffer": 0, "byteOffset": uoff, "byteLength": ulen, "target": 34962
                }));
                let uacc = accessors.len();
                accessors.push(json!({
                    "bufferView": ubv,
                    "componentType": 5126,
                    "count": geom.uvs.len(),
                    "type": "VEC2"
                }));
                attrs.insert("TEXCOORD_0".into(), json!(uacc));
            }

            let mut idx_bytes = Vec::with_capacity(geom.indices.len() * 4);
            for &ix in &geom.indices {
                idx_bytes.extend_from_slice(&ix.to_le_bytes());
            }
            let (ioff, ilen) = append_bytes(&mut bin, &idx_bytes);
            let ibv = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0, "byteOffset": ioff, "byteLength": ilen, "target": 34963
            }));
            let iacc = accessors.len();
            accessors.push(json!({
                "bufferView": ibv,
                "componentType": 5125, // UNSIGNED_INT
                "count": geom.indices.len(),
                "type": "SCALAR"
            }));

            let mut prim = serde_json::Map::new();
            prim.insert("attributes".into(), json!(attrs));
            prim.insert("indices".into(), json!(iacc));
            if let Some(mi) = geom.material_index {
                prim.insert("material".into(), json!(mi));
            }
            primitives_json.push(json!(prim));

            total_verts += geom.positions.len();
            total_tris += geom.indices.len() / 3;
            total_prims += 1;
        }

        let mut nobj = serde_json::Map::new();
        nobj.insert("name".into(), json!(node.name));
        if node.translation != [0.0, 0.0, 0.0] {
            nobj.insert("translation".into(), json!(node.translation));
        }
        if node.rotation != [0.0, 0.0, 0.0, 1.0] {
            nobj.insert("rotation".into(), json!(node.rotation));
        }
        if node.scale != [1.0, 1.0, 1.0] {
            nobj.insert("scale".into(), json!(node.scale));
        }
        if !node.children.is_empty() {
            nobj.insert("children".into(), json!(node.children));
        }
        if !primitives_json.is_empty() {
            let mesh_idx = meshes_json.len();
            meshes_json.push(json!({
                "name": node.name,
                "primitives": primitives_json
            }));
            nobj.insert("mesh".into(), json!(mesh_idx));
        }
        if node.part_id.is_some() || node.bone_name.is_some() || node.category.is_some() {
            nobj.insert(
                "extras".into(),
                json!({
                    "partId": node.part_id,
                    "boneName": node.bone_name,
                    "category": node.category
                }),
            );
        }
        nodes_json.push(json!(nobj));
    }

    if total_prims == 0 {
        return Err(AssetError::Unverified(
            "mesh contains zero primitives".into(),
        ));
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }

    let scene_nodes = if input.z_up {
        let root_idx = nodes_json.len();
        let q = std::f32::consts::FRAC_1_SQRT_2;
        nodes_json.push(json!({
            "name": "__rage_z_up_root",
            "rotation": [-q, 0.0, 0.0, q],
            "children": input.root_nodes
        }));
        vec![root_idx]
    } else {
        input.root_nodes.clone()
    };

    let mut gltf = serde_json::Map::new();
    gltf.insert(
        "asset".into(),
        json!({ "version": "2.0", "generator": "ViceVI" }),
    );
    gltf.insert("scene".into(), json!(0));
    gltf.insert("scenes".into(), json!([{ "nodes": scene_nodes }]));
    gltf.insert("nodes".into(), json!(nodes_json));
    gltf.insert("meshes".into(), json!(meshes_json));
    gltf.insert("buffers".into(), json!([{ "byteLength": bin.len() }]));
    gltf.insert("bufferViews".into(), json!(buffer_views));
    gltf.insert("accessors".into(), json!(accessors));

    if !images_json.is_empty() {
        gltf.insert(
            "samplers".into(),
            json!([{
                "magFilter": 9729, // LINEAR
                "minFilter": 9987, // LINEAR_MIPMAP_LINEAR
                "wrapS": 10497,    // REPEAT
                "wrapT": 10497     // REPEAT
            }]),
        );
        gltf.insert("images".into(), json!(images_json));
        gltf.insert("textures".into(), json!(textures_json));
    }
    if !materials_json.is_empty() {
        gltf.insert("materials".into(), json!(materials_json));
    }

    let mut json_bytes = serde_json::to_vec(&gltf)?;
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(0x20); // space padding per glTF 2.0 spec
    }

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());
    // JSON chunk
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
    glb.extend_from_slice(&json_bytes);
    // BIN chunk
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
    glb.extend_from_slice(&bin);

    let (aabb_min, aabb_max) = input.aabb_override.unwrap_or_else(|| {
        (
            if global_min[0].is_finite() {
                global_min
            } else {
                [0.0; 3]
            },
            if global_max[0].is_finite() {
                global_max
            } else {
                [0.0; 3]
            },
        )
    });

    let summary = ModelSummary {
        drawable_count: input.names.len().max(1),
        primitive_count: total_prims,
        vertex_count: total_verts,
        triangle_count: total_tris,
        aabb_min,
        aabb_max,
        names: input.names.clone(),
        lod_count: input.lod_count.max(1),
        bone_count: input.bone_count,
        material_count: input.materials.len(),
        is_vehicle: input.is_vehicle,
        has_hi_variant: input.has_hi_variant,
        bcpack_missing: input.bcpack_missing,
        is_collision: false,
        collision_shape_count: 0,
    };
    Ok((glb, summary))
}

/// Encode a decoded RAGE 9 drawable or dictionary into a self-contained GLB binary.
pub fn encode_glb(mesh: &DecodedMesh) -> AssetResult<(Vec<u8>, ModelSummary)> {
    let mut nodes = Vec::new();
    let mut root_nodes = Vec::new();
    let mut names = Vec::new();
    let mut lod_count = 1usize;
    let mut bone_count = 0usize;
    let mut z_up = false;

    for drawable in &mesh.drawables {
        names.push(drawable.info.name.clone());
        lod_count = lod_count.max(drawable.lods.len());
        bone_count += drawable.bones.len();
        z_up |= drawable.is_z_up;

        let primitives: Vec<GlbPrimitiveData> = drawable
            .geometries
            .iter()
            .filter(|g| !g.positions.is_empty() && !g.indices.is_empty())
            .map(|g| GlbPrimitiveData {
                positions: g.positions.clone(),
                normals: g.normals.clone(),
                uvs: g.uvs.clone(),
                indices: g.indices.clone(),
                material_index: None,
            })
            .collect();
        if !primitives.is_empty() {
            let idx = nodes.len();
            nodes.push(GlbNodeData {
                name: drawable.info.name.clone(),
                translation: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
                children: Vec::new(),
                primitives,
                part_id: None,
                bone_name: None,
                category: None,
            });
            root_nodes.push(idx);
        }
    }

    encode_scene_glb(&GlbSceneInput {
        nodes,
        root_nodes,
        images: Vec::new(),
        materials: Vec::new(),
        z_up,
        lod_count,
        bone_count,
        is_vehicle: false,
        has_hi_variant: false,
        bcpack_missing: false,
        names,
        aabb_override: None,
    })
}
