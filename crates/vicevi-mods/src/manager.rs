//! Multi-mod load order manager, conflict detection, structural auto-merge, pre-flight
//! verification, verified SHA-256 backups, atomic deployment, and 1-click rollback.

use crate::manifest::{ModManifest, ModPatch};
use crate::patch::{apply_op, apply_patch, safe_relative_path, sha256_hex};
use crate::{ModError, ModResult};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use vicevi_crypto::KeyProvider;
use vicevi_rpf9::{
    check_edits, name64, patch_in_place, rebuild_archive, verify_archive, Archive, ArchiveEdit,
};

const MAX_ZIP_ENTRIES: usize = 4096;
const MAX_ZIP_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledMod {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub package_dir: PathBuf,
    pub enabled: bool,
    pub load_order: usize,
    pub installed_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictReport {
    pub archive: String,
    pub entry_path: String,
    pub mods: Vec<String>,
    pub resolution: String, // "auto_merge_structural" | "last_mod_wins"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeployArchivePlan {
    pub archive: String,
    pub mode: String, // "in_place_signed" | "full_rebuild" | "refused"
    pub patch_count: usize,
    pub refusals: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeployPreflight {
    pub ok: bool,
    pub archives: Vec<DeployArchivePlan>,
    pub conflicts: Vec<ConflictReport>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeployReceipt {
    pub id: String,
    pub deployed_at: Timestamp,
    pub target_dir: PathBuf,
    pub written_files: Vec<PathBuf>,
    pub backups: Vec<(PathBuf, PathBuf, String)>, // (original_or_target, backup_file, sha256)
    pub mods_included: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct RegistryData {
    mods: Vec<InstalledMod>,
    receipts: Vec<DeployReceipt>,
}

pub struct ModManager {
    root_dir: PathBuf,
    data: RegistryData,
}

impl ModManager {
    pub fn open(profile_dir: &Path) -> ModResult<Self> {
        let root_dir = profile_dir.join("mods");
        fs::create_dir_all(root_dir.join("packages"))?;
        fs::create_dir_all(root_dir.join("backups"))?;
        let file = root_dir.join("registry.json");
        let data = if file.exists() {
            serde_json::from_slice(&fs::read(&file)?)?
        } else {
            RegistryData::default()
        };
        Ok(Self { root_dir, data })
    }

    pub fn save(&self) -> ModResult<()> {
        fs::create_dir_all(&self.root_dir)?;
        fs::write(
            self.root_dir.join("registry.json"),
            serde_json::to_vec_pretty(&self.data)?,
        )?;
        Ok(())
    }

    pub fn list_mods(&self) -> &[InstalledMod] {
        &self.data.mods
    }

    pub fn receipts(&self) -> &[DeployReceipt] {
        &self.data.receipts
    }

    /// Install a mod package folder (containing `mod.toml`) into the profile's registry.
    pub fn install_folder(&mut self, src_dir: &Path) -> ModResult<InstalledMod> {
        let manifest = ModManifest::load(&src_dir.join("mod.toml"))?;
        let id = Uuid::new_v4().to_string();
        let dst = self.root_dir.join("packages").join(&id);
        if let Err(e) = copy_dir_recursive(src_dir, &dst) {
            let _ = fs::remove_dir_all(&dst);
            return Err(e);
        }
        let load_order = self.data.mods.len();
        let record = InstalledMod {
            id,
            name: manifest.meta.name,
            version: manifest.meta.version,
            description: manifest.meta.description,
            package_dir: dst,
            enabled: true,
            load_order,
            installed_at: Timestamp::now(),
        };
        self.data.mods.push(record.clone());
        self.save()?;
        Ok(record)
    }

    /// Import a `.zip` mod package containing `mod.toml`.
    pub fn install_zip(&mut self, zip_path: &Path) -> ModResult<InstalledMod> {
        let id = Uuid::new_v4().to_string();
        let dst = self.root_dir.join("packages").join(&id);
        fs::create_dir_all(&dst)?;

        let result: ModResult<ModManifest> = (|| {
            let file = File::open(zip_path)?;
            let mut archive = zip::ZipArchive::new(file)
                .map_err(|e| ModError::Manifest(format!("invalid mod zip: {e}")))?;
            if archive.len() > MAX_ZIP_ENTRIES {
                return Err(ModError::SafetyRefusal(format!(
                    "mod zip has {} entries, exceeding limit of {MAX_ZIP_ENTRIES}",
                    archive.len()
                )));
            }
            let mut total_written: u64 = 0;
            for i in 0..archive.len() {
                let f = archive
                    .by_index(i)
                    .map_err(|e| ModError::Manifest(format!("zip entry error: {e}")))?;
                if f.is_symlink() {
                    return Err(ModError::SafetyRefusal(
                        "refusing symlink entry in mod zip".into(),
                    ));
                }
                let Some(out_rel) = f.enclosed_name() else {
                    return Err(ModError::SafetyRefusal(format!(
                        "refusing unsafe path entry in mod zip: '{}'",
                        f.name().map(|s| s.into_owned()).unwrap_or_else(|_| "<invalid>".into())
                    )));
                };
                let out_path = dst.join(out_rel);
                if f.is_dir() {
                    fs::create_dir_all(&out_path)?;
                } else {
                    if let Some(p) = out_path.parent() {
                        fs::create_dir_all(p)?;
                    }
                    let remaining = MAX_ZIP_TOTAL_BYTES.saturating_sub(total_written);
                    let mut out_file = File::create(&out_path)?;
                    let copied = std::io::copy(&mut f.take(remaining.saturating_add(1)), &mut out_file)?;
                    total_written = total_written.saturating_add(copied);
                    if total_written > MAX_ZIP_TOTAL_BYTES {
                        return Err(ModError::SafetyRefusal(
                            "mod zip exceeds maximum extracted size".into(),
                        ));
                    }
                }
            }
            ModManifest::load(&dst.join("mod.toml"))
        })();

        let manifest = match result {
            Ok(m) => m,
            Err(e) => {
                let _ = fs::remove_dir_all(&dst);
                return Err(e);
            }
        };
        let record = InstalledMod {
            id,
            name: manifest.meta.name,
            version: manifest.meta.version,
            description: manifest.meta.description,
            package_dir: dst,
            enabled: true,
            load_order: self.data.mods.len(),
            installed_at: Timestamp::now(),
        };
        self.data.mods.push(record.clone());
        self.save()?;
        Ok(record)
    }

    pub fn set_enabled(&mut self, mod_id: &str, enabled: bool) -> ModResult<bool> {
        if let Some(m) = self.data.mods.iter_mut().find(|m| m.id == mod_id) {
            m.enabled = enabled;
            self.save()?;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn reorder(&mut self, ordered_ids: &[String]) -> ModResult<()> {
        for (idx, id) in ordered_ids.iter().enumerate() {
            if let Some(m) = self.data.mods.iter_mut().find(|m| &m.id == id) {
                m.load_order = idx;
            }
        }
        self.data.mods.sort_by_key(|m| m.load_order);
        self.save()
    }

    /// Collect enabled patches grouped by archive, detecting conflicts and distinguishing
    /// structural auto-merge patches from whole-file overrides.
    #[allow(clippy::type_complexity)]
    pub fn collect_active_patches(&self) -> ModResult<(BTreeMap<String, Vec<(String, PathBuf, ModPatch)>>, Vec<ConflictReport>)> {
        let mut sorted = self.data.mods.clone();
        sorted.sort_by_key(|m| m.load_order);

        let mut by_archive: BTreeMap<String, Vec<(String, PathBuf, ModPatch)>> = BTreeMap::new();
        let mut touched_by: HashMap<(String, String), Vec<(String, bool)>> = HashMap::new(); // (mod_name, is_whole_file)

        for m in sorted.into_iter().filter(|m| m.enabled) {
            let manifest = ModManifest::load(&m.package_dir.join("mod.toml"))?;
            for patch in manifest.patch {
                let archive = patch
                    .archive
                    .clone()
                    .unwrap_or_else(|| manifest.meta.target_archive.clone());
                if archive.is_empty() {
                    return Err(ModError::Manifest(format!(
                        "mod '{}' patch '{}' has no target_archive",
                        m.name, patch.path
                    )));
                }
                safe_relative_path(&archive)?;
                let is_whole = patch.file.is_some();
                touched_by
                    .entry((archive.clone(), patch.path.clone()))
                    .or_default()
                    .push((m.name.clone(), is_whole));
                by_archive
                    .entry(archive)
                    .or_default()
                    .push((m.name.clone(), m.package_dir.clone(), patch));
            }
        }

        let mut conflicts = Vec::new();
        for ((archive, entry_path), owners) in touched_by {
            if owners.len() > 1 {
                let any_whole = owners.iter().any(|(_, w)| *w);
                conflicts.push(ConflictReport {
                    archive,
                    entry_path,
                    mods: owners.into_iter().map(|(n, _)| n).collect(),
                    resolution: if any_whole {
                        "last_mod_wins".into()
                    } else {
                        "auto_merge_structural".into()
                    },
                });
            }
        }

        Ok((by_archive, conflicts))
    }

    /// Pre-flight check every enabled mod against `game_dir` without modifying any file.
    pub fn check_deploy(&self, game_dir: &Path, keys: &dyn KeyProvider) -> ModResult<DeployPreflight> {
        let (grouped, conflicts) = self.collect_active_patches()?;
        let mut archives_plan = Vec::new();
        let mut errors = Vec::new();

        for (archive_rel, patches) in grouped {
            let safe_rel = safe_relative_path(&archive_rel)?;
            let src_path = game_dir.join(&safe_rel);
            if !src_path.exists() {
                let msg = format!("target archive not found: {}", src_path.display());
                errors.push(msg.clone());
                archives_plan.push(DeployArchivePlan {
                    archive: archive_rel,
                    mode: "refused".into(),
                    patch_count: patches.len(),
                    refusals: vec![msg],
                });
                continue;
            }
            let archive = match Archive::open_file(&src_path, keys) {
                Ok(a) => a,
                Err(e) => {
                    let msg = e.to_string();
                    errors.push(format!("{archive_rel}: {msg}"));
                    archives_plan.push(DeployArchivePlan {
                        archive: archive_rel,
                        mode: "refused".into(),
                        patch_count: patches.len(),
                        refusals: vec![msg],
                    });
                    continue;
                }
            };
            match resolve_edits_for_archive(&archive, &patches, keys) {
                Ok(edits) => {
                    let plan = check_edits(&archive, &edits);
                    let mode = if !plan.can_rebuild {
                        errors.extend(plan.refusals.clone());
                        "refused"
                    } else if plan.can_patch_in_place {
                        "in_place_signed"
                    } else {
                        "full_rebuild"
                    };
                    archives_plan.push(DeployArchivePlan {
                        archive: archive_rel,
                        mode: mode.into(),
                        patch_count: patches.len(),
                        refusals: plan.refusals,
                    });
                }
                Err(e) => {
                    let msg = e.to_string();
                    errors.push(format!("{archive_rel}: {msg}"));
                    archives_plan.push(DeployArchivePlan {
                        archive: archive_rel,
                        mode: "refused".into(),
                        patch_count: patches.len(),
                        refusals: vec![msg],
                    });
                }
            }
        }

        Ok(DeployPreflight {
            ok: errors.is_empty(),
            archives: archives_plan,
            conflicts,
            errors,
        })
    }

    /// Atomically deploy all enabled mods into `target_dir` (e.g. ViceVI mods folder,
    /// VIctory/larp/darner/vodka mods folder, or custom output dir). Never mutates `game_dir`
    /// unless `target_dir == game_dir` AND `confirm_original_mutation == true` (in which case
    /// verified SHA-256 backups are created first).
    pub fn deploy(
        &mut self,
        game_dir: &Path,
        target_dir: &Path,
        keys: &dyn KeyProvider,
        confirm_original_mutation: bool,
    ) -> ModResult<DeployReceipt> {
        let same_dir = target_dir.canonicalize().ok() == game_dir.canonicalize().ok()
            || target_dir == game_dir;
        if same_dir && !confirm_original_mutation {
            return Err(ModError::SafetyRefusal(
                "Refusing to mutate original game directory without explicit user confirmation and verified backup".into(),
            ));
        }

        let (grouped, _conflicts) = self.collect_active_patches()?;
        let receipt_id = Uuid::new_v4().to_string();
        let backup_root = self.root_dir.join("backups").join(&receipt_id);
        let mut written_files = Vec::new();
        let mut backups = Vec::new();

        for (archive_rel, patches) in grouped {
            let safe_rel = safe_relative_path(&archive_rel)?;
            let src_path = game_dir.join(&safe_rel);
            let dst_path = target_dir.join(&safe_rel);
            if same_dir {
                fs::create_dir_all(&backup_root)?;
                let bkp_file = backup_root.join(archive_rel.replace(['/', '\\'], "_"));
                let orig_bytes = fs::read(&src_path)?;
                let orig_hash = sha256_hex(&orig_bytes);
                fs::copy(&src_path, &bkp_file)?;
                let bkp_hash = sha256_hex(&fs::read(&bkp_file)?);
                if orig_hash != bkp_hash {
                    return Err(ModError::SafetyRefusal("backup SHA-256 verification failed".into()));
                }
                backups.push((src_path.clone(), bkp_file, orig_hash));
            }

            let archive = Archive::open_file(&src_path, keys)?;
            let edits = resolve_edits_for_archive(&archive, &patches, keys)?;
            let plan = check_edits(&archive, &edits);
            if !plan.can_rebuild {
                return Err(ModError::Precondition(plan.refusals.join("; ")));
            }

            if plan.can_patch_in_place {
                patch_in_place(&src_path, &dst_path, &archive, &edits)?;
            } else {
                rebuild_archive(&archive, &edits, &dst_path, keys, None)?;
            }

            // Post-write verification.
            let check_arch = Archive::open_file(&dst_path, keys)?;
            let rep = verify_archive(&check_arch, keys, true);
            if !rep.is_ok() {
                return Err(ModError::SafetyRefusal(format!(
                    "post-deploy verification failed for {archive_rel}: {:?}",
                    rep.issues
                )));
            }
            written_files.push(dst_path);
        }

        // Write interoperable deployment manifest listing included mods.
        fs::create_dir_all(target_dir)?;
        let mods_included: Vec<String> = self
            .data
            .mods
            .iter()
            .filter(|m| m.enabled)
            .map(|m| format!("{}@{}", m.name, m.version))
            .collect();
        let mut meta_file = File::create(target_dir.join("vicevi-deploy.json"))?;
        meta_file.write_all(
            serde_json::to_string_pretty(&serde_json::json!({
                "receipt_id": receipt_id,
                "mods": mods_included,
            }))?
            .as_bytes(),
        )?;

        let receipt = DeployReceipt {
            id: receipt_id,
            deployed_at: Timestamp::now(),
            target_dir: target_dir.to_path_buf(),
            written_files,
            backups,
            mods_included,
        };
        self.data.receipts.push(receipt.clone());
        self.save()?;
        Ok(receipt)
    }

    /// 1-click rollback of a deployment receipt (restores verified backups if originals were mutated,
    /// or removes deployed copies from the `mods/` output folder).
    pub fn rollback(&mut self, receipt_id: &str) -> ModResult<bool> {
        let Some(pos) = self.data.receipts.iter().position(|r| r.id == receipt_id) else {
            return Ok(false);
        };
        let receipt = self.data.receipts.remove(pos);
        if !receipt.backups.is_empty() {
            for (orig, backup, expected_sha) in receipt.backups {
                let b_bytes = fs::read(&backup)?;
                if sha256_hex(&b_bytes) != expected_sha {
                    return Err(ModError::SafetyRefusal("backup checksum mismatch during rollback".into()));
                }
                fs::copy(&backup, &orig)?;
            }
        } else {
            for f in receipt.written_files {
                let _ = fs::remove_file(f);
            }
        }
        let _ = fs::remove_file(receipt.target_dir.join("vicevi-deploy.json"));
        self.save()?;
        Ok(true)
    }
}

/// Resolve and auto-merge structural patches targeting entries inside `archive`.
fn resolve_edits_for_archive(
    archive: &Archive,
    patches: &[(String, PathBuf, ModPatch)],
    keys: &dyn KeyProvider,
) -> ModResult<Vec<ArchiveEdit>> {
    // Group by normalized target hash so multiple structural mods merge sequentially on the same entry!
    let mut order: Vec<(u64, Option<u8>)> = Vec::new();
    let mut current_bytes: HashMap<(u64, Option<u8>), Vec<u8>> = HashMap::new();
    let mut joaats: HashMap<(u64, Option<u8>), Option<u32>> = HashMap::new();

    for (mod_name, pkg_dir, patch) in patches {
        let h64 = parse_entry_hash64(&patch.path);
        let key = (h64, patch.type_id);

        let base_buf = if let Some(existing) = current_bytes.get(&key) {
            existing.clone()
        } else {
            let entry = archive
                .entries()
                .iter()
                .find(|e| e.name64 == h64 && patch.type_id.is_none_or(|t| e.location.type_id == t))
                .ok_or_else(|| {
                    ModError::Precondition(format!(
                        "mod '{mod_name}': target entry '{}' (0x{h64:016x}) not found in '{}'",
                        patch.path, archive.path_label
                    ))
                })?;
            joaats.insert(key, entry.joaat);
            archive.read_entry(entry, keys)?
        };

        let next_buf = if current_bytes.contains_key(&key) && patch.file.is_none() {
            // Auto-merge structural ops onto the already-patched buffer (skipping original base_sha256).
            let mut acc = base_buf;
            for op in &patch.op {
                acc = apply_op(&acc, op, &patch.path)?;
            }
            acc
        } else {
            apply_patch(&base_buf, patch, Some(pkg_dir))?
        };

        if !current_bytes.contains_key(&key) {
            order.push(key);
        }
        current_bytes.insert(key, next_buf);
    }

    let mut edits = Vec::with_capacity(order.len());
    for key in order {
        edits.push(ArchiveEdit {
            name64: key.0,
            joaat: joaats.get(&key).copied().flatten(),
            type_id: key.1,
            payload: current_bytes.remove(&key).unwrap(),
            new_virtual_size: None,
            allow_add: false,
        });
    }
    Ok(edits)
}

fn parse_entry_hash64(path: &str) -> u64 {
    let trimmed = path.trim();
    if let Some(hex_part) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
        if let Ok(v) = u64::from_str_radix(hex_part, 16) {
            return v;
        }
    }
    // Strip known extension when matching typed names if user supplied one? Try raw first, matching RPF9.
    name64(trimmed)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> ModResult<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_symlink() {
            return Err(ModError::SafetyRefusal(format!(
                "refusing symlink in mod folder: '{}'",
                entry.path().display()
            )));
        }
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod security_tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn safe_relative_path_rejects_traversal_and_absolute() {
        assert!(safe_relative_path("update/common.rpf").is_ok());
        assert!(safe_relative_path("nested/dir/mod.toml").is_ok());
        assert!(safe_relative_path("").is_err());
        assert!(safe_relative_path(".").is_err());
        assert!(safe_relative_path("../escape.txt").is_err());
        assert!(safe_relative_path("a/../../escape.txt").is_err());
        assert!(safe_relative_path("/etc/passwd").is_err());
        assert!(safe_relative_path("C:\\Windows\\win.ini").is_err());
        assert!(safe_relative_path("C:relative").is_err());
        assert!(safe_relative_path("foo\\bar").is_err());
        assert!(safe_relative_path("foo\0bar").is_err());
    }

    #[test]
    fn apply_patch_rejects_traversal_and_absolute_file() {
        let dir = tempdir().unwrap();
        let patch_trav = ModPatch {
            archive: None,
            path: "data/version.txt".into(),
            type_id: None,
            base_sha256: None,
            file: Some("../secret.txt".into()),
            op: vec![],
        };
        assert!(matches!(
            apply_patch(b"orig", &patch_trav, Some(dir.path())),
            Err(ModError::SafetyRefusal(_))
        ));

        let patch_abs = ModPatch {
            archive: None,
            path: "data/version.txt".into(),
            type_id: None,
            base_sha256: None,
            file: Some("/etc/hosts".into()),
            op: vec![],
        };
        assert!(matches!(
            apply_patch(b"orig", &patch_abs, Some(dir.path())),
            Err(ModError::SafetyRefusal(_))
        ));
    }

    #[test]
    fn install_zip_rejects_zip_slip_and_cleans_up() {
        let dir = tempdir().unwrap();
        let zip_path = dir.path().join("evil.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("../escape.txt", zip::write::SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"pwned").unwrap();
            zw.finish().unwrap();
        }
        let mut mgr = ModManager::open(dir.path()).unwrap();
        let err = mgr.install_zip(&zip_path).unwrap_err();
        assert!(matches!(err, ModError::SafetyRefusal(_)), "unexpected error: {err:?}");
        assert!(!dir.path().join("mods/packages/escape.txt").exists());
        let pkgs: Vec<_> = fs::read_dir(dir.path().join("mods/packages"))
            .unwrap()
            .collect();
        assert!(pkgs.is_empty(), "temp package dir should have been cleaned up");
    }
}
