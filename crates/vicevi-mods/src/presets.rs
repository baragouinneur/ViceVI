//! Named load-order presets stored in `<profile_dir>/mods/presets.json`,
//! with atomic persistence and shareable JSON export/import.

use crate::manager::{InstalledMod, ModManager};
use crate::{ModError, ModResult};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const MAX_PRESET_JSON_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModPresetEntry {
    pub mod_id: String,
    pub mod_name: String,
    pub enabled: bool,
    pub load_order: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModPreset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[serde(default)]
    pub entries: Vec<ModPresetEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyPresetResult {
    pub preset_id: String,
    pub applied_count: usize,
    pub missing_mods: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PresetStoreData {
    presets: Vec<ModPreset>,
}

pub struct PresetStore {
    file_path: PathBuf,
    data: PresetStoreData,
}

impl PresetStore {
    pub fn open(profile_dir: &Path) -> ModResult<Self> {
        let mods_dir = profile_dir.join("mods");
        fs::create_dir_all(&mods_dir)?;
        let file_path = mods_dir.join("presets.json");
        let data = if file_path.exists() {
            serde_json::from_slice(&fs::read(&file_path)?)?
        } else {
            PresetStoreData::default()
        };
        Ok(Self { file_path, data })
    }

    pub fn save(&self) -> ModResult<()> {
        let parent = self
            .file_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(&serde_json::to_vec_pretty(&self.data)?)?;
        tmp.flush()?;
        tmp.persist(&self.file_path).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn list(&self) -> &[ModPreset] {
        &self.data.presets
    }

    pub fn save_preset(
        &mut self,
        id: Option<&str>,
        name: &str,
        description: &str,
        mods: &[InstalledMod],
    ) -> ModResult<ModPreset> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(ModError::Manifest("preset name cannot be empty".into()));
        }
        let mut sorted = mods.to_vec();
        sorted.sort_by_key(|m| m.load_order);
        let entries: Vec<ModPresetEntry> = sorted
            .into_iter()
            .enumerate()
            .map(|(idx, m)| ModPresetEntry {
                mod_id: m.id,
                mod_name: m.name,
                enabled: m.enabled,
                load_order: idx,
            })
            .collect();
        let now = Timestamp::now();

        let preset = if let Some(existing_id) = id.filter(|s| !s.trim().is_empty()) {
            if let Some(p) = self.data.presets.iter_mut().find(|p| p.id == existing_id) {
                p.name = trimmed.to_string();
                p.description = description.to_string();
                p.updated_at = now;
                p.entries = entries;
                p.clone()
            } else {
                let p = ModPreset {
                    id: existing_id.to_string(),
                    name: trimmed.to_string(),
                    description: description.to_string(),
                    created_at: now,
                    updated_at: now,
                    entries,
                };
                self.data.presets.push(p.clone());
                p
            }
        } else {
            let p = ModPreset {
                id: Uuid::new_v4().to_string(),
                name: trimmed.to_string(),
                description: description.to_string(),
                created_at: now,
                updated_at: now,
                entries,
            };
            self.data.presets.push(p.clone());
            p
        };
        self.save()?;
        Ok(preset)
    }

    pub fn delete_preset(&mut self, preset_id: &str) -> ModResult<bool> {
        let before = self.data.presets.len();
        self.data.presets.retain(|p| p.id != preset_id);
        let removed = self.data.presets.len() != before;
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    pub fn apply_preset(
        &self,
        preset_id: &str,
        manager: &mut ModManager,
    ) -> ModResult<ApplyPresetResult> {
        let preset = self
            .data
            .presets
            .iter()
            .find(|p| p.id == preset_id)
            .ok_or_else(|| ModError::Manifest(format!("preset '{preset_id}' not found")))?;

        let installed = manager.list_mods().to_vec();
        let mut sorted_entries = preset.entries.clone();
        sorted_entries.sort_by_key(|e| e.load_order);

        let mut ordered_ids: Vec<String> = Vec::new();
        let mut matched_ids: HashSet<String> = HashSet::new();
        let mut missing_mods: Vec<String> = Vec::new();
        let mut applied_count = 0usize;

        for pe in sorted_entries {
            let found = installed
                .iter()
                .find(|m| m.id == pe.mod_id && !matched_ids.contains(&m.id))
                .or_else(|| {
                    installed
                        .iter()
                        .find(|m| m.name == pe.mod_name && !matched_ids.contains(&m.id))
                });
            if let Some(m) = found {
                matched_ids.insert(m.id.clone());
                manager.set_enabled(&m.id, pe.enabled)?;
                ordered_ids.push(m.id.clone());
                applied_count += 1;
            } else {
                missing_mods.push(pe.mod_name);
            }
        }

        // Put mods absent from the preset at the end, disabled.
        for m in installed {
            if !matched_ids.contains(&m.id) {
                manager.set_enabled(&m.id, false)?;
                ordered_ids.push(m.id);
            }
        }
        manager.reorder(&ordered_ids)?;

        Ok(ApplyPresetResult {
            preset_id: preset.id.clone(),
            applied_count,
            missing_mods,
        })
    }

    pub fn export_preset_json(&self, preset_id: &str) -> ModResult<String> {
        let preset = self
            .data
            .presets
            .iter()
            .find(|p| p.id == preset_id)
            .ok_or_else(|| ModError::Manifest(format!("preset '{preset_id}' not found")))?;
        Ok(serde_json::to_string_pretty(preset)?)
    }

    pub fn import_preset_json(&mut self, json_str: &str) -> ModResult<ModPreset> {
        if json_str.len() > MAX_PRESET_JSON_BYTES {
            return Err(ModError::SafetyRefusal(format!(
                "preset JSON exceeds maximum size of {} MiB",
                MAX_PRESET_JSON_BYTES / (1024 * 1024)
            )));
        }
        let mut preset: ModPreset = serde_json::from_str(json_str)
            .map_err(|e| ModError::Manifest(format!("invalid preset JSON: {e}")))?;
        if preset.name.trim().is_empty() {
            return Err(ModError::Manifest(
                "imported preset name cannot be empty".into(),
            ));
        }
        let id_taken =
            preset.id.trim().is_empty() || self.data.presets.iter().any(|p| p.id == preset.id);
        if id_taken {
            preset.id = Uuid::new_v4().to_string();
        }
        preset.updated_at = Timestamp::now();
        self.data.presets.push(preset.clone());
        self.save()?;
        Ok(preset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{ModManifest, ModMeta};
    use tempfile::tempdir;

    #[test]
    fn preset_crud_apply_missing_warning_and_size_limit() {
        let dir = tempdir().unwrap();
        let mut mgr = ModManager::open(dir.path()).unwrap();
        let m1 = mgr
            .save_manifest(
                None,
                &ModManifest {
                    meta: ModMeta {
                        name: "Alpha".into(),
                        version: "1.0.0".into(),
                        description: "".into(),
                        author: "".into(),
                        target_archive: "common.rpf".into(),
                        mode: None,
                    },
                    patch: Vec::new(),
                    addon: Vec::new(),
                },
            )
            .unwrap();
        let m2 = mgr
            .save_manifest(
                None,
                &ModManifest {
                    meta: ModMeta {
                        name: "Beta".into(),
                        version: "1.0.0".into(),
                        description: "".into(),
                        author: "".into(),
                        target_archive: "common.rpf".into(),
                        mode: None,
                    },
                    patch: Vec::new(),
                    addon: Vec::new(),
                },
            )
            .unwrap();

        let mut store = PresetStore::open(dir.path()).unwrap();
        let saved = store
            .save_preset(None, "Default", "test", mgr.list_mods())
            .unwrap();
        assert_eq!(store.list().len(), 1);

        // Export and re-import assigns a fresh UUID.
        let json = store.export_preset_json(&saved.id).unwrap();
        let imported = store.import_preset_json(&json).unwrap();
        assert_ne!(imported.id, saved.id);
        assert_eq!(imported.name, "Default");

        // Uninstall Beta, then apply preset: warns missing Beta and enables Alpha.
        mgr.set_enabled(&m1.id, false).unwrap();
        mgr.uninstall_mod(&m2.id).unwrap();
        let res = store.apply_preset(&saved.id, &mut mgr).unwrap();
        assert_eq!(res.applied_count, 1);
        assert_eq!(res.missing_mods, vec!["Beta".to_string()]);
        assert!(mgr.list_mods()[0].enabled);

        // Reject oversized JSON (> 4 MiB).
        let huge = " ".repeat(MAX_PRESET_JSON_BYTES + 1);
        assert!(matches!(
            store.import_preset_json(&huge),
            Err(ModError::SafetyRefusal(_))
        ));
    }
}
