//! OpenIV-style Edit Mode workspace & staged `ChangeSet`.
//! All edits live inside `<profile_dir>/mods/workspace/` — originals remain untouched.

use crate::manifest::{ModManifest, ModMeta, ModPatch};
use crate::patch::sha256_hex;
use crate::ModResult;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StagedChange {
    pub id: String,
    pub archive_rel_path: String,
    pub entry_path: String,
    pub entry_name64_hex: String,
    pub type_id: u8,
    pub kind: String, // "raw" | "texture" | "text" | "gxt" | "audio"
    pub base_sha256: String,
    pub staged_file: PathBuf,
    #[serde(default)]
    pub orig_file: Option<PathBuf>,
    pub new_size: u64,
    #[serde(default)]
    pub virtual_size: Option<u32>,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportModStats {
    pub out_dir: PathBuf,
    pub total_patches: usize,
    pub structural_patches: usize,
    pub binary_patches: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChangeSetState {
    pub edit_mode_enabled: bool,
    pub changes: Vec<StagedChange>,
}

pub struct EditWorkspace {
    root_dir: PathBuf,
    pub state: ChangeSetState,
}

impl EditWorkspace {
    pub fn open(profile_dir: &Path) -> ModResult<Self> {
        let root_dir = profile_dir.join("mods").join("workspace");
        fs::create_dir_all(&root_dir)?;
        let state_file = root_dir.join("changeset.json");
        let state = if state_file.exists() {
            serde_json::from_slice(&fs::read(&state_file)?)?
        } else {
            ChangeSetState::default()
        };
        Ok(Self { root_dir, state })
    }

    pub fn save(&self) -> ModResult<()> {
        use std::io::Write;
        fs::create_dir_all(&self.root_dir)?;
        let state_file = self.root_dir.join("changeset.json");
        let mut tmp = tempfile::NamedTempFile::new_in(&self.root_dir)?;
        tmp.write_all(&serde_json::to_vec_pretty(&self.state)?)?;
        tmp.flush()?;
        tmp.persist(&state_file).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn set_edit_mode(&mut self, enabled: bool) -> ModResult<()> {
        self.state.edit_mode_enabled = enabled;
        self.save()
    }

    /// Stage a replacement payload in the mirrored workspace without touching originals.
    #[allow(clippy::too_many_arguments)]
    pub fn stage_replacement(
        &mut self,
        archive_rel_path: &str,
        entry_path: &str,
        entry_name64: u64,
        type_id: u8,
        kind: &str,
        original_payload: &[u8],
        new_payload: &[u8],
    ) -> ModResult<StagedChange> {
        self.stage_replacement_with_virtual_size(
            archive_rel_path,
            entry_path,
            entry_name64,
            type_id,
            kind,
            original_payload,
            new_payload,
            None,
        )
    }

    /// Stage a replacement payload with an optional RAGE resource virtual segment size override.
    #[allow(clippy::too_many_arguments)]
    pub fn stage_replacement_with_virtual_size(
        &mut self,
        archive_rel_path: &str,
        entry_path: &str,
        entry_name64: u64,
        type_id: u8,
        kind: &str,
        original_payload: &[u8],
        new_payload: &[u8],
        virtual_size: Option<u32>,
    ) -> ModResult<StagedChange> {
        let id = format!("0x{entry_name64:016x}_t{type_id}");
        let safe_archive = archive_rel_path.replace(['/', '\\', ':'], "_");
        let staged_dir = self.root_dir.join("payloads").join(&safe_archive);
        fs::create_dir_all(&staged_dir)?;
        let staged_file = staged_dir.join(format!("{id}.bin"));
        fs::write(&staged_file, new_payload)?;

        // Preserve vanilla original bytes on first stage so iterative edits still diff from vanilla.
        let orig_file = staged_dir.join(format!("{id}.orig.bin"));
        if !orig_file.exists() {
            fs::write(&orig_file, original_payload)?;
        }

        let change = StagedChange {
            id: id.clone(),
            archive_rel_path: archive_rel_path.to_string(),
            entry_path: entry_path.to_string(),
            entry_name64_hex: format!("0x{entry_name64:016x}"),
            type_id,
            kind: kind.to_string(),
            base_sha256: sha256_hex(original_payload),
            staged_file,
            orig_file: Some(orig_file),
            new_size: new_payload.len() as u64,
            virtual_size,
            updated_at: Timestamp::now(),
        };
        self.state
            .changes
            .retain(|c| !(c.archive_rel_path == archive_rel_path && c.id == id));
        self.state.changes.push(change.clone());
        self.save()?;
        Ok(change)
    }

    pub fn revert_change(&mut self, archive_rel_path: &str, id: &str) -> ModResult<bool> {
        let before = self.state.changes.len();
        let mut to_remove = Vec::new();
        self.state.changes.retain(|c| {
            let drop_it = c.archive_rel_path == archive_rel_path && c.id == id;
            if drop_it {
                to_remove.push(c.staged_file.clone());
                if let Some(ref orig) = c.orig_file {
                    to_remove.push(orig.clone());
                } else {
                    to_remove.push(c.staged_file.with_file_name(format!("{}.orig.bin", c.id)));
                }
            }
            !drop_it
        });
        for p in to_remove {
            let _ = fs::remove_file(p);
        }
        self.save()?;
        Ok(self.state.changes.len() != before)
    }

    pub fn clear_all(&mut self) -> ModResult<()> {
        for c in &self.state.changes {
            let _ = fs::remove_file(&c.staged_file);
            if let Some(ref orig) = c.orig_file {
                let _ = fs::remove_file(orig);
            } else {
                let _ = fs::remove_file(c.staged_file.with_file_name(format!("{}.orig.bin", c.id)));
            }
        }
        self.state.changes.clear();
        self.save()
    }

    /// Export staged Edit Mode changes into a shareable `mod.toml` package directory,
    /// preferring minimal structural patches (XML/JSON/GXT) when `prefer_structural` is true.
    pub fn export_as_mod_package(
        &self,
        mod_name: &str,
        version: &str,
        description: &str,
        out_dir: &Path,
    ) -> ModResult<PathBuf> {
        self.export_as_mod_package_with_options(mod_name, version, description, out_dir, true)
            .map(|s| s.out_dir)
    }

    /// Export staged Edit Mode changes with explicit control over structural auto-diff generation.
    pub fn export_as_mod_package_with_options(
        &self,
        mod_name: &str,
        version: &str,
        description: &str,
        out_dir: &Path,
        prefer_structural: bool,
    ) -> ModResult<ExportModStats> {
        fs::create_dir_all(out_dir)?;
        let mut patches = Vec::new();
        let mut structural_patches = 0usize;
        let mut binary_patches = 0usize;

        for (idx, ch) in self.state.changes.iter().enumerate() {
            let maybe_ops = if prefer_structural {
                let orig_path = ch.orig_file.clone().unwrap_or_else(|| {
                    ch.staged_file.with_file_name(format!("{}.orig.bin", ch.id))
                });
                if orig_path.exists() {
                    let orig_bytes = fs::read(&orig_path)?;
                    let new_bytes = fs::read(&ch.staged_file)?;
                    crate::diff_gen::generate_structural_ops(&ch.kind, &orig_bytes, &new_bytes)
                        .filter(|ops| !ops.is_empty())
                } else {
                    None
                }
            } else {
                None
            };

            if let Some(ops) = maybe_ops {
                structural_patches += 1;
                patches.push(ModPatch {
                    path: ch.entry_name64_hex.clone(),
                    display_path: Some(ch.entry_path.clone()),
                    archive: Some(ch.archive_rel_path.clone()),
                    type_id: Some(ch.type_id),
                    virtual_size: None,
                    base_sha256: Some(ch.base_sha256.clone()),
                    file: None,
                    op: ops,
                });
            } else {
                binary_patches += 1;
                fs::create_dir_all(out_dir.join("files"))?;
                let rel = format!("files/{idx}_{}.bin", ch.id);
                fs::copy(&ch.staged_file, out_dir.join(&rel))?;
                patches.push(ModPatch {
                    // Export canonical hash so typed extensions and custom labels never mismatch on deploy.
                    path: ch.entry_name64_hex.clone(),
                    display_path: Some(ch.entry_path.clone()),
                    archive: Some(ch.archive_rel_path.clone()),
                    type_id: Some(ch.type_id),
                    virtual_size: ch.virtual_size,
                    base_sha256: Some(ch.base_sha256.clone()),
                    file: Some(rel),
                    op: Vec::new(),
                });
            }
        }
        let target_archive = self
            .state
            .changes
            .first()
            .map(|c| c.archive_rel_path.clone())
            .unwrap_or_default();
        let manifest = ModManifest {
            meta: ModMeta {
                name: mod_name.to_string(),
                version: version.to_string(),
                description: description.to_string(),
                author: String::new(),
                target_archive,
                mode: Some("replace".into()),
            },
            patch: patches,
            addon: Vec::new(),
        };
        manifest.save(&out_dir.join("mod.toml"))?;
        Ok(ExportModStats {
            out_dir: out_dir.to_path_buf(),
            total_patches: structural_patches + binary_patches,
            structural_patches,
            binary_patches,
        })
    }
}
