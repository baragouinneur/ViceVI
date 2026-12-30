//! `mod.toml` v2 manifest specification (interoperable with `forge9` mod format concepts).

use crate::{ModError, ModResult};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModManifest {
    #[serde(rename = "mod")]
    pub meta: ModMeta,
    #[serde(default)]
    pub patch: Vec<ModPatch>,
    #[serde(default)]
    pub addon: Vec<ModAddonFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModMeta {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub target_archive: String,
    /// Optional package mode: `"replace"`, `"addon"`, or `"hybrid"`.
    #[serde(default)]
    pub mode: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModPatch {
    /// Target path inside archive (e.g. `data/version.txt` or `nested.rpf/item.meta` or `0x<hex>`).
    pub path: String,
    /// Optional human-readable entry path preserved when `path` is exported as canonical `0x<hex>`.
    #[serde(default)]
    pub display_path: Option<String>,
    /// Optional archive override (if manifest spans multiple archives).
    #[serde(default)]
    pub archive: Option<String>,
    /// Optional type id override (`0xFF` = untyped).
    #[serde(default)]
    pub type_id: Option<u8>,
    /// Optional resource virtual segment size override (for RPF9 rebuild & `RSC8` loose header).
    #[serde(default)]
    pub virtual_size: Option<u32>,
    /// SHA-256 hex guard of the original inflated payload. Refuses on mismatch.
    #[serde(default)]
    pub base_sha256: Option<String>,
    /// Optional whole-file replacement payload relative to the mod package folder.
    #[serde(default)]
    pub file: Option<String>,
    /// Structural patch operations applied in order.
    #[serde(default)]
    pub op: Vec<PatchOp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModAddonFile {
    /// Target relative path for loose deployment (e.g. `vehicles/custom_car.zft`).
    pub target_path: String,
    /// Payload file path relative to the mod package folder (e.g. `addon/custom_car.zft`).
    pub file: String,
    /// Optional RAGE resource type id (`2`=.zdr, `3`=.zft, `4`=.zdd, `5`=.ztd, `0xFF`=untyped).
    #[serde(default)]
    pub type_id: Option<u8>,
    /// Optional virtual segment size for RAGE resources (used to emit valid 16-byte `RSC8` headers).
    #[serde(default)]
    pub virtual_size: Option<u32>,
    /// Optional loose mount bucket (e.g. `vehicles`, `props`, `common`, `update`).
    #[serde(default)]
    pub mount: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PatchOp {
    Text {
        find: String,
        replace: String,
        #[serde(default = "default_one")]
        count: usize,
    },
    Xml {
        path: String,
        #[serde(default)]
        attr: Option<String>,
        value: String,
        #[serde(default)]
        expect: Option<String>,
    },
    Json {
        path: String,
        value: serde_json::Value,
        #[serde(default)]
        expect: Option<serde_json::Value>,
    },
    Gxt {
        key: String,
        value: String,
        #[serde(default)]
        expect: Option<String>,
    },
    Bytes {
        offset: usize,
        expect: String,
        data: String,
    },
}

fn default_one() -> usize {
    1
}

impl ModManifest {
    pub fn load(path: &Path) -> ModResult<Self> {
        let raw = fs::read_to_string(path)?;
        Self::parse_toml(&raw)
    }

    pub fn parse_toml(raw: &str) -> ModResult<Self> {
        let m: Self = toml::from_str(raw).map_err(|e| ModError::Manifest(e.to_string()))?;
        if m.meta.name.trim().is_empty() {
            return Err(ModError::Manifest("mod.name must not be empty".into()));
        }
        Ok(m)
    }

    pub fn to_toml(&self) -> ModResult<String> {
        toml::to_string_pretty(self).map_err(|e| ModError::Manifest(e.to_string()))
    }

    pub fn save(&self, path: &Path) -> ModResult<()> {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?;
        }
        fs::write(path, self.to_toml()?)?;
        Ok(())
    }

    pub fn template(name: &str, target_archive: &str) -> Self {
        Self {
            meta: ModMeta {
                name: name.to_string(),
                version: "0.1.0".into(),
                description: "ViceVI mod package".into(),
                author: String::new(),
                target_archive: target_archive.to_string(),
                mode: Some("replace".into()),
            },
            patch: vec![ModPatch {
                path: "data/version.txt".into(),
                display_path: None,
                archive: None,
                type_id: None,
                virtual_size: None,
                base_sha256: None,
                file: None,
                op: vec![PatchOp::Text {
                    find: "1.0.2.1".into(),
                    replace: "1.0.2.1-vicevi".into(),
                    count: 1,
                }],
            }],
            addon: Vec::new(),
        }
    }
}
