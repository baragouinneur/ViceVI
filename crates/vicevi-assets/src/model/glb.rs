//! Pure-Rust glTF 2.0 binary (`.glb`) writer used as the unified pipeline
//! feeding both the React/Three.js 3D viewport and `.glb` file export.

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
}

/// Encode a decoded RAGE 9 drawable or dictionary into a self-contained GLB binary.
pub fn encode_glb(mesh: &DecodedMesh) -> AssetResult<(Vec<u8>, ModelSummary)> {
    let mut bin = Vec::<u8>::new();
    let mut buffer_views = Vec::new();
    let mut accessors = Vec::new();
    let mut meshes_json = Vec::new();
    let mut nodes_json = Vec::new();
    let mut names = Vec::new();

    let mut total_verts = 0usize;
    let mut total_tris = 0usize;
    let mut total_prims = 0usize;
    let mut global_min = [f32::INFINITY; 3];
    let mut global_max = [f32::NEG_INFINITY; 3];

    let append_bytes = |bin: &mut Vec<u8>, bytes: &[u8]| -> (usize, usize) {
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let off = bin.len();
        bin.extend_from_slice(bytes);
        (off, bytes.len())
    };

    for drawable in &mesh.drawables {
        names.push(drawable.info.name.clone());
        let mut primitives = Vec::new();
        for geom in &drawable.geometries {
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

            primitives.push(json!({
                "attributes": attrs,
                "indices": iacc
            }));

            total_verts += geom.positions.len();
            total_tris += geom.indices.len() / 3;
            total_prims += 1;
        }
        if !primitives.is_empty() {
            let mesh_idx = meshes_json.len();
            meshes_json.push(json!({
                "name": drawable.info.name,
                "primitives": primitives
            }));
            nodes_json.push(json!({
                "name": drawable.info.name,
                "mesh": mesh_idx
            }));
        }
    }

    if total_prims == 0 {
        return Err(AssetError::Unverified(
            "mesh contains zero primitives".into(),
        ));
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }

    let scene_nodes: Vec<usize> = (0..nodes_json.len()).collect();
    let gltf = json!({
        "asset": { "version": "2.0", "generator": "ViceVI" },
        "scene": 0,
        "scenes": [{ "nodes": scene_nodes }],
        "nodes": nodes_json,
        "meshes": meshes_json,
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": buffer_views,
        "accessors": accessors
    });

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

    let summary = ModelSummary {
        drawable_count: mesh.drawables.len(),
        primitive_count: total_prims,
        vertex_count: total_verts,
        triangle_count: total_tris,
        aabb_min: if global_min[0].is_finite() {
            global_min
        } else {
            [0.0; 3]
        },
        aabb_max: if global_max[0].is_finite() {
            global_max
        } else {
            [0.0; 3]
        },
        names,
    };
    Ok((glb, summary))
}
