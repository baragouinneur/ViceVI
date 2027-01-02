//! Multi-mod load order manager, conflict detection, structural auto-merge, pre-flight
//! verification, verified SHA-256 backups, atomic deployment, and 1-click rollback.

use crate::manifest::{ModAddonFile, ModManifest, ModMeta, ModPatch};
use crate::patch::{apply_op, apply_patch, parse_archive_chain, safe_relative_path, sha256_file};
use crate::{ModError, ModResult};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use vicevi_assets::texture::TtpfStore;
use vicevi_crypto::{KeyProvider, TOC_KEY_DEFAULT};
use vicevi_rpf9::{
    check_edits, name64, patch_in_place, rebuild_archive, verify_archive, Archive, ArchiveEdit,
    Entry, LooseResourceHeader, RebuildCryptoOptions,
};

const MAX_ZIP_ENTRIES: usize = 4096;
const MAX_ZIP_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB

type AddonItemInput = (String, Vec<u8>, Option<u8>, Option<u32>);
type PatchMetaEntry<'a> = (&'a ModPatch, Option<u32>, Option<u32>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeployTargetMode {
    #[default]
    Rpf9Rebuild,
    ViseLoose,
    OpenRageLoose,
    Hybrid,
}

impl DeployTargetMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rpf9Rebuild => "rpf9_rebuild",
            Self::ViseLoose => "vise_loose",
            Self::OpenRageLoose => "openrage_loose",
            Self::Hybrid => "hybrid",
        }
    }
}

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
    #[serde(default)]
    pub target_archives: Vec<String>,
    #[serde(default)]
    pub patch_count: usize,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub addon_count: usize,
}

fn manifest_metadata(manifest: &ModManifest) -> (Vec<String>, usize, String, usize) {
    let mut set = BTreeSet::new();
    for p in &manifest.patch {
        let arch = p
            .archive
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(manifest.meta.target_archive.as_str());
        if !arch.is_empty() {
            set.insert(arch.to_string());
        }
    }
    if set.is_empty() && !manifest.meta.target_archive.is_empty() {
        set.insert(manifest.meta.target_archive.clone());
    }
    let addon_count = manifest.addon.len();
    let mode = manifest
        .meta
        .mode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if manifest.patch.is_empty() && addon_count > 0 {
                "addon".into()
            } else if !manifest.patch.is_empty() && addon_count > 0 {
                "hybrid".into()
            } else {
                "replace".into()
            }
        });
    (
        set.into_iter().collect(),
        manifest.patch.len(),
        mode,
        addon_count,
    )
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
    pub mode: String, // "in_place_signed" | "full_rebuild" | "vise_loose" | "openrage_loose" | "refused"
    pub patch_count: usize,
    pub refusals: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeployPreflight {
    pub ok: bool,
    pub archives: Vec<DeployArchivePlan>,
    pub conflicts: Vec<ConflictReport>,
    pub errors: Vec<String>,
    #[serde(default)]
    pub deploy_mode: DeployTargetMode,
    #[serde(default)]
    pub addon_file_count: usize,
    #[serde(default)]
    pub loose_compatible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeployReceipt {
    pub id: String,
    pub deployed_at: Timestamp,
    pub target_dir: PathBuf,
    pub written_files: Vec<PathBuf>,
    pub backups: Vec<(PathBuf, PathBuf, String)>, // (original_or_target, backup_file, sha256)
    pub mods_included: Vec<String>,
    #[serde(default)]
    pub deploy_mode: Option<String>,
}

/// Deployment options controlling safety confirmation, deploy layout, nested `.rpf` depth, and opt-in re-encryption.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeployOptions {
    #[serde(default)]
    pub confirm_original_mutation: bool,
    #[serde(default)]
    pub reencrypt_ctr: bool,
    #[serde(default)]
    pub reencrypt_toc: bool,
    #[serde(default = "default_max_nested_depth")]
    pub max_nested_depth: usize,
    #[serde(default)]
    pub deploy_mode: DeployTargetMode,
}

fn default_max_nested_depth() -> usize {
    8
}

impl Default for DeployOptions {
    fn default() -> Self {
        Self {
            confirm_original_mutation: false,
            reencrypt_ctr: false,
            reencrypt_toc: false,
            max_nested_depth: default_max_nested_depth(),
            deploy_mode: DeployTargetMode::Rpf9Rebuild,
        }
    }
}

#[derive(Default)]
struct ArchiveNode {
    patches: Vec<(String, PathBuf, ModPatch)>,
    children: BTreeMap<String, ArchiveNode>,
}

impl ArchiveNode {
    fn insert(&mut self, nested_segments: &[String], item: (String, PathBuf, ModPatch)) {
        if let Some((first, rest)) = nested_segments.split_first() {
            self.children
                .entry(first.clone())
                .or_default()
                .insert(rest, item);
        } else {
            self.patches.push(item);
        }
    }

    fn total_patch_count(&self) -> usize {
        self.patches.len()
            + self
                .children
                .values()
                .map(ArchiveNode::total_patch_count)
                .sum::<usize>()
    }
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
        let mut data: RegistryData = if file.exists() {
            serde_json::from_slice(&fs::read(&file)?)?
        } else {
            RegistryData::default()
        };
        // Backfill real manifest metadata for legacy registry records.
        for m in &mut data.mods {
            if (m.target_archives.is_empty() && m.patch_count == 0 && m.addon_count == 0)
                || m.mode.is_none()
            {
                if let Ok(manifest) = ModManifest::load(&m.package_dir.join("mod.toml")) {
                    let (archives, count, mode, addon_count) = manifest_metadata(&manifest);
                    m.target_archives = archives;
                    m.patch_count = count;
                    m.mode = Some(mode);
                    m.addon_count = addon_count;
                }
            }
        }
        Ok(Self { root_dir, data })
    }

    pub fn save(&self) -> ModResult<()> {
        fs::create_dir_all(&self.root_dir)?;
        let file = self.root_dir.join("registry.json");
        let mut tmp = tempfile::NamedTempFile::new_in(&self.root_dir)?;
        tmp.write_all(&serde_json::to_vec_pretty(&self.data)?)?;
        tmp.flush()?;
        tmp.persist(&file).map_err(|e| e.error)?;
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
        let (target_archives, patch_count, mode, addon_count) = manifest_metadata(&manifest);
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
            target_archives,
            patch_count,
            mode: Some(mode),
            addon_count,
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
                        f.name()
                            .map(|s| s.into_owned())
                            .unwrap_or_else(|_| "<invalid>".into())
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
                    let copied =
                        std::io::copy(&mut f.take(remaining.saturating_add(1)), &mut out_file)?;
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
        let (target_archives, patch_count, mode, addon_count) = manifest_metadata(&manifest);
        let record = InstalledMod {
            id,
            name: manifest.meta.name,
            version: manifest.meta.version,
            description: manifest.meta.description,
            package_dir: dst,
            enabled: true,
            load_order: self.data.mods.len(),
            installed_at: Timestamp::now(),
            target_archives,
            patch_count,
            mode: Some(mode),
            addon_count,
        };
        self.data.mods.push(record.clone());
        self.save()?;
        Ok(record)
    }

    /// Create and install a non-destructive loose add-on mod package (`mode = "addon"`).
    /// Each item tuple is `(target_rel_path, payload_bytes, type_id, virtual_size)`.
    pub fn create_addon_mod(
        &mut self,
        name: &str,
        version: &str,
        description: &str,
        mount: Option<&str>,
        items: &[AddonItemInput],
    ) -> ModResult<InstalledMod> {
        if name.trim().is_empty() {
            return Err(ModError::Manifest("add-on mod name cannot be empty".into()));
        }
        if items.is_empty() {
            return Err(ModError::Manifest(
                "add-on mod must include at least one file".into(),
            ));
        }
        let clean_mount = match mount.map(str::trim).filter(|s| !s.is_empty()) {
            Some(m) => {
                let rel = safe_relative_path(m)?;
                Some(rel.to_string_lossy().replace('\\', "/"))
            }
            None => None,
        };

        let id = Uuid::new_v4().to_string();
        let dst = self.root_dir.join("packages").join(&id);
        let addon_dir = dst.join("addon");
        fs::create_dir_all(&addon_dir)?;

        let result: ModResult<ModManifest> = (|| {
            let mut addon_entries = Vec::with_capacity(items.len());
            for (idx, (target_path, payload, type_id, virtual_size)) in items.iter().enumerate() {
                let safe_target = safe_relative_path(target_path)?;
                let target_norm = safe_target.to_string_lossy().replace('\\', "/");
                let base_name = safe_target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("asset.bin");
                let rel_file = format!("addon/{idx}_{base_name}");
                let out_path = dst.join(&rel_file);
                if let Some(p) = out_path.parent() {
                    fs::create_dir_all(p)?;
                }
                fs::write(&out_path, payload)?;
                addon_entries.push(ModAddonFile {
                    target_path: target_norm,
                    file: rel_file,
                    type_id: *type_id,
                    virtual_size: *virtual_size,
                    mount: clean_mount.clone(),
                });
            }
            let manifest = ModManifest {
                meta: ModMeta {
                    name: name.trim().to_string(),
                    version: if version.trim().is_empty() {
                        "1.0.0".into()
                    } else {
                        version.trim().to_string()
                    },
                    description: description.trim().to_string(),
                    author: String::new(),
                    target_archive: String::new(),
                    mode: Some("addon".into()),
                },
                patch: Vec::new(),
                addon: addon_entries,
            };
            manifest.save(&dst.join("mod.toml"))?;
            Ok(manifest)
        })();

        let manifest = match result {
            Ok(m) => m,
            Err(e) => {
                let _ = fs::remove_dir_all(&dst);
                return Err(e);
            }
        };
        let (target_archives, patch_count, mode, addon_count) = manifest_metadata(&manifest);
        let record = InstalledMod {
            id,
            name: manifest.meta.name,
            version: manifest.meta.version,
            description: manifest.meta.description,
            package_dir: dst,
            enabled: true,
            load_order: self.data.mods.len(),
            installed_at: Timestamp::now(),
            target_archives,
            patch_count,
            mode: Some(mode),
            addon_count,
        };
        self.data.mods.push(record.clone());
        self.save()?;
        Ok(record)
    }

    /// Uninstall a mod from the registry and safely remove its package folder inside `mods/packages/`.
    pub fn uninstall_mod(&mut self, mod_id: &str) -> ModResult<bool> {
        let Some(pos) = self.data.mods.iter().position(|m| m.id == mod_id) else {
            return Ok(false);
        };
        let removed = self.data.mods.remove(pos);
        for (idx, m) in self.data.mods.iter_mut().enumerate() {
            m.load_order = idx;
        }
        self.save()?;
        let packages_root = self.root_dir.join("packages");
        if removed.package_dir.exists() {
            if let (Ok(root_canon), Ok(pkg_canon)) = (
                packages_root.canonicalize(),
                removed.package_dir.canonicalize(),
            ) {
                if pkg_canon.starts_with(&root_canon) && pkg_canon != root_canon {
                    let _ = fs::remove_dir_all(&pkg_canon);
                }
            }
        }
        Ok(true)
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

    /// Collect enabled patches grouped by archive specification, detecting conflicts canonically by
    /// `(archive, entry_hash64, type_id)` and distinguishing structural auto-merge from whole-file overrides.
    #[allow(clippy::type_complexity)]
    pub fn collect_active_patches(
        &self,
    ) -> ModResult<(
        BTreeMap<String, Vec<(String, PathBuf, ModPatch)>>,
        Vec<ConflictReport>,
    )> {
        self.collect_active_patches_with_depth(default_max_nested_depth())
    }

    #[allow(clippy::type_complexity)]
    pub fn collect_active_patches_with_depth(
        &self,
        max_nested_depth: usize,
    ) -> ModResult<(
        BTreeMap<String, Vec<(String, PathBuf, ModPatch)>>,
        Vec<ConflictReport>,
    )> {
        let mut sorted = self.data.mods.clone();
        sorted.sort_by_key(|m| m.load_order);

        let mut by_archive: BTreeMap<String, Vec<(String, PathBuf, ModPatch)>> = BTreeMap::new();
        let mut touched_by: HashMap<(String, u64, Option<u8>), (String, Vec<(String, bool)>)> =
            HashMap::new();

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
                parse_archive_chain(&archive, max_nested_depth)?;
                let is_whole = patch.file.is_some();
                let h64 = parse_entry_hash64(&patch.path);
                let key = (archive.clone(), h64, patch.type_id);
                let entry_slot = touched_by
                    .entry(key)
                    .or_insert_with(|| (patch.path.clone(), Vec::new()));
                entry_slot.1.push((m.name.clone(), is_whole));
                by_archive.entry(archive).or_default().push((
                    m.name.clone(),
                    m.package_dir.clone(),
                    patch,
                ));
            }
        }

        let mut conflicts = Vec::new();
        for ((archive, _h64, _tid), (entry_path, owners)) in touched_by {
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

    /// Collect all enabled add-on entries in load order.
    pub fn collect_active_addons(&self) -> ModResult<Vec<(String, PathBuf, ModAddonFile)>> {
        let mut sorted = self.data.mods.clone();
        sorted.sort_by_key(|m| m.load_order);
        let mut out = Vec::new();
        for m in sorted.into_iter().filter(|m| m.enabled) {
            let manifest = ModManifest::load(&m.package_dir.join("mod.toml"))?;
            for addon in manifest.addon {
                out.push((m.name.clone(), m.package_dir.clone(), addon));
            }
        }
        Ok(out)
    }

    /// Pre-flight check every enabled mod against `game_dir` without modifying any file.
    pub fn check_deploy(
        &self,
        game_dir: &Path,
        keys: &dyn KeyProvider,
    ) -> ModResult<DeployPreflight> {
        self.check_deploy_with_options(
            game_dir,
            keys,
            default_max_nested_depth(),
            DeployTargetMode::Rpf9Rebuild,
        )
    }

    /// Pre-flight check every enabled mod against `game_dir`, allowing a custom `max_nested_depth`.
    pub fn check_deploy_with_depth(
        &self,
        game_dir: &Path,
        keys: &dyn KeyProvider,
        max_nested_depth: usize,
    ) -> ModResult<DeployPreflight> {
        self.check_deploy_with_options(
            game_dir,
            keys,
            max_nested_depth,
            DeployTargetMode::Rpf9Rebuild,
        )
    }

    /// Pre-flight check every enabled mod for the requested deployment target mode.
    pub fn check_deploy_with_options(
        &self,
        game_dir: &Path,
        keys: &dyn KeyProvider,
        max_nested_depth: usize,
        deploy_mode: DeployTargetMode,
    ) -> ModResult<DeployPreflight> {
        let (grouped, conflicts) = self.collect_active_patches_with_depth(max_nested_depth)?;
        let tree = build_archive_tree(grouped, max_nested_depth)?;
        let addons = self.collect_active_addons()?;
        let addon_file_count = addons.len();

        let mut archives_plan = Vec::new();
        let mut errors = Vec::new();

        for (mod_name, pkg_dir, addon) in &addons {
            if let Err(e) = safe_relative_path(&addon.target_path) {
                errors.push(format!("mod '{mod_name}' add-on target invalid: {e}"));
            }
            match safe_relative_path(&addon.file) {
                Ok(rel) => {
                    if !pkg_dir.join(rel).is_file() {
                        errors.push(format!(
                            "mod '{mod_name}' add-on payload missing: {}",
                            addon.file
                        ));
                    }
                }
                Err(e) => errors.push(format!("mod '{mod_name}' add-on file invalid: {e}")),
            }
            if let Some(ref mount) = addon.mount {
                if !mount.trim().is_empty() {
                    if let Err(e) = safe_relative_path(mount) {
                        errors.push(format!("mod '{mod_name}' add-on mount invalid: {e}"));
                    }
                }
            }
        }

        if deploy_mode == DeployTargetMode::Rpf9Rebuild && addon_file_count > 0 {
            errors.push(format!(
                "Enabled mods contain {addon_file_count} add-on file(s); switch deploy mode to vise_loose, openrage_loose, or hybrid"
            ));
        }

        let is_pure_loose = matches!(
            deploy_mode,
            DeployTargetMode::ViseLoose | DeployTargetMode::OpenRageLoose
        );
        for (outer_rel, node) in tree {
            let total_patches = node.total_patch_count();
            if outer_rel == crate::LOOSE_FILES_ARCHIVE {
                match resolve_loose_file_edits(game_dir, &node) {
                    Ok(_) => archives_plan.push(DeployArchivePlan {
                        archive: outer_rel,
                        mode: "loose_files".into(),
                        patch_count: total_patches,
                        refusals: Vec::new(),
                    }),
                    Err(e) => {
                        let msg = e.to_string();
                        errors.push(format!("{outer_rel}: {msg}"));
                        archives_plan.push(DeployArchivePlan {
                            archive: outer_rel,
                            mode: "refused".into(),
                            patch_count: total_patches,
                            refusals: vec![msg],
                        });
                    }
                }
                continue;
            }
            if is_loose_ttpf_target(&outer_rel) {
                match resolve_loose_ttpf_edit(game_dir, &outer_rel, &node) {
                    Ok(_) => archives_plan.push(DeployArchivePlan {
                        archive: outer_rel,
                        mode: "loose_ttpf".into(),
                        patch_count: total_patches,
                        refusals: Vec::new(),
                    }),
                    Err(e) => {
                        let msg = e.to_string();
                        errors.push(format!("{outer_rel}: {msg}"));
                        archives_plan.push(DeployArchivePlan {
                            archive: outer_rel,
                            mode: "refused".into(),
                            patch_count: total_patches,
                            refusals: vec![msg],
                        });
                    }
                }
                continue;
            }
            let safe_rel = safe_relative_path(&outer_rel)?;
            let src_path = game_dir.join(&safe_rel);
            if !src_path.exists() {
                let msg = format!("target archive not found: {}", src_path.display());
                errors.push(msg.clone());
                archives_plan.push(DeployArchivePlan {
                    archive: outer_rel,
                    mode: "refused".into(),
                    patch_count: total_patches,
                    refusals: vec![msg],
                });
                continue;
            }
            let archive = match Archive::open_file(&src_path, keys) {
                Ok(a) => a,
                Err(e) => {
                    let msg = e.to_string();
                    errors.push(format!("{outer_rel}: {msg}"));
                    archives_plan.push(DeployArchivePlan {
                        archive: outer_rel,
                        mode: "refused".into(),
                        patch_count: total_patches,
                        refusals: vec![msg],
                    });
                    continue;
                }
            };
            let (mode, refusals) = if is_pure_loose {
                match check_loose_node(&archive, &node, keys) {
                    Ok(()) => (deploy_mode.as_str().to_string(), Vec::new()),
                    Err(msg) => ("refused".into(), vec![msg]),
                }
            } else {
                check_deploy_node(&archive, &node, keys)
            };
            if mode == "refused" {
                errors.extend(refusals.iter().map(|r| format!("{outer_rel}: {r}")));
            }
            archives_plan.push(DeployArchivePlan {
                archive: outer_rel,
                mode,
                patch_count: total_patches,
                refusals,
            });
        }

        let ok = errors.is_empty();
        let loose_compatible = if is_pure_loose {
            ok
        } else {
            addons.iter().all(|(_, pkg_dir, addon)| {
                safe_relative_path(&addon.target_path).is_ok()
                    && safe_relative_path(&addon.file).is_ok_and(|rel| pkg_dir.join(rel).is_file())
            }) && archives_plan.iter().all(|a| {
                !a.archive.is_empty()
                    && (a.archive == crate::LOOSE_FILES_ARCHIVE
                        || game_dir.join(&a.archive).exists())
            })
        };

        Ok(DeployPreflight {
            ok,
            archives: archives_plan,
            conflicts,
            errors,
            deploy_mode,
            addon_file_count,
            loose_compatible,
        })
    }

    /// Atomically deploy all enabled mods into `target_dir` with default `DeployOptions`.
    pub fn deploy(
        &mut self,
        game_dir: &Path,
        target_dir: &Path,
        keys: &dyn KeyProvider,
        confirm_original_mutation: bool,
    ) -> ModResult<DeployReceipt> {
        self.deploy_with_options(
            game_dir,
            target_dir,
            keys,
            &DeployOptions {
                confirm_original_mutation,
                ..Default::default()
            },
        )
    }

    /// Atomically deploy all enabled mods into `target_dir`, supporting `rpf9_rebuild`,
    /// `vise_loose`, `openrage_loose`, and `hybrid` modes, nested `.rpf` repack via `::`,
    /// and opt-in `reencrypt_ctr` / `reencrypt_toc`.
    /// Never mutates `game_dir` `.rpf` archives unless `opts.confirm_original_mutation == true`
    /// (in which case streaming SHA-256 verified backups are created first).
    /// If any step fails mid-deploy, every earlier file mutated/written in this run is rolled back.
    pub fn deploy_with_options(
        &mut self,
        game_dir: &Path,
        target_dir: &Path,
        keys: &dyn KeyProvider,
        opts: &DeployOptions,
    ) -> ModResult<DeployReceipt> {
        let same_dir = target_dir.canonicalize().ok() == game_dir.canonicalize().ok()
            || target_dir == game_dir;
        let (grouped, _conflicts) =
            self.collect_active_patches_with_depth(opts.max_nested_depth)?;
        let tree = build_archive_tree(grouped, opts.max_nested_depth)?;
        let addons = self.collect_active_addons()?;

        if opts.deploy_mode == DeployTargetMode::Rpf9Rebuild && !addons.is_empty() {
            return Err(ModError::Precondition(format!(
                "Enabled mods contain {} add-on file(s); switch deploy mode to vise_loose, openrage_loose, or hybrid",
                addons.len()
            )));
        }

        let mutates_rpfs = matches!(
            opts.deploy_mode,
            DeployTargetMode::Rpf9Rebuild | DeployTargetMode::Hybrid
        ) && !tree.is_empty();
        if same_dir && mutates_rpfs && !opts.confirm_original_mutation {
            return Err(ModError::SafetyRefusal(
                "Refusing to mutate original game directory without explicit user confirmation and verified backup".into(),
            ));
        }

        let receipt_id = Uuid::new_v4().to_string();
        let backup_root = self.root_dir.join("backups").join(&receipt_id);
        let temp_work = tempfile::tempdir_in(&self.root_dir)?;
        let mut written_files: Vec<PathBuf> = Vec::new();
        let mut backups: Vec<(PathBuf, PathBuf, String)> = Vec::new();

        let deploy_res: ModResult<()> = (|| {
            match opts.deploy_mode {
                DeployTargetMode::Rpf9Rebuild | DeployTargetMode::Hybrid => {
                    for (outer_rel, node) in tree {
                        if outer_rel == crate::LOOSE_FILES_ARCHIVE {
                            let loose_edits = resolve_loose_file_edits(game_dir, &node)?;
                            for (safe_rel, rel_key, new_bytes) in loose_edits {
                                let src_path = game_dir.join(&safe_rel);
                                let dst_path = target_dir.join(&safe_rel);
                                if let Some(parent) = dst_path.parent() {
                                    fs::create_dir_all(parent)?;
                                }
                                if same_dir {
                                    fs::create_dir_all(&backup_root)?;
                                    let bkp_file = backup_root.join(format!(
                                        "loose_{}",
                                        rel_key.replace(['/', '\\'], "_")
                                    ));
                                    let orig_hash = sha256_file(&src_path)?;
                                    fs::copy(&src_path, &bkp_file)?;
                                    let bkp_hash = sha256_file(&bkp_file)?;
                                    if orig_hash != bkp_hash {
                                        return Err(ModError::SafetyRefusal(
                                            "backup SHA-256 verification failed".into(),
                                        ));
                                    }
                                    backups.push((src_path.clone(), bkp_file, orig_hash));
                                    let stage_dst = dst_path.with_file_name(format!(
                                        ".{}.vicevi-stage",
                                        dst_path.file_name().unwrap_or_default().to_string_lossy()
                                    ));
                                    fs::write(&stage_dst, &new_bytes)?;
                                    if let Err(e) = fs::rename(&stage_dst, &dst_path) {
                                        let _ = fs::remove_file(&stage_dst);
                                        return Err(e.into());
                                    }
                                } else {
                                    fs::write(&dst_path, &new_bytes)?;
                                }
                                written_files.push(dst_path);
                            }
                            continue;
                        }
                        if is_loose_ttpf_target(&outer_rel) {
                            let (safe_rel, new_bytes) =
                                resolve_loose_ttpf_edit(game_dir, &outer_rel, &node)?;
                            let src_path = game_dir.join(&safe_rel);
                            let dst_path = target_dir.join(&safe_rel);
                            if let Some(parent) = dst_path.parent() {
                                fs::create_dir_all(parent)?;
                            }
                            if same_dir {
                                fs::create_dir_all(&backup_root)?;
                                let bkp_file = backup_root
                                    .join(format!("ttpf_{}", outer_rel.replace(['/', '\\'], "_")));
                                let orig_hash = sha256_file(&src_path)?;
                                fs::copy(&src_path, &bkp_file)?;
                                let bkp_hash = sha256_file(&bkp_file)?;
                                if orig_hash != bkp_hash {
                                    return Err(ModError::SafetyRefusal(
                                        "backup SHA-256 verification failed".into(),
                                    ));
                                }
                                backups.push((src_path.clone(), bkp_file, orig_hash));
                                let stage_dst = dst_path.with_file_name(format!(
                                    ".{}.vicevi-stage",
                                    dst_path.file_name().unwrap_or_default().to_string_lossy()
                                ));
                                fs::write(&stage_dst, &new_bytes)?;
                                if let Err(e) = fs::rename(&stage_dst, &dst_path) {
                                    let _ = fs::remove_file(&stage_dst);
                                    return Err(e.into());
                                }
                            } else {
                                fs::write(&dst_path, &new_bytes)?;
                            }
                            written_files.push(dst_path.clone());
                            let verified = TtpfStore::open(&dst_path).map_err(|e| {
                                ModError::SafetyRefusal(format!(
                                    "post-deploy .ttpf verification failed for {outer_rel}: {e}"
                                ))
                            })?;
                            if verified.has_bcpack_chunks() {
                                return Err(ModError::SafetyRefusal(format!(
                                    "post-deploy .ttpf verification failed for {outer_rel}: unexpected BCPack chunks"
                                )));
                            }
                            verified.textures().map_err(|e| {
                                ModError::SafetyRefusal(format!(
                                    "post-deploy .ttpf texture table invalid for {outer_rel}: {e}"
                                ))
                            })?;
                            continue;
                        }
                        let safe_rel = safe_relative_path(&outer_rel)?;
                        let src_path = game_dir.join(&safe_rel);
                        let dst_path = target_dir.join(&safe_rel);

                        let archive = Archive::open_file(&src_path, keys)?;
                        let edits =
                            apply_nested_node(&archive, &node, opts, keys, temp_work.path())?;
                        let plan = check_edits(&archive, &edits);
                        if !plan.can_rebuild {
                            return Err(ModError::Precondition(plan.refusals.join("; ")));
                        }
                        let can_in_place = node.children.is_empty()
                            && plan.can_patch_in_place
                            && !opts.reencrypt_toc
                            && !opts.reencrypt_ctr;
                        let crypto_opts = build_crypto_options(&archive, opts, keys)?;

                        if same_dir {
                            fs::create_dir_all(&backup_root)?;
                            let bkp_file = backup_root.join(outer_rel.replace(['/', '\\'], "_"));
                            let orig_hash = sha256_file(&src_path)?;
                            fs::copy(&src_path, &bkp_file)?;
                            let bkp_hash = sha256_file(&bkp_file)?;
                            if orig_hash != bkp_hash {
                                return Err(ModError::SafetyRefusal(
                                    "backup SHA-256 verification failed".into(),
                                ));
                            }
                            backups.push((src_path.clone(), bkp_file, orig_hash));
                        }

                        if same_dir {
                            let stage_dst = dst_path.with_file_name(format!(
                                ".{}.vicevi-stage",
                                dst_path.file_name().unwrap_or_default().to_string_lossy()
                            ));
                            let write_res = if can_in_place {
                                patch_in_place(&src_path, &stage_dst, &archive, &edits)
                            } else {
                                rebuild_archive(
                                    &archive,
                                    &edits,
                                    &stage_dst,
                                    keys,
                                    crypto_opts.as_ref(),
                                )
                            };
                            if let Err(e) = write_res {
                                let _ = fs::remove_file(&stage_dst);
                                return Err(e.into());
                            }
                            drop(archive);
                            if let Err(e) = fs::rename(&stage_dst, &dst_path) {
                                let _ = fs::remove_file(&stage_dst);
                                return Err(e.into());
                            }
                        } else {
                            if can_in_place {
                                patch_in_place(&src_path, &dst_path, &archive, &edits)?;
                            } else {
                                rebuild_archive(
                                    &archive,
                                    &edits,
                                    &dst_path,
                                    keys,
                                    crypto_opts.as_ref(),
                                )?;
                            }
                            drop(archive);
                        }

                        written_files.push(dst_path.clone());

                        let check_arch = Archive::open_file(&dst_path, keys)?;
                        let rep = verify_archive(&check_arch, keys, true);
                        if !rep.is_ok() {
                            return Err(ModError::SafetyRefusal(format!(
                                "post-deploy verification failed for {outer_rel}: {:?}",
                                rep.issues
                            )));
                        }
                    }

                    if opts.deploy_mode == DeployTargetMode::Hybrid {
                        write_vise_loose_addons(target_dir, &addons, &mut written_files)?;
                    }
                }
                DeployTargetMode::ViseLoose => {
                    for (outer_rel, node) in tree {
                        if outer_rel == crate::LOOSE_FILES_ARCHIVE {
                            let loose_edits = resolve_loose_file_edits(game_dir, &node)?;
                            for (safe_rel, _rel_key, new_bytes) in loose_edits {
                                let dst_path = target_dir
                                    .join("mods")
                                    .join("stream")
                                    .join("loose")
                                    .join(&safe_rel);
                                if let Some(parent) = dst_path.parent() {
                                    fs::create_dir_all(parent)?;
                                }
                                fs::write(&dst_path, &new_bytes)?;
                                written_files.push(dst_path);
                            }
                            continue;
                        }
                        if is_loose_ttpf_target(&outer_rel) {
                            let (safe_rel, new_bytes) =
                                resolve_loose_ttpf_edit(game_dir, &outer_rel, &node)?;
                            let dst_path = target_dir
                                .join("mods")
                                .join("stream")
                                .join("loose")
                                .join(&safe_rel);
                            if let Some(parent) = dst_path.parent() {
                                fs::create_dir_all(parent)?;
                            }
                            fs::write(&dst_path, &new_bytes)?;
                            written_files.push(dst_path);
                            continue;
                        }
                        let safe_rel = safe_relative_path(&outer_rel)?;
                        let src_path = game_dir.join(&safe_rel);
                        let archive = Archive::open_file(&src_path, keys)?;
                        let device = archive_device_name(&outer_rel);
                        let mut loose_items = Vec::new();
                        collect_loose_node_outputs(
                            &archive,
                            &node,
                            &device,
                            keys,
                            &mut loose_items,
                        )?;
                        write_vise_loose_outputs(target_dir, &loose_items, &mut written_files)?;
                    }
                    write_vise_loose_addons(target_dir, &addons, &mut written_files)?;
                }
                DeployTargetMode::OpenRageLoose => {
                    let mut sorted_mods = self.data.mods.clone();
                    sorted_mods.sort_by_key(|m| m.load_order);
                    let mut used_slugs = BTreeSet::new();
                    for m in sorted_mods.into_iter().filter(|m| m.enabled) {
                        let manifest = ModManifest::load(&m.package_dir.join("mod.toml"))?;
                        let base_slug = sanitize_mod_slug(&m.name);
                        let slug = if used_slugs.insert(base_slug.clone()) {
                            base_slug
                        } else {
                            let short = &m.id[..8.min(m.id.len())];
                            let alt = format!("{base_slug}-{short}");
                            used_slugs.insert(alt.clone());
                            alt
                        };
                        write_openrage_mod_dir(
                            game_dir,
                            target_dir,
                            &slug,
                            &m,
                            &manifest,
                            opts.max_nested_depth,
                            keys,
                            &mut written_files,
                        )?;
                    }
                }
            }
            Ok(())
        })();

        if let Err(err) = deploy_res {
            rollback_files(&backups, &written_files, target_dir);
            return Err(err);
        }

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
                "deploy_mode": opts.deploy_mode.as_str(),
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
            deploy_mode: Some(opts.deploy_mode.as_str().into()),
        };
        self.data.receipts.push(receipt.clone());
        self.save()?;
        Ok(receipt)
    }

    /// 1-click rollback of a deployment receipt (restores streaming SHA-256 verified backups
    /// if originals were mutated, and removes any deployed copies or loose add-on files).
    pub fn rollback(&mut self, receipt_id: &str) -> ModResult<bool> {
        let Some(pos) = self.data.receipts.iter().position(|r| r.id == receipt_id) else {
            return Ok(false);
        };
        let receipt = self.data.receipts.remove(pos);
        let backed_up_targets: BTreeSet<PathBuf> = receipt
            .backups
            .iter()
            .map(|(orig, _, _)| orig.clone())
            .collect();
        if !receipt.backups.is_empty() {
            for (orig, backup, expected_sha) in &receipt.backups {
                if sha256_file(backup)? != *expected_sha {
                    return Err(ModError::SafetyRefusal(
                        "backup checksum mismatch during rollback".into(),
                    ));
                }
                fs::copy(backup, orig)?;
            }
            for f in &receipt.written_files {
                if !backed_up_targets.contains(f) {
                    let _ = fs::remove_file(f);
                }
            }
        } else {
            for f in &receipt.written_files {
                let _ = fs::remove_file(f);
            }
        }
        let mods_dir = receipt.target_dir.join("mods");
        if mods_dir.is_dir() {
            prune_empty_dirs(&mods_dir);
        }
        let _ = fs::remove_file(receipt.target_dir.join("vicevi-deploy.json"));
        self.save()?;
        Ok(true)
    }

    /// Load an installed mod's `mod.toml` manifest for visual editing.
    pub fn read_manifest(&self, mod_id: &str) -> ModResult<ModManifest> {
        let m = self
            .data
            .mods
            .iter()
            .find(|m| m.id == mod_id)
            .ok_or_else(|| ModError::Manifest(format!("mod '{mod_id}' not found")))?;
        ModManifest::load(&m.package_dir.join("mod.toml"))
    }

    /// Create or update an installed mod's `mod.toml` manifest after validating paths.
    pub fn save_manifest(
        &mut self,
        mod_id: Option<&str>,
        manifest: &ModManifest,
    ) -> ModResult<InstalledMod> {
        if manifest.meta.name.trim().is_empty() {
            return Err(ModError::Manifest("mod name cannot be empty".into()));
        }
        for p in &manifest.patch {
            let arch = p
                .archive
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(manifest.meta.target_archive.as_str());
            if !arch.is_empty() {
                parse_archive_chain(arch, default_max_nested_depth())?;
            }
            if let Some(ref f) = p.file {
                if !f.is_empty() {
                    safe_relative_path(f)?;
                }
            }
        }
        for a in &manifest.addon {
            safe_relative_path(&a.target_path)?;
            safe_relative_path(&a.file)?;
            if let Some(ref mount) = a.mount {
                if !mount.trim().is_empty() {
                    safe_relative_path(mount)?;
                }
            }
        }
        let (target_archives, patch_count, mode, addon_count) = manifest_metadata(manifest);

        if let Some(id) = mod_id.filter(|s| !s.trim().is_empty()) {
            let m = self
                .data
                .mods
                .iter_mut()
                .find(|m| m.id == id)
                .ok_or_else(|| ModError::Manifest(format!("mod '{id}' not found")))?;
            let manifest_path = m.package_dir.join("mod.toml");
            let toml_text = toml::to_string_pretty(manifest)
                .map_err(|e| ModError::Manifest(format!("TOML serialize failed: {e}")))?;
            let mut tmp = tempfile::NamedTempFile::new_in(&m.package_dir)?;
            tmp.write_all(toml_text.as_bytes())?;
            tmp.flush()?;
            tmp.persist(&manifest_path).map_err(|e| e.error)?;
            m.name = manifest.meta.name.clone();
            m.version = manifest.meta.version.clone();
            m.description = manifest.meta.description.clone();
            m.target_archives = target_archives;
            m.patch_count = patch_count;
            m.mode = Some(mode);
            m.addon_count = addon_count;
            let updated = m.clone();
            self.save()?;
            Ok(updated)
        } else {
            let id = Uuid::new_v4().to_string();
            let dst = self.root_dir.join("packages").join(&id);
            fs::create_dir_all(&dst)?;
            if let Err(e) = manifest.save(&dst.join("mod.toml")) {
                let _ = fs::remove_dir_all(&dst);
                return Err(e);
            }
            let record = InstalledMod {
                id,
                name: manifest.meta.name.clone(),
                version: manifest.meta.version.clone(),
                description: manifest.meta.description.clone(),
                package_dir: dst,
                enabled: true,
                load_order: self.data.mods.len(),
                installed_at: Timestamp::now(),
                target_archives,
                patch_count,
                mode: Some(mode),
                addon_count,
            };
            self.data.mods.push(record.clone());
            self.save()?;
            Ok(record)
        }
    }
}

#[allow(clippy::type_complexity)]
fn build_archive_tree(
    grouped: BTreeMap<String, Vec<(String, PathBuf, ModPatch)>>,
    max_depth: usize,
) -> ModResult<BTreeMap<String, ArchiveNode>> {
    let mut tree: BTreeMap<String, ArchiveNode> = BTreeMap::new();
    for (spec, patches) in grouped {
        let chain = parse_archive_chain(&spec, max_depth)?;
        let outer = chain[0].clone();
        let nested = &chain[1..];
        let node = tree.entry(outer).or_default();
        for item in patches {
            node.insert(nested, item);
        }
    }
    Ok(tree)
}

fn find_nested_entry<'a>(archive: &'a Archive, segment: &str) -> ModResult<&'a Entry> {
    let trimmed = segment.trim();
    let h_full = parse_entry_hash64(trimmed);
    let h_stem = trimmed
        .strip_suffix(".rpf")
        .or_else(|| trimmed.strip_suffix(".RPF"))
        .map(name64);
    let base = trimmed.rsplit_once('/').map(|(_, b)| b).unwrap_or(trimmed);
    let h_base_stem = base
        .strip_suffix(".rpf")
        .or_else(|| base.strip_suffix(".RPF"))
        .map(name64);
    let h_base = name64(base);

    archive
        .entries()
        .iter()
        .find(|e| {
            e.is_nested_rpf()
                && (e.name64 == h_full
                    || h_stem.is_some_and(|h| e.name64 == h)
                    || e.name64 == h_base
                    || h_base_stem.is_some_and(|h| e.name64 == h))
        })
        .ok_or_else(|| {
            ModError::Precondition(format!(
                "nested archive '{}' not found in '{}'",
                segment, archive.path_label
            ))
        })
}

fn build_crypto_options(
    archive: &Archive,
    opts: &DeployOptions,
    keys: &dyn KeyProvider,
) -> ModResult<Option<RebuildCryptoOptions<'static>>> {
    if !opts.reencrypt_ctr && !opts.reencrypt_toc {
        return Ok(None);
    }
    if !opts.reencrypt_toc {
        return Ok(Some(RebuildCryptoOptions {
            encrypt_toc: false,
            reencrypt_ctr: true,
            outer_iv: [0u8; 16],
            chunk1_key_id: 0,
            chunk1_iv: [0u8; 16],
            rsa_private_key: None,
        }));
    }
    let outer_iv = keys.toc_iv(4).map_err(|e| {
        ModError::Precondition(format!("cannot re-encrypt TOC (missing IV 4): {e}"))
    })?;
    keys.encrypt_tables().map_err(|e| {
        ModError::Precondition(format!("cannot re-encrypt TOC (missing tables): {e}"))
    })?;
    keys.encrypt_key(TOC_KEY_DEFAULT).map_err(|e| {
        ModError::Precondition(format!("cannot re-encrypt TOC (missing outer key): {e}"))
    })?;
    let (chunk1_key_id, chunk1_iv) = match archive.toc.chunk_key {
        Some(ck) => (ck.key_id, ck.iv),
        None => (TOC_KEY_DEFAULT, outer_iv),
    };
    keys.encrypt_key(chunk1_key_id).map_err(|e| {
        ModError::Precondition(format!(
            "cannot re-encrypt TOC (missing chunk1 key 0x{chunk1_key_id:08X}): {e}"
        ))
    })?;
    Ok(Some(RebuildCryptoOptions {
        encrypt_toc: true,
        reencrypt_ctr: opts.reencrypt_ctr,
        outer_iv,
        chunk1_key_id,
        chunk1_iv,
        rsa_private_key: None,
    }))
}

fn check_deploy_node(
    archive: &Archive,
    node: &ArchiveNode,
    keys: &dyn KeyProvider,
) -> (String, Vec<String>) {
    let mut refusals = Vec::new();
    let mut edits = match resolve_edits_for_archive(archive, &node.patches, keys) {
        Ok(e) => e,
        Err(e) => return ("refused".into(), vec![e.to_string()]),
    };

    for (seg, child_node) in &node.children {
        let entry = match find_nested_entry(archive, seg) {
            Ok(e) => e,
            Err(e) => {
                refusals.push(e.to_string());
                continue;
            }
        };
        if edits
            .iter()
            .any(|ed| ed.name64 == entry.name64 && ed.type_id == Some(entry.location.type_id))
        {
            refusals.push(format!(
                "conflicting patch: nested archive '{seg}' is both replaced directly and patched inside"
            ));
            continue;
        }
        let child_bytes = match archive.read_entry(entry, keys) {
            Ok(b) => b,
            Err(e) => {
                refusals.push(format!("{seg}: {e}"));
                continue;
            }
        };
        let child_arch = match Archive::open_bytes(child_bytes.clone(), seg, keys) {
            Ok(a) => a,
            Err(e) => {
                refusals.push(format!("{seg}: {e}"));
                continue;
            }
        };
        let (child_mode, child_refusals) = check_deploy_node(&child_arch, child_node, keys);
        if child_mode == "refused" {
            for r in child_refusals {
                refusals.push(format!("{seg}: {r}"));
            }
        }
        drop(child_arch);
        edits.push(ArchiveEdit {
            name64: entry.name64,
            joaat: entry.joaat,
            type_id: Some(entry.location.type_id),
            payload: child_bytes,
            new_virtual_size: None,
            allow_add: false,
        });
    }

    let plan = check_edits(archive, &edits);
    if !plan.can_rebuild {
        refusals.extend(plan.refusals);
    }
    if !refusals.is_empty() {
        ("refused".into(), refusals)
    } else if node.children.is_empty() && plan.can_patch_in_place {
        ("in_place_signed".into(), Vec::new())
    } else {
        ("full_rebuild".into(), Vec::new())
    }
}

fn apply_nested_node(
    archive: &Archive,
    node: &ArchiveNode,
    opts: &DeployOptions,
    keys: &dyn KeyProvider,
    work_dir: &Path,
) -> ModResult<Vec<ArchiveEdit>> {
    let mut edits = resolve_edits_for_archive(archive, &node.patches, keys)?;
    for (seg, child_node) in &node.children {
        let entry = find_nested_entry(archive, seg)?;
        if edits
            .iter()
            .any(|ed| ed.name64 == entry.name64 && ed.type_id == Some(entry.location.type_id))
        {
            return Err(ModError::Precondition(format!(
                "conflicting patch: nested archive '{seg}' is both replaced directly and patched inside"
            )));
        }
        let child_bytes = archive.read_entry(entry, keys)?;
        let child_arch = Archive::open_bytes(child_bytes, seg, keys)?;
        let child_edits = apply_nested_node(&child_arch, child_node, opts, keys, work_dir)?;
        let child_crypto = build_crypto_options(&child_arch, opts, keys)?;
        let child_out = work_dir.join(format!("nested_{}.rpf", Uuid::new_v4()));
        let res = rebuild_archive(
            &child_arch,
            &child_edits,
            &child_out,
            keys,
            child_crypto.as_ref(),
        );
        drop(child_arch);
        if let Err(e) = res {
            let _ = fs::remove_file(&child_out);
            return Err(e.into());
        }
        let rebuilt_bytes = fs::read(&child_out)?;
        let _ = fs::remove_file(&child_out);
        edits.push(ArchiveEdit {
            name64: entry.name64,
            joaat: entry.joaat,
            type_id: Some(entry.location.type_id),
            payload: rebuilt_bytes,
            new_virtual_size: None,
            allow_add: false,
        });
    }
    Ok(edits)
}

/// Resolve and auto-merge structural patches targeting entries inside `archive`.
fn resolve_edits_for_archive(
    archive: &Archive,
    patches: &[(String, PathBuf, ModPatch)],
    keys: &dyn KeyProvider,
) -> ModResult<Vec<ArchiveEdit>> {
    // Key by concrete `(entry.name64, entry.location.type_id)` so `type_id: None` and `Some(t)` merge cleanly.
    let mut order: Vec<(u64, u8)> = Vec::new();
    let mut vanilla_bytes: HashMap<(u64, u8), Vec<u8>> = HashMap::new();
    let mut current_bytes: HashMap<(u64, u8), Vec<u8>> = HashMap::new();
    let mut joaats: HashMap<(u64, u8), Option<u32>> = HashMap::new();
    let mut virtual_sizes: HashMap<(u64, u8), Option<u32>> = HashMap::new();

    for (mod_name, pkg_dir, patch) in patches {
        let h64 = parse_entry_hash64(&patch.path);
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
        let key = (entry.name64, entry.location.type_id);

        if let std::collections::hash_map::Entry::Vacant(e) = vanilla_bytes.entry(key) {
            let orig = archive.read_entry(entry, keys)?;
            joaats.insert(key, entry.joaat);
            e.insert(orig.clone());
            current_bytes.insert(key, orig);
            order.push(key);
        }

        let orig_buf = vanilla_bytes.get(&key).unwrap();
        let next_buf = if patch.file.is_some() {
            // Whole-file override (`last_mod_wins`): validate base_sha256 against vanilla bytes!
            let out = apply_patch(orig_buf, patch, Some(pkg_dir))?;
            if let Some(vs) = patch.virtual_size {
                virtual_sizes.insert(key, Some(vs));
            }
            out
        } else {
            // Structural auto-merge: verify optional base_sha256 against vanilla bytes first,
            // then apply ops sequentially on top of the accumulated buffer.
            if let Some(ref expected) = patch.base_sha256 {
                let actual = crate::patch::sha256_hex(orig_buf);
                if !actual.eq_ignore_ascii_case(expected.trim()) {
                    return Err(ModError::Precondition(format!(
                        "base_sha256 mismatch for '{}': expected {}, got {actual}",
                        patch.path, expected
                    )));
                }
            }
            let mut acc = current_bytes.get(&key).unwrap().clone();
            for op in &patch.op {
                acc = apply_op(&acc, op, &patch.path)?;
            }
            acc
        };

        current_bytes.insert(key, next_buf);
    }

    let mut edits = Vec::with_capacity(order.len());
    for key in order {
        edits.push(ArchiveEdit {
            name64: key.0,
            joaat: joaats.get(&key).copied().flatten(),
            type_id: Some(key.1),
            payload: current_bytes.remove(&key).unwrap(),
            new_virtual_size: virtual_sizes.get(&key).copied().flatten(),
            allow_add: false,
        });
    }
    Ok(edits)
}

struct LooseOutput {
    device: String,
    rel_path: String,
    type_id: u8,
    payload: Vec<u8>,
    virtual_size: Option<u32>,
    orig_vw: Option<u32>,
    orig_pw: Option<u32>,
}

fn is_resource_type(type_id: u8, path_hint: &str) -> bool {
    if matches!(type_id, 2..=5) {
        return true;
    }
    let lower = path_hint.to_ascii_lowercase();
    lower.ends_with(".zdr")
        || lower.ends_with(".zft")
        || lower.ends_with(".zdd")
        || lower.ends_with(".ztd")
}

fn ext_for_resource_type(type_id: u8) -> Option<&'static str> {
    match type_id {
        2 => Some("zdr"),
        3 => Some("zft"),
        4 => Some("zdd"),
        5 => Some("ztd"),
        _ => None,
    }
}

fn wrap_loose_resource(
    payload: &[u8],
    type_id: u8,
    path_hint: &str,
    virtual_size_override: Option<u32>,
    orig_vw: Option<u32>,
    orig_pw: Option<u32>,
) -> Vec<u8> {
    if !is_resource_type(type_id, path_hint) || LooseResourceHeader::parse(payload).is_ok() {
        return payload.to_vec();
    }
    let v_size = virtual_size_override
        .or_else(|| orig_vw.map(|w| w & 0x7FFF_FFF0))
        .unwrap_or(0)
        & 0x7FFF_FFF0;
    let p_size = ((payload.len() as u32)
        .saturating_sub(v_size)
        .saturating_add(15))
        & !15;
    let mut v_ver = orig_vw.map(|w| w & 0xF).unwrap_or(0);
    let p_ver = orig_pw.map(|w| w & 0xF).unwrap_or(0);
    if (v_ver | p_ver) == 0 {
        v_ver = 1;
    }
    let hdr = LooseResourceHeader::from_location_words(v_size | v_ver, p_size | p_ver);
    let mut out = Vec::with_capacity(16 + payload.len());
    out.extend_from_slice(&hdr.to_bytes());
    out.extend_from_slice(payload);
    out
}

fn resolve_loose_filename(patch: &ModPatch, type_id: u8) -> String {
    let raw = patch
        .display_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(patch.path.trim());
    let has_ext = Path::new(raw).extension().is_some_and(|e| !e.is_empty());
    if !has_ext {
        if let Some(ext) = ext_for_resource_type(type_id) {
            return format!("{raw}.{ext}");
        }
    }
    raw.to_string()
}

fn archive_device_name(outer_rel: &str) -> String {
    let stem = Path::new(outer_rel)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("archive");
    sanitize_mod_slug(stem)
}

fn sanitize_mod_slug(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == '_' || ch == '-' || ch.is_whitespace()) && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "mod".into()
    } else {
        out
    }
}

fn check_loose_node(
    archive: &Archive,
    node: &ArchiveNode,
    keys: &dyn KeyProvider,
) -> Result<(), String> {
    resolve_edits_for_archive(archive, &node.patches, keys).map_err(|e| e.to_string())?;
    for (seg, child_node) in &node.children {
        let entry = find_nested_entry(archive, seg).map_err(|e| e.to_string())?;
        let child_bytes = archive
            .read_entry(entry, keys)
            .map_err(|e| format!("{seg}: {e}"))?;
        let child_arch =
            Archive::open_bytes(child_bytes, seg, keys).map_err(|e| format!("{seg}: {e}"))?;
        check_loose_node(&child_arch, child_node, keys).map_err(|e| format!("{seg}: {e}"))?;
    }
    Ok(())
}

fn collect_loose_node_outputs(
    archive: &Archive,
    node: &ArchiveNode,
    device: &str,
    keys: &dyn KeyProvider,
    out: &mut Vec<LooseOutput>,
) -> ModResult<()> {
    let edits = resolve_edits_for_archive(archive, &node.patches, keys)?;
    let mut meta_by_key: HashMap<(u64, u8), PatchMetaEntry<'_>> = HashMap::new();
    for (_mod_name, _pkg_dir, patch) in &node.patches {
        let h64 = parse_entry_hash64(&patch.path);
        if let Some(entry) = archive
            .entries()
            .iter()
            .find(|e| e.name64 == h64 && patch.type_id.is_none_or(|t| e.location.type_id == t))
        {
            meta_by_key.insert(
                (entry.name64, entry.location.type_id),
                (
                    patch,
                    entry.location.virtual_word,
                    entry.location.physical_word,
                ),
            );
        }
    }
    for edit in edits {
        let tid = edit.type_id.unwrap_or(0xFF);
        let (rel_path, orig_vw, orig_pw) =
            if let Some((patch, vw, pw)) = meta_by_key.get(&(edit.name64, tid)) {
                (resolve_loose_filename(patch, tid), *vw, *pw)
            } else {
                let fallback = if let Some(ext) = ext_for_resource_type(tid) {
                    format!("0x{:016x}.{ext}", edit.name64)
                } else {
                    format!("0x{:016x}.bin", edit.name64)
                };
                (fallback, None, None)
            };
        out.push(LooseOutput {
            device: device.to_string(),
            rel_path,
            type_id: tid,
            payload: edit.payload,
            virtual_size: edit.new_virtual_size,
            orig_vw,
            orig_pw,
        });
    }

    for (seg, child_node) in &node.children {
        let entry = find_nested_entry(archive, seg)?;
        let child_bytes = archive.read_entry(entry, keys)?;
        let child_arch = Archive::open_bytes(child_bytes, seg, keys)?;
        let child_device = archive_device_name(seg);
        collect_loose_node_outputs(&child_arch, child_node, &child_device, keys, out)?;
    }
    Ok(())
}

fn write_vise_loose_outputs(
    target_dir: &Path,
    items: &[LooseOutput],
    written_files: &mut Vec<PathBuf>,
) -> ModResult<()> {
    for item in items {
        let safe_rel = safe_relative_path(&item.rel_path)?;
        let dst_path = if is_resource_type(item.type_id, &item.rel_path) {
            let file_name = safe_rel
                .file_name()
                .ok_or_else(|| ModError::SafetyRefusal("invalid loose resource filename".into()))?;
            target_dir.join("mods").join("stream").join(file_name)
        } else {
            let bucket = sanitize_mod_slug(&item.device);
            target_dir.join("mods").join(bucket).join(&safe_rel)
        };
        if let Some(parent) = dst_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let bytes = wrap_loose_resource(
            &item.payload,
            item.type_id,
            &item.rel_path,
            item.virtual_size,
            item.orig_vw,
            item.orig_pw,
        );
        fs::write(&dst_path, bytes)?;
        written_files.push(dst_path);
    }
    Ok(())
}

fn write_vise_loose_addons(
    target_dir: &Path,
    addons: &[(String, PathBuf, ModAddonFile)],
    written_files: &mut Vec<PathBuf>,
) -> ModResult<()> {
    for (mod_name, pkg_dir, addon) in addons {
        let safe_src = safe_relative_path(&addon.file)?;
        let src_path = pkg_dir.join(safe_src);
        if !src_path.is_file() {
            return Err(ModError::Precondition(format!(
                "mod '{mod_name}': add-on payload '{}' not found",
                addon.file
            )));
        }
        let payload = fs::read(&src_path)?;
        let safe_target = safe_relative_path(&addon.target_path)?;
        let tid = addon.type_id.unwrap_or(0xFF);
        let dst_path = if is_resource_type(tid, &addon.target_path) {
            let file_name = safe_target.file_name().ok_or_else(|| {
                ModError::SafetyRefusal("invalid add-on resource filename".into())
            })?;
            target_dir.join("mods").join("stream").join(file_name)
        } else if let Some(mount) = addon.mount.as_deref().filter(|s| !s.trim().is_empty()) {
            let safe_mount = safe_relative_path(mount)?;
            target_dir.join("mods").join(safe_mount).join(&safe_target)
        } else {
            target_dir.join("mods").join(&safe_target)
        };
        if let Some(parent) = dst_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let bytes = wrap_loose_resource(
            &payload,
            tid,
            &addon.target_path,
            addon.virtual_size,
            None,
            None,
        );
        fs::write(&dst_path, bytes)?;
        written_files.push(dst_path);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_openrage_mod_dir(
    game_dir: &Path,
    target_dir: &Path,
    slug: &str,
    installed: &InstalledMod,
    manifest: &ModManifest,
    max_nested_depth: usize,
    keys: &dyn KeyProvider,
    written_files: &mut Vec<PathBuf>,
) -> ModResult<()> {
    let mod_root = target_dir.join("mods").join(slug);
    fs::create_dir_all(&mod_root)?;
    let mut deployed_files: Vec<String> = Vec::new();

    if !manifest.patch.is_empty() {
        let mut grouped: BTreeMap<String, Vec<(String, PathBuf, ModPatch)>> = BTreeMap::new();
        for patch in &manifest.patch {
            let archive = patch
                .archive
                .clone()
                .unwrap_or_else(|| manifest.meta.target_archive.clone());
            if archive.is_empty() {
                return Err(ModError::Manifest(format!(
                    "mod '{}' patch '{}' has no target_archive",
                    installed.name, patch.path
                )));
            }
            parse_archive_chain(&archive, max_nested_depth)?;
            grouped.entry(archive).or_default().push((
                installed.name.clone(),
                installed.package_dir.clone(),
                patch.clone(),
            ));
        }
        let tree = build_archive_tree(grouped, max_nested_depth)?;
        for (outer_rel, node) in tree {
            if outer_rel == crate::LOOSE_FILES_ARCHIVE {
                let loose_edits = resolve_loose_file_edits(game_dir, &node)?;
                for (safe_rel, _rel_key, new_bytes) in loose_edits {
                    let rel_out = PathBuf::from("loose").join(&safe_rel);
                    let dst_path = mod_root.join(&rel_out);
                    if let Some(parent) = dst_path.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(&dst_path, &new_bytes)?;
                    deployed_files.push(rel_out.to_string_lossy().replace('\\', "/"));
                    written_files.push(dst_path);
                }
                continue;
            }
            if is_loose_ttpf_target(&outer_rel) {
                let (safe_rel, new_bytes) = resolve_loose_ttpf_edit(game_dir, &outer_rel, &node)?;
                let rel_out = PathBuf::from("loose").join(&safe_rel);
                let dst_path = mod_root.join(&rel_out);
                if let Some(parent) = dst_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&dst_path, &new_bytes)?;
                deployed_files.push(rel_out.to_string_lossy().replace('\\', "/"));
                written_files.push(dst_path);
                continue;
            }
            let safe_rel = safe_relative_path(&outer_rel)?;
            let src_path = game_dir.join(&safe_rel);
            let archive = Archive::open_file(&src_path, keys)?;
            let device = archive_device_name(&outer_rel);
            let mut loose_items = Vec::new();
            collect_loose_node_outputs(&archive, &node, &device, keys, &mut loose_items)?;
            for item in loose_items {
                let safe_item = safe_relative_path(&item.rel_path)?;
                let rel_out = PathBuf::from("data")
                    .join(sanitize_mod_slug(&item.device))
                    .join(&safe_item);
                let dst_path = mod_root.join(&rel_out);
                if let Some(parent) = dst_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let bytes = wrap_loose_resource(
                    &item.payload,
                    item.type_id,
                    &item.rel_path,
                    item.virtual_size,
                    item.orig_vw,
                    item.orig_pw,
                );
                fs::write(&dst_path, bytes)?;
                deployed_files.push(rel_out.to_string_lossy().replace('\\', "/"));
                written_files.push(dst_path);
            }
        }
    }

    for addon in &manifest.addon {
        let safe_src = safe_relative_path(&addon.file)?;
        let src_path = installed.package_dir.join(safe_src);
        if !src_path.is_file() {
            return Err(ModError::Precondition(format!(
                "mod '{}': add-on payload '{}' not found",
                installed.name, addon.file
            )));
        }
        let payload = fs::read(&src_path)?;
        let safe_target = safe_relative_path(&addon.target_path)?;
        let device = addon
            .mount
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(sanitize_mod_slug)
            .unwrap_or_else(|| "addon".into());
        let rel_out = PathBuf::from("data").join(device).join(&safe_target);
        let dst_path = mod_root.join(&rel_out);
        if let Some(parent) = dst_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tid = addon.type_id.unwrap_or(0xFF);
        let bytes = wrap_loose_resource(
            &payload,
            tid,
            &addon.target_path,
            addon.virtual_size,
            None,
            None,
        );
        fs::write(&dst_path, bytes)?;
        deployed_files.push(rel_out.to_string_lossy().replace('\\', "/"));
        written_files.push(dst_path);
    }

    let mod_json_path = mod_root.join("mod.json");
    let (_, _, mode, _) = manifest_metadata(manifest);
    let mod_json = serde_json::json!({
        "name": installed.name,
        "version": installed.version,
        "description": installed.description,
        "author": manifest.meta.author,
        "mode": mode,
        "files": deployed_files,
    });
    fs::write(&mod_json_path, serde_json::to_vec_pretty(&mod_json)?)?;
    written_files.push(mod_json_path);
    Ok(())
}

fn resolve_loose_file_edits(
    game_dir: &Path,
    node: &ArchiveNode,
) -> ModResult<Vec<(PathBuf, String, Vec<u8>)>> {
    if !node.children.is_empty() {
        return Err(ModError::Precondition(
            "loose file target '@loose' cannot contain nested archive segments".into(),
        ));
    }
    let game_canon = game_dir.canonicalize().ok();
    let mut order: Vec<String> = Vec::new();
    let mut rel_paths: HashMap<String, PathBuf> = HashMap::new();
    let mut vanilla_bytes: HashMap<String, Vec<u8>> = HashMap::new();
    let mut current_bytes: HashMap<String, Vec<u8>> = HashMap::new();

    for (mod_name, pkg_dir, patch) in &node.patches {
        let rel_str = patch
            .display_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(patch.path.trim());
        let safe_rel = safe_relative_path(rel_str)?;
        let rel_key = safe_rel.to_string_lossy().replace('\\', "/");
        let src_path = game_dir.join(&safe_rel);
        if !src_path.is_file() {
            return Err(ModError::Precondition(format!(
                "mod '{mod_name}': loose file '{}' not found in game directory",
                rel_key
            )));
        }
        if let (Some(ref root_c), Ok(src_c)) = (&game_canon, src_path.canonicalize()) {
            if !src_c.starts_with(root_c) {
                return Err(ModError::SafetyRefusal(format!(
                    "loose file '{}' escapes game directory",
                    rel_key
                )));
            }
        }

        if let std::collections::hash_map::Entry::Vacant(e) = vanilla_bytes.entry(rel_key.clone()) {
            let orig = fs::read(&src_path)?;
            rel_paths.insert(rel_key.clone(), safe_rel);
            e.insert(orig.clone());
            current_bytes.insert(rel_key.clone(), orig);
            order.push(rel_key.clone());
        }

        let orig_buf = vanilla_bytes.get(&rel_key).unwrap();
        let next_buf = if patch.file.is_some() {
            apply_patch(orig_buf, patch, Some(pkg_dir))?
        } else {
            if let Some(ref expected) = patch.base_sha256 {
                let actual = crate::patch::sha256_hex(orig_buf);
                if !actual.eq_ignore_ascii_case(expected.trim()) {
                    return Err(ModError::Precondition(format!(
                        "base_sha256 mismatch for loose file '{rel_key}': expected {expected}, got {actual}"
                    )));
                }
            }
            let mut acc = current_bytes.get(&rel_key).unwrap().clone();
            for op in &patch.op {
                acc = apply_op(&acc, op, &rel_key)?;
            }
            acc
        };
        current_bytes.insert(rel_key, next_buf);
    }

    Ok(order
        .into_iter()
        .map(|k| {
            let p = rel_paths.remove(&k).unwrap();
            let b = current_bytes.remove(&k).unwrap();
            (p, k, b)
        })
        .collect())
}

fn is_loose_ttpf_target(outer_rel: &str) -> bool {
    outer_rel.to_ascii_lowercase().ends_with(".ttpf")
}

fn resolve_loose_ttpf_edit(
    game_dir: &Path,
    outer_rel: &str,
    node: &ArchiveNode,
) -> ModResult<(PathBuf, Vec<u8>)> {
    if !node.children.is_empty() {
        return Err(ModError::Precondition(
            "loose .ttpf target cannot contain nested archive segments".into(),
        ));
    }
    let safe_rel = safe_relative_path(outer_rel)?;
    let src_path = game_dir.join(&safe_rel);
    if !src_path.is_file() {
        return Err(ModError::Precondition(format!(
            "target loose .ttpf store not found: {outer_rel}"
        )));
    }
    if let (Ok(root_c), Ok(src_c)) = (game_dir.canonicalize(), src_path.canonicalize()) {
        if !src_c.starts_with(&root_c) {
            return Err(ModError::SafetyRefusal(format!(
                "loose .ttpf store '{outer_rel}' escapes game directory"
            )));
        }
    }
    let file_len = fs::metadata(&src_path)?.len();
    if file_len > TtpfStore::MAX_EDITABLE_TTPF_BYTES {
        return Err(ModError::SafetyRefusal(format!(
            "Refusing loose .ttpf deploy for '{outer_rel}': store size ({:.1} MiB) exceeds the 256 MiB safety cap.",
            file_len as f64 / (1024.0 * 1024.0)
        )));
    }
    let orig_store = TtpfStore::open(&src_path)
        .map_err(|e| ModError::Precondition(format!("invalid loose .ttpf '{outer_rel}': {e}")))?;
    if orig_store.has_bcpack_chunks() {
        return Err(ModError::SafetyRefusal(format!(
            "Refusing loose .ttpf deploy for '{outer_rel}': store contains Xbox BCPack-compressed chunks (strictly read + export only)"
        )));
    }
    drop(orig_store);

    let orig_bytes = fs::read(&src_path)?;
    let mut rebuilt: Option<Vec<u8>> = None;
    for (mod_name, pkg_dir, patch) in &node.patches {
        if patch.file.is_none() {
            return Err(ModError::Precondition(format!(
                "mod '{mod_name}': loose .ttpf patch for '{outer_rel}' must supply a replacement .ttpf file"
            )));
        }
        let next = apply_patch(&orig_bytes, patch, Some(pkg_dir))?;
        rebuilt = Some(next);
    }
    let new_bytes = rebuilt.ok_or_else(|| {
        ModError::Precondition(format!(
            "no patch payload found for loose .ttpf '{outer_rel}'"
        ))
    })?;
    if new_bytes.len() as u64 > TtpfStore::MAX_EDITABLE_TTPF_BYTES {
        return Err(ModError::SafetyRefusal(format!(
            "Refusing loose .ttpf deploy for '{outer_rel}': replacement store exceeds the 256 MiB safety cap"
        )));
    }
    let check = TtpfStore::from_bytes(new_bytes.clone()).map_err(|e| {
        ModError::Precondition(format!(
            "replacement loose .ttpf payload invalid for '{outer_rel}': {e}"
        ))
    })?;
    if check.has_bcpack_chunks() {
        return Err(ModError::SafetyRefusal(format!(
            "Refusing loose .ttpf deploy for '{outer_rel}': replacement contains BCPack-compressed chunks (read + export only)"
        )));
    }
    check.textures().map_err(|e| {
        ModError::Precondition(format!(
            "replacement loose .ttpf texture table invalid for '{outer_rel}': {e}"
        ))
    })?;

    Ok((safe_rel, new_bytes))
}

fn rollback_files(
    backups: &[(PathBuf, PathBuf, String)],
    written_files: &[PathBuf],
    target_dir: &Path,
) {
    let backed_up: BTreeSet<PathBuf> = backups.iter().map(|(orig, _, _)| orig.clone()).collect();
    for (orig, bkp, expected_sha) in backups.iter().rev() {
        if bkp.exists() && sha256_file(bkp).is_ok_and(|h| h == *expected_sha) {
            let _ = fs::copy(bkp, orig);
        }
    }
    for wf in written_files.iter().rev() {
        if !backed_up.contains(wf) {
            let _ = fs::remove_file(wf);
        }
    }
    let mods_dir = target_dir.join("mods");
    if mods_dir.is_dir() {
        prune_empty_dirs(&mods_dir);
    }
}

fn prune_empty_dirs(dir: &Path) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                prune_empty_dirs(&path);
                let _ = fs::remove_dir(&path);
            }
        }
    }
    let _ = fs::remove_dir(dir);
}

fn parse_entry_hash64(path: &str) -> u64 {
    let trimmed = path.trim();
    if let Some(hex_part) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        if let Ok(v) = u64::from_str_radix(hex_part, 16) {
            return v;
        }
    }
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
    use crate::manifest::PatchOp;
    use crate::patch::sha256_hex;
    use crate::workspace::EditWorkspace;
    use std::io::Write;
    use tempfile::tempdir;
    use vicevi_crypto::NoKeyProvider;
    use vicevi_rpf9::{build_rpf9_bytes, encode_chunks, WriteItem};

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
            display_path: None,
            type_id: None,
            virtual_size: None,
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
            display_path: None,
            type_id: None,
            virtual_size: None,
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
        assert!(
            matches!(err, ModError::SafetyRefusal(_)),
            "unexpected error: {err:?}"
        );
        assert!(!dir.path().join("mods/packages/escape.txt").exists());
        let pkgs: Vec<_> = fs::read_dir(dir.path().join("mods/packages"))
            .unwrap()
            .collect();
        assert!(
            pkgs.is_empty(),
            "temp package dir should have been cleaned up"
        );
    }

    #[test]
    fn export_typed_entry_roundtrip_conflict_vanilla_sha_and_uninstall() {
        let game = tempdir().unwrap();
        let profile = tempdir().unwrap();
        let h_xml = name64("data/config");
        let orig_xml = b"<Cfg><A>1</A><B>2</B></Cfg>".to_vec();
        let (stored, chunks) = encode_chunks(&orig_xml, 3, 0x1_0000).unwrap();
        let rpf_bytes = build_rpf9_bytes(
            1,
            0x7A00,
            vec![WriteItem {
                name64: h_xml,
                joaat: None,
                type_id: 11,
                deflate_flag: 0,
                is_resource: false,
                virtual_word: None,
                physical_word: None,
                decoded_size: orig_xml.len() as u64,
                stored_bytes: stored,
                chunk_format: Some(3),
                chunks,
            }],
            &NoKeyProvider,
            None,
        )
        .unwrap();
        let arch_path = game.path().join("common.rpf");
        fs::write(&arch_path, &rpf_bytes).unwrap();
        let orig_sha = sha256_hex(&orig_xml);

        // 1. Export staged typed entry via EditWorkspace uses canonical hash and deploys cleanly.
        let mut ws = EditWorkspace::open(profile.path()).unwrap();
        let new_xml = b"<Cfg><A>9</A><B>2</B></Cfg>".to_vec();
        ws.stage_replacement(
            "common.rpf",
            "data/config.zmt",
            h_xml,
            11,
            "text",
            &orig_xml,
            &new_xml,
        )
        .unwrap();
        let exp_dir = profile.path().join("exported_mod");
        ws.export_as_mod_package("Exported", "1.0.0", "typed", &exp_dir)
            .unwrap();

        let mut mgr = ModManager::open(profile.path()).unwrap();
        let installed = mgr.install_folder(&exp_dir).unwrap();
        assert_eq!(installed.target_archives, vec!["common.rpf".to_string()]);
        assert_eq!(installed.patch_count, 1);

        let pf = mgr.check_deploy(game.path(), &NoKeyProvider).unwrap();
        assert!(pf.ok, "preflight failed: {:?}", pf.errors);

        // 2. Same-dir deploy + streaming backup + rollback.
        let receipt = mgr
            .deploy(game.path(), game.path(), &NoKeyProvider, true)
            .unwrap();
        let after = Archive::open_file(&arch_path, &NoKeyProvider).unwrap();
        let entry = after.find_entry_by_name64(h_xml).unwrap();
        assert_eq!(after.read_entry(entry, &NoKeyProvider).unwrap(), new_xml);
        drop(after);

        assert!(mgr.rollback(&receipt.id).unwrap());
        let restored = Archive::open_file(&arch_path, &NoKeyProvider).unwrap();
        let entry2 = restored.find_entry_by_name64(h_xml).unwrap();
        assert_eq!(
            restored.read_entry(entry2, &NoKeyProvider).unwrap(),
            orig_xml
        );
        drop(restored);

        // 3. Uninstall removes package cleanly.
        assert!(mgr.uninstall_mod(&installed.id).unwrap());
        assert!(mgr.list_mods().is_empty());
        assert!(!installed.package_dir.exists());

        // 4. Two structural mods validate base_sha256 against vanilla and detect conflict canonically.
        let m1_dir = profile.path().join("m1");
        fs::create_dir_all(&m1_dir).unwrap();
        let m1 = ModManifest {
            meta: crate::manifest::ModMeta {
                name: "M1".into(),
                version: "1".into(),
                description: "".into(),
                author: "".into(),
                target_archive: "common.rpf".into(),
                mode: None,
            },
            patch: vec![ModPatch {
                archive: None,
                path: format!("0x{h_xml:016x}"),
                display_path: None,
                type_id: None,
                virtual_size: None,
                base_sha256: Some(orig_sha.clone()),
                file: None,
                op: vec![PatchOp::Xml {
                    path: "Cfg/A".into(),
                    attr: None,
                    value: "10".into(),
                    expect: Some("1".into()),
                }],
            }],
            addon: Vec::new(),
        };
        m1.save(&m1_dir.join("mod.toml")).unwrap();

        let m2_dir = profile.path().join("m2");
        fs::create_dir_all(&m2_dir).unwrap();
        let m2 = ModManifest {
            meta: crate::manifest::ModMeta {
                name: "M2".into(),
                version: "1".into(),
                description: "".into(),
                author: "".into(),
                target_archive: "common.rpf".into(),
                mode: None,
            },
            patch: vec![ModPatch {
                archive: None,
                path: format!("0x{h_xml:016x}"),
                display_path: None,
                type_id: Some(11),
                virtual_size: None,
                base_sha256: Some(orig_sha),
                file: None,
                op: vec![PatchOp::Xml {
                    path: "Cfg/B".into(),
                    attr: None,
                    value: "20".into(),
                    expect: Some("2".into()),
                }],
            }],
            addon: Vec::new(),
        };
        m2.save(&m2_dir.join("mod.toml")).unwrap();

        mgr.install_folder(&m1_dir).unwrap();
        mgr.install_folder(&m2_dir).unwrap();
        let out_dir = tempdir().unwrap();
        mgr.deploy(game.path(), out_dir.path(), &NoKeyProvider, false)
            .unwrap();
        let merged_arch =
            Archive::open_file(&out_dir.path().join("common.rpf"), &NoKeyProvider).unwrap();
        let merged_entry = merged_arch.find_entry_by_name64(h_xml).unwrap();
        let merged_str = String::from_utf8(
            merged_arch
                .read_entry(merged_entry, &NoKeyProvider)
                .unwrap(),
        )
        .unwrap();
        assert!(merged_str.contains("<A>10</A>"));
        assert!(merged_str.contains("<B>20</B>"));
    }

    #[test]
    fn multi_archive_deploy_rolls_back_on_partial_failure() {
        let game = tempdir().unwrap();
        let profile = tempdir().unwrap();
        let out_dir = tempdir().unwrap();
        let h_ok = name64("ok.txt");
        let (s, c) = encode_chunks(b"orig", 3, 0x1_0000).unwrap();
        let rpf_bytes = build_rpf9_bytes(
            1,
            0x7A00,
            vec![WriteItem {
                name64: h_ok,
                joaat: None,
                type_id: 0xFF,
                deflate_flag: 0,
                is_resource: false,
                virtual_word: None,
                physical_word: None,
                decoded_size: 4,
                stored_bytes: s,
                chunk_format: Some(3),
                chunks: c,
            }],
            &NoKeyProvider,
            None,
        )
        .unwrap();
        fs::write(game.path().join("a.rpf"), &rpf_bytes).unwrap();
        // b.rpf intentionally missing so archive #2 fails.

        let m_dir = profile.path().join("multi");
        fs::create_dir_all(&m_dir).unwrap();
        let man = ModManifest {
            meta: crate::manifest::ModMeta {
                name: "Multi".into(),
                version: "1".into(),
                description: "".into(),
                author: "".into(),
                target_archive: "a.rpf".into(),
                mode: None,
            },
            patch: vec![
                ModPatch {
                    archive: Some("a.rpf".into()),
                    path: "ok.txt".into(),
                    display_path: None,
                    type_id: Some(0xFF),
                    virtual_size: None,
                    base_sha256: None,
                    file: None,
                    op: vec![PatchOp::Text {
                        find: "orig".into(),
                        replace: "new!".into(),
                        count: 1,
                    }],
                },
                ModPatch {
                    archive: Some("b.rpf".into()),
                    path: "missing.txt".into(),
                    display_path: None,
                    type_id: Some(0xFF),
                    virtual_size: None,
                    base_sha256: None,
                    file: None,
                    op: vec![],
                },
            ],
            addon: Vec::new(),
        };
        man.save(&m_dir.join("mod.toml")).unwrap();
        let mut mgr = ModManager::open(profile.path()).unwrap();
        mgr.install_folder(&m_dir).unwrap();
        assert!(mgr
            .deploy(game.path(), out_dir.path(), &NoKeyProvider, false)
            .is_err());
        assert!(
            !out_dir.path().join("a.rpf").exists(),
            "a.rpf must be rolled back"
        );
    }

    #[test]
    fn nested_two_level_rpf_preflight_deploy_and_rollback() {
        let game = tempdir().unwrap();
        let profile = tempdir().unwrap();
        let h_msg = name64("data/msg.txt");
        let h_leaf = name64("leaf");
        let h_mid = name64("mid");

        let orig_msg = b"hello from deep nested archive!".to_vec();
        let (msg_stored, msg_chunks) = encode_chunks(&orig_msg, 3, 0x1_0000).unwrap();
        let leaf_bytes = build_rpf9_bytes(
            10,
            0x7A00,
            vec![WriteItem {
                name64: h_msg,
                joaat: None,
                type_id: 0xFF,
                deflate_flag: 0,
                is_resource: false,
                virtual_word: None,
                physical_word: None,
                decoded_size: orig_msg.len() as u64,
                stored_bytes: msg_stored,
                chunk_format: Some(3),
                chunks: msg_chunks,
            }],
            &NoKeyProvider,
            None,
        )
        .unwrap();

        let mut leaf_padded = leaf_bytes.clone();
        if !leaf_padded.len().is_multiple_of(16) {
            leaf_padded.resize(leaf_padded.len().next_multiple_of(16), 0);
        }
        let mid_bytes = build_rpf9_bytes(
            20,
            0x7A00,
            vec![WriteItem {
                name64: h_leaf,
                joaat: None,
                type_id: 0,
                deflate_flag: 0,
                is_resource: false,
                virtual_word: None,
                physical_word: None,
                decoded_size: leaf_bytes.len() as u64,
                stored_bytes: leaf_padded,
                chunk_format: None,
                chunks: Vec::new(),
            }],
            &NoKeyProvider,
            None,
        )
        .unwrap();

        let mut mid_padded = mid_bytes.clone();
        if !mid_padded.len().is_multiple_of(16) {
            mid_padded.resize(mid_padded.len().next_multiple_of(16), 0);
        }
        let outer_bytes = build_rpf9_bytes(
            30,
            0x7A00,
            vec![WriteItem {
                name64: h_mid,
                joaat: None,
                type_id: 0,
                deflate_flag: 0,
                is_resource: false,
                virtual_word: None,
                physical_word: None,
                decoded_size: mid_bytes.len() as u64,
                stored_bytes: mid_padded,
                chunk_format: None,
                chunks: Vec::new(),
            }],
            &NoKeyProvider,
            None,
        )
        .unwrap();

        let outer_path = game.path().join("outer.rpf");
        fs::write(&outer_path, &outer_bytes).unwrap();

        let m_dir = profile.path().join("nested_mod");
        fs::create_dir_all(&m_dir).unwrap();
        let man = ModManifest {
            meta: crate::manifest::ModMeta {
                name: "DeepNestedMod".into(),
                version: "1.0.0".into(),
                description: "Patches 2-level nested RPF".into(),
                author: "".into(),
                target_archive: "outer.rpf::mid.rpf::leaf.rpf".into(),
                mode: None,
            },
            patch: vec![ModPatch {
                archive: None,
                path: "data/msg.txt".into(),
                display_path: None,
                type_id: Some(0xFF),
                virtual_size: None,
                base_sha256: Some(sha256_hex(&orig_msg)),
                file: None,
                op: vec![PatchOp::Text {
                    find: "deep nested".into(),
                    replace: "REPACKED BOTTOM-UP!".into(),
                    count: 1,
                }],
            }],
            addon: Vec::new(),
        };
        man.save(&m_dir.join("mod.toml")).unwrap();

        let mut mgr = ModManager::open(profile.path()).unwrap();
        mgr.install_folder(&m_dir).unwrap();

        // Depth cap refuses 2-level chain when max_nested_depth == 1.
        assert!(mgr
            .check_deploy_with_depth(game.path(), &NoKeyProvider, 1)
            .is_err());

        let pf = mgr
            .check_deploy_with_depth(game.path(), &NoKeyProvider, 8)
            .unwrap();
        assert!(pf.ok, "preflight failed: {:?}", pf.errors);
        assert_eq!(pf.archives.len(), 1);
        assert_eq!(pf.archives[0].archive, "outer.rpf");
        assert_eq!(pf.archives[0].mode, "full_rebuild");

        // Same-dir deploy + 3-level read-back + rollback.
        let receipt = mgr
            .deploy_with_options(
                game.path(),
                game.path(),
                &NoKeyProvider,
                &DeployOptions {
                    confirm_original_mutation: true,
                    reencrypt_ctr: false,
                    reencrypt_toc: false,
                    max_nested_depth: 8,
                    deploy_mode: DeployTargetMode::Rpf9Rebuild,
                },
            )
            .unwrap();

        let outer_after = Archive::open_file(&outer_path, &NoKeyProvider).unwrap();
        let mid_e = outer_after.find_entry_by_name64(h_mid).unwrap();
        let mid_arch = Archive::open_bytes(
            outer_after.read_entry(mid_e, &NoKeyProvider).unwrap(),
            "mid.rpf",
            &NoKeyProvider,
        )
        .unwrap();
        let leaf_e = mid_arch.find_entry_by_name64(h_leaf).unwrap();
        let leaf_arch = Archive::open_bytes(
            mid_arch.read_entry(leaf_e, &NoKeyProvider).unwrap(),
            "leaf.rpf",
            &NoKeyProvider,
        )
        .unwrap();
        let msg_e = leaf_arch.find_entry_by_name64(h_msg).unwrap();
        assert_eq!(
            leaf_arch.read_entry(msg_e, &NoKeyProvider).unwrap(),
            b"hello from REPACKED BOTTOM-UP! archive!"
        );
        drop(leaf_arch);
        drop(mid_arch);
        drop(outer_after);

        assert!(mgr.rollback(&receipt.id).unwrap());
        let outer_restored = Archive::open_file(&outer_path, &NoKeyProvider).unwrap();
        let mid_e2 = outer_restored.find_entry_by_name64(h_mid).unwrap();
        let mid_arch2 = Archive::open_bytes(
            outer_restored.read_entry(mid_e2, &NoKeyProvider).unwrap(),
            "mid.rpf",
            &NoKeyProvider,
        )
        .unwrap();
        let leaf_e2 = mid_arch2.find_entry_by_name64(h_leaf).unwrap();
        let leaf_arch2 = Archive::open_bytes(
            mid_arch2.read_entry(leaf_e2, &NoKeyProvider).unwrap(),
            "leaf.rpf",
            &NoKeyProvider,
        )
        .unwrap();
        let msg_e2 = leaf_arch2.find_entry_by_name64(h_msg).unwrap();
        assert_eq!(
            leaf_arch2.read_entry(msg_e2, &NoKeyProvider).unwrap(),
            orig_msg
        );
    }

    fn make_resource_rpf(entry_stem: &str, type_id: u8, payload: &[u8], v_size: u32) -> Vec<u8> {
        let h = name64(entry_stem);
        let (stored, chunks) = encode_chunks(payload, 3, 0x1_0000).unwrap();
        let mut stored_with_lead = vec![0u8; vicevi_rpf9::RESOURCE_LEAD_BYTES];
        stored_with_lead.extend_from_slice(&stored);
        let p_size = ((payload.len() as u32)
            .saturating_sub(v_size)
            .saturating_add(15))
            & !15;
        build_rpf9_bytes(
            1,
            0x7A00,
            vec![WriteItem {
                name64: h,
                joaat: None,
                type_id,
                deflate_flag: 0,
                is_resource: true,
                virtual_word: Some(v_size | 1),
                physical_word: Some(p_size),
                decoded_size: payload.len() as u64,
                stored_bytes: stored_with_lead,
                chunk_format: Some(3),
                chunks,
            }],
            &NoKeyProvider,
            None,
        )
        .unwrap()
    }

    #[test]
    fn virtual_size_preserved_on_resource_replace_and_rebuild() {
        let game = tempdir().unwrap();
        let profile = tempdir().unwrap();
        let out_dir = tempdir().unwrap();

        let orig = vec![0xAAu8; 0x200];
        let repl = vec![0xBBu8; 0x400];
        let rpf = make_resource_rpf("vehicles/vice_gt", 3, &orig, 0x100);
        fs::write(game.path().join("vehicles.rpf"), &rpf).unwrap();

        let mut ws = EditWorkspace::open(profile.path()).unwrap();
        let ch = ws
            .stage_replacement_with_virtual_size(
                "vehicles.rpf",
                "vehicles/vice_gt.zft",
                name64("vehicles/vice_gt"),
                3,
                "model",
                &orig,
                &repl,
                Some(0x300),
            )
            .unwrap();
        assert_eq!(ch.virtual_size, Some(0x300));

        let exp = profile.path().join("veh_mod");
        ws.export_as_mod_package("VehReplace", "1.0.0", "test", &exp)
            .unwrap();
        let mut mgr = ModManager::open(profile.path()).unwrap();
        mgr.install_folder(&exp).unwrap();
        mgr.deploy(game.path(), out_dir.path(), &NoKeyProvider, false)
            .unwrap();

        let rebuilt =
            Archive::open_file(&out_dir.path().join("vehicles.rpf"), &NoKeyProvider).unwrap();
        let e = rebuilt
            .find_entry_by_name64(name64("vehicles/vice_gt"))
            .unwrap();
        let vw = e.location.virtual_word.unwrap();
        assert_eq!(vw & 0x7FFF_FFF0, 0x300);
        assert_eq!(rebuilt.read_entry(e, &NoKeyProvider).unwrap(), repl);
    }

    #[test]
    fn vise_loose_deploy_wraps_rsc8_and_rolls_back() {
        let game = tempdir().unwrap();
        let profile = tempdir().unwrap();
        let out_dir = tempdir().unwrap();

        let orig_zft = vec![0x11u8; 0x200];
        let new_zft = vec![0x22u8; 0x300];
        let addon_ztd = vec![0x33u8; 0x180];
        let rpf = make_resource_rpf("vehicles/vice_gt", 3, &orig_zft, 0x100);
        fs::write(game.path().join("vehicles.rpf"), &rpf).unwrap();

        let mut ws = EditWorkspace::open(profile.path()).unwrap();
        ws.stage_replacement_with_virtual_size(
            "vehicles.rpf",
            "vehicles/vice_gt.zft",
            name64("vehicles/vice_gt"),
            3,
            "model",
            &orig_zft,
            &new_zft,
            Some(0x200),
        )
        .unwrap();
        let patch_pkg = profile.path().join("patch_pkg");
        ws.export_as_mod_package("PatchCar", "1.0.0", "patch", &patch_pkg)
            .unwrap();

        let mut mgr = ModManager::open(profile.path()).unwrap();
        mgr.install_folder(&patch_pkg).unwrap();
        let addon_mod = mgr
            .create_addon_mod(
                "AddonPack",
                "1.2.0",
                "custom car",
                Some("vehicles"),
                &[
                    (
                        "custom_car.ztd".into(),
                        addon_ztd.clone(),
                        Some(5),
                        Some(0x100),
                    ),
                    (
                        "handling.meta".into(),
                        b"<Handling/>".to_vec(),
                        Some(0xFF),
                        None,
                    ),
                ],
            )
            .unwrap();
        assert_eq!(addon_mod.mode.as_deref(), Some("addon"));
        assert_eq!(addon_mod.addon_count, 2);

        // Rpf9Rebuild refuses when add-ons are enabled.
        let pf_rpf = mgr
            .check_deploy_with_options(
                game.path(),
                &NoKeyProvider,
                8,
                DeployTargetMode::Rpf9Rebuild,
            )
            .unwrap();
        assert!(!pf_rpf.ok);
        assert_eq!(pf_rpf.addon_file_count, 2);

        let pf_loose = mgr
            .check_deploy_with_options(game.path(), &NoKeyProvider, 8, DeployTargetMode::ViseLoose)
            .unwrap();
        assert!(pf_loose.ok, "loose preflight failed: {:?}", pf_loose.errors);
        assert!(pf_loose.loose_compatible);

        let receipt = mgr
            .deploy_with_options(
                game.path(),
                out_dir.path(),
                &NoKeyProvider,
                &DeployOptions {
                    deploy_mode: DeployTargetMode::ViseLoose,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(receipt.deploy_mode.as_deref(), Some("vise_loose"));

        let zft_out = fs::read(out_dir.path().join("mods/stream/vice_gt.zft")).unwrap();
        let hdr = LooseResourceHeader::parse(&zft_out).unwrap();
        assert_eq!(hdr.virtual_size(), 0x200);
        assert_eq!(&zft_out[16..], new_zft.as_slice());

        let ztd_out = fs::read(out_dir.path().join("mods/stream/custom_car.ztd")).unwrap();
        let ztd_hdr = LooseResourceHeader::parse(&ztd_out).unwrap();
        assert_eq!(ztd_hdr.virtual_size(), 0x100);
        assert_eq!(&ztd_out[16..], addon_ztd.as_slice());

        assert_eq!(
            fs::read(out_dir.path().join("mods/vehicles/handling.meta")).unwrap(),
            b"<Handling/>"
        );

        assert!(mgr.rollback(&receipt.id).unwrap());
        assert!(!out_dir.path().join("mods/stream/vice_gt.zft").exists());
        assert!(!out_dir.path().join("mods/vehicles/handling.meta").exists());
        assert!(!out_dir.path().join("mods").exists());
    }

    #[test]
    fn openrage_loose_deploy_writes_mod_json_and_rolls_back() {
        let game = tempdir().unwrap();
        let profile = tempdir().unwrap();
        let out_dir = tempdir().unwrap();

        let orig = vec![0x44u8; 0x100];
        fs::write(
            game.path().join("vehicles.rpf"),
            make_resource_rpf("vehicles/test_car", 3, &orig, 0x80),
        )
        .unwrap();

        let mut mgr = ModManager::open(profile.path()).unwrap();
        mgr.create_addon_mod(
            "Vice BMW Pack",
            "2.0.0",
            "Native loose add-on",
            Some("vehicles"),
            &[("bmw_m4.zft".into(), orig.clone(), Some(3), Some(0x80))],
        )
        .unwrap();

        let receipt = mgr
            .deploy_with_options(
                game.path(),
                out_dir.path(),
                &NoKeyProvider,
                &DeployOptions {
                    deploy_mode: DeployTargetMode::OpenRageLoose,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(receipt.deploy_mode.as_deref(), Some("openrage_loose"));

        let mod_json_bytes = fs::read(out_dir.path().join("mods/vice-bmw-pack/mod.json")).unwrap();
        let mod_json: serde_json::Value = serde_json::from_slice(&mod_json_bytes).unwrap();
        assert_eq!(mod_json["name"], "Vice BMW Pack");
        assert_eq!(mod_json["mode"], "addon");

        let loose_zft = fs::read(
            out_dir
                .path()
                .join("mods/vice-bmw-pack/data/vehicles/bmw_m4.zft"),
        )
        .unwrap();
        let hdr = LooseResourceHeader::parse(&loose_zft).unwrap();
        assert_eq!(hdr.virtual_size(), 0x80);

        assert!(mgr.rollback(&receipt.id).unwrap());
        assert!(!out_dir.path().join("mods/vice-bmw-pack").exists());
    }

    #[test]
    fn hybrid_deploy_rebuilds_patch_and_streams_addon_and_rolls_back() {
        let game = tempdir().unwrap();
        let profile = tempdir().unwrap();

        let orig = vec![0x55u8; 0x100];
        let repl = vec![0x66u8; 0x180];
        let addon_zft = vec![0x77u8; 0x120];
        let rpf_path = game.path().join("vehicles.rpf");
        fs::write(
            &rpf_path,
            make_resource_rpf("vehicles/base_car", 3, &orig, 0x80),
        )
        .unwrap();

        let mut ws = EditWorkspace::open(profile.path()).unwrap();
        ws.stage_replacement_with_virtual_size(
            "vehicles.rpf",
            "vehicles/base_car.zft",
            name64("vehicles/base_car"),
            3,
            "model",
            &orig,
            &repl,
            Some(0xC0),
        )
        .unwrap();
        let patch_pkg = profile.path().join("hyb_patch");
        ws.export_as_mod_package("HybPatch", "1.0.0", "patch", &patch_pkg)
            .unwrap();

        let mut mgr = ModManager::open(profile.path()).unwrap();
        mgr.install_folder(&patch_pkg).unwrap();
        mgr.create_addon_mod(
            "HybAddon",
            "1.0.0",
            "addon",
            Some("vehicles"),
            &[(
                "addon_car.zft".into(),
                addon_zft.clone(),
                Some(3),
                Some(0x90),
            )],
        )
        .unwrap();

        let pf = mgr
            .check_deploy_with_options(game.path(), &NoKeyProvider, 8, DeployTargetMode::Hybrid)
            .unwrap();
        assert!(pf.ok, "hybrid preflight failed: {:?}", pf.errors);
        assert_eq!(pf.addon_file_count, 1);

        let receipt = mgr
            .deploy_with_options(
                game.path(),
                game.path(),
                &NoKeyProvider,
                &DeployOptions {
                    confirm_original_mutation: true,
                    deploy_mode: DeployTargetMode::Hybrid,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(receipt.deploy_mode.as_deref(), Some("hybrid"));

        let patched_arch = Archive::open_file(&rpf_path, &NoKeyProvider).unwrap();
        let pe = patched_arch
            .find_entry_by_name64(name64("vehicles/base_car"))
            .unwrap();
        assert_eq!(pe.location.virtual_word.unwrap() & 0x7FFF_FFF0, 0xC0);
        assert_eq!(patched_arch.read_entry(pe, &NoKeyProvider).unwrap(), repl);
        drop(patched_arch);

        let streamed = fs::read(game.path().join("mods/stream/addon_car.zft")).unwrap();
        assert_eq!(
            LooseResourceHeader::parse(&streamed)
                .unwrap()
                .virtual_size(),
            0x90
        );
        assert_eq!(&streamed[16..], addon_zft.as_slice());

        assert!(mgr.rollback(&receipt.id).unwrap());
        assert!(!game.path().join("mods/stream/addon_car.zft").exists());
        let restored = Archive::open_file(&rpf_path, &NoKeyProvider).unwrap();
        let re = restored
            .find_entry_by_name64(name64("vehicles/base_car"))
            .unwrap();
        assert_eq!(restored.read_entry(re, &NoKeyProvider).unwrap(), orig);
    }

    #[test]
    fn loose_file_patches_automerge_deploy_all_modes_and_rollback() {
        let game = tempdir().unwrap();
        let profile = tempdir().unwrap();
        let out_dir = tempdir().unwrap();

        fs::create_dir_all(game.path().join("config")).unwrap();
        let xml_path = game.path().join("config/startup.xml");
        let orig_xml = "<startup><title>Vice</title><fps>60</fps></startup>";
        fs::write(&xml_path, orig_xml).unwrap();

        let mk_pkg = |name: &str, path: &str, find: &str, repl: &str| {
            let pkg = profile.path().join(name);
            let m = ModManifest {
                meta: crate::manifest::ModMeta {
                    name: name.into(),
                    version: "1.0.0".into(),
                    description: "loose test".into(),
                    author: String::new(),
                    target_archive: crate::LOOSE_FILES_ARCHIVE.into(),
                    mode: Some("replace".into()),
                },
                patch: vec![ModPatch {
                    path: format!("0x{:016x}", name64(path)),
                    display_path: Some(path.into()),
                    archive: Some(crate::LOOSE_FILES_ARCHIVE.into()),
                    type_id: Some(0xFF),
                    virtual_size: None,
                    base_sha256: Some(sha256_hex(orig_xml.as_bytes())),
                    file: None,
                    op: vec![PatchOp::Text {
                        find: find.into(),
                        replace: repl.into(),
                        count: 1,
                    }],
                }],
                addon: Vec::new(),
            };
            m.save(&pkg.join("mod.toml")).unwrap();
            pkg
        };

        let p1 = mk_pkg(
            "ModA",
            "config/startup.xml",
            "<title>Vice</title>",
            "<title>ViceVI</title>",
        );
        let p2 = mk_pkg(
            "ModB",
            "config/startup.xml",
            "<fps>60</fps>",
            "<fps>120</fps>",
        );

        let mut mgr = ModManager::open(profile.path()).unwrap();
        mgr.install_folder(&p1).unwrap();
        mgr.install_folder(&p2).unwrap();

        // Preflight reports loose_files mode cleanly.
        let pf = mgr
            .check_deploy_with_options(game.path(), &NoKeyProvider, 8, DeployTargetMode::Hybrid)
            .unwrap();
        assert!(pf.ok, "loose preflight failed: {:?}", pf.errors);
        assert_eq!(pf.archives[0].mode, "loose_files");

        // Refuse same_dir mutation without confirmation.
        let refused = mgr.deploy_with_options(
            game.path(),
            game.path(),
            &NoKeyProvider,
            &DeployOptions {
                confirm_original_mutation: false,
                deploy_mode: DeployTargetMode::Rpf9Rebuild,
                ..Default::default()
            },
        );
        assert!(matches!(refused, Err(ModError::SafetyRefusal(_))));

        // ViseLoose writes under mods/stream/loose/.
        let r_vise = mgr
            .deploy_with_options(
                game.path(),
                out_dir.path(),
                &NoKeyProvider,
                &DeployOptions {
                    confirm_original_mutation: false,
                    deploy_mode: DeployTargetMode::ViseLoose,
                    ..Default::default()
                },
            )
            .unwrap();
        let vise_xml =
            fs::read_to_string(out_dir.path().join("mods/stream/loose/config/startup.xml"))
                .unwrap();
        assert_eq!(
            vise_xml,
            "<startup><title>ViceVI</title><fps>120</fps></startup>"
        );
        assert!(mgr.rollback(&r_vise.id).unwrap());
        assert!(!out_dir
            .path()
            .join("mods/stream/loose/config/startup.xml")
            .exists());

        // OpenRageLoose writes under mods/<slug>/loose/.
        let r_or = mgr
            .deploy_with_options(
                game.path(),
                out_dir.path(),
                &NoKeyProvider,
                &DeployOptions {
                    confirm_original_mutation: false,
                    deploy_mode: DeployTargetMode::OpenRageLoose,
                    ..Default::default()
                },
            )
            .unwrap();
        let or_xml =
            fs::read_to_string(out_dir.path().join("mods/moda/loose/config/startup.xml")).unwrap();
        assert_eq!(
            or_xml,
            "<startup><title>ViceVI</title><fps>60</fps></startup>"
        );
        assert!(mgr.rollback(&r_or.id).unwrap());

        // Hybrid in-place on game_dir creates SHA-256 backup and rolls back cleanly.
        let r_hyb = mgr
            .deploy_with_options(
                game.path(),
                game.path(),
                &NoKeyProvider,
                &DeployOptions {
                    confirm_original_mutation: true,
                    deploy_mode: DeployTargetMode::Hybrid,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            fs::read_to_string(&xml_path).unwrap(),
            "<startup><title>ViceVI</title><fps>120</fps></startup>"
        );
        assert!(mgr.rollback(&r_hyb.id).unwrap());
        assert_eq!(fs::read_to_string(&xml_path).unwrap(), orig_xml);
    }

    #[test]
    fn loose_ttpf_deploy_rollback_bcpack_and_size_cap_guards() {
        use vicevi_assets::texture::codec::{gfx10_mip_chain, retile_level};

        let make_ttpf = |rgba: &[u8]| -> Vec<u8> {
            let (w, h, dxgi) = (8u32, 8u32, 28u32);
            let (places, total) = gfx10_mip_chain(dxgi, w, h, 1, false, 0).unwrap();
            let mut tiled = vec![0u8; total as usize];
            retile_level(rgba, &mut tiled, &places[0], dxgi, false).unwrap();
            TtpfStore::build_stored_store(&[(0x1234_5678, w, h, 1, dxgi, tiled)]).unwrap()
        };

        let game = tempfile::tempdir().unwrap();
        let profile = tempfile::tempdir().unwrap();
        let out_dir = tempfile::tempdir().unwrap();
        let pkg_dir = tempfile::tempdir().unwrap();
        let ttpf_rel = "textures/car_pack.ttpf";
        let ttpf_path = game.path().join(ttpf_rel);
        fs::create_dir_all(ttpf_path.parent().unwrap()).unwrap();

        let red: Vec<u8> = (0..(8 * 8)).flat_map(|_| [255u8, 0, 0, 255]).collect();
        let green: Vec<u8> = (0..(8 * 8)).flat_map(|_| [0u8, 255, 0, 255]).collect();
        let orig_ttpf = make_ttpf(&red);
        let mod_ttpf = make_ttpf(&green);
        fs::write(&ttpf_path, &orig_ttpf).unwrap();

        let pkg = pkg_dir.path().join("ttpf_mod");
        fs::create_dir_all(&pkg).unwrap();
        fs::write(pkg.join("replacement.ttpf"), &mod_ttpf).unwrap();
        let manifest = ModManifest {
            meta: ModMeta {
                name: "TtpfMod".into(),
                version: "1.0.0".into(),
                description: "loose ttpf test".into(),
                author: String::new(),
                target_archive: ttpf_rel.into(),
                mode: Some("replace".into()),
            },
            patch: vec![ModPatch {
                path: format!("0x{:016x}", name64(ttpf_rel)),
                display_path: Some(ttpf_rel.into()),
                archive: Some(ttpf_rel.into()),
                type_id: Some(0xFF),
                virtual_size: None,
                base_sha256: Some(sha256_hex(&orig_ttpf)),
                file: Some("replacement.ttpf".into()),
                op: Vec::new(),
            }],
            addon: Vec::new(),
        };
        manifest.save(&pkg.join("mod.toml")).unwrap();

        let mut mgr = ModManager::open(profile.path()).unwrap();
        mgr.install_folder(&pkg).unwrap();

        // Preflight reports loose_ttpf.
        let pf = mgr
            .check_deploy_with_options(game.path(), &NoKeyProvider, 8, DeployTargetMode::Hybrid)
            .unwrap();
        assert!(pf.ok, "loose_ttpf preflight failed: {:?}", pf.errors);
        assert_eq!(pf.archives[0].mode, "loose_ttpf");

        // Same-dir deploy refused without confirmation.
        let refused = mgr.deploy_with_options(
            game.path(),
            game.path(),
            &NoKeyProvider,
            &DeployOptions {
                confirm_original_mutation: false,
                deploy_mode: DeployTargetMode::Rpf9Rebuild,
                ..Default::default()
            },
        );
        assert!(matches!(refused, Err(ModError::SafetyRefusal(_))));

        // Mirror Rpf9Rebuild deploy.
        let r_mirror = mgr
            .deploy_with_options(
                game.path(),
                out_dir.path(),
                &NoKeyProvider,
                &DeployOptions {
                    confirm_original_mutation: false,
                    deploy_mode: DeployTargetMode::Rpf9Rebuild,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(fs::read(out_dir.path().join(ttpf_rel)).unwrap(), mod_ttpf);
        assert!(mgr.rollback(&r_mirror.id).unwrap());

        // ViseLoose deploy.
        let r_vise = mgr
            .deploy_with_options(
                game.path(),
                out_dir.path(),
                &NoKeyProvider,
                &DeployOptions {
                    confirm_original_mutation: false,
                    deploy_mode: DeployTargetMode::ViseLoose,
                    ..Default::default()
                },
            )
            .unwrap();
        let vise_out = out_dir.path().join("mods/stream/loose").join(ttpf_rel);
        assert_eq!(fs::read(&vise_out).unwrap(), mod_ttpf);
        assert!(mgr.rollback(&r_vise.id).unwrap());
        assert!(!vise_out.exists());

        // OpenRageLoose deploy.
        let r_or = mgr
            .deploy_with_options(
                game.path(),
                out_dir.path(),
                &NoKeyProvider,
                &DeployOptions {
                    confirm_original_mutation: false,
                    deploy_mode: DeployTargetMode::OpenRageLoose,
                    ..Default::default()
                },
            )
            .unwrap();
        let or_out = out_dir.path().join("mods/ttpfmod/loose").join(ttpf_rel);
        assert_eq!(fs::read(&or_out).unwrap(), mod_ttpf);
        let mod_json = fs::read_to_string(out_dir.path().join("mods/ttpfmod/mod.json")).unwrap();
        assert!(mod_json.contains("loose/textures/car_pack.ttpf"));
        assert!(mgr.rollback(&r_or.id).unwrap());

        // Hybrid same_dir deploy creates SHA-256 backup and rolls back cleanly.
        let r_hyb = mgr
            .deploy_with_options(
                game.path(),
                game.path(),
                &NoKeyProvider,
                &DeployOptions {
                    confirm_original_mutation: true,
                    deploy_mode: DeployTargetMode::Hybrid,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(fs::read(&ttpf_path).unwrap(), mod_ttpf);
        assert!(mgr.rollback(&r_hyb.id).unwrap());
        assert_eq!(fs::read(&ttpf_path).unwrap(), orig_ttpf);

        // Patch source .ttpf chunk codec to BCPack (0x04) -> strictly refused.
        let mut bcpack_ttpf = orig_ttpf.clone();
        let a = u32::from_le_bytes(bcpack_ttpf[0x18..0x1C].try_into().unwrap());
        bcpack_ttpf[0x18..0x1C].copy_from_slice(&((a & 0xC0FF_FFFF) | (0x04 << 24)).to_le_bytes());
        fs::write(&ttpf_path, &bcpack_ttpf).unwrap();
        let pf_bc = mgr
            .check_deploy_with_options(game.path(), &NoKeyProvider, 8, DeployTargetMode::Hybrid)
            .unwrap();
        assert!(!pf_bc.ok);
        assert_eq!(pf_bc.archives[0].mode, "refused");
        let deploy_bc = mgr.deploy_with_options(
            game.path(),
            out_dir.path(),
            &NoKeyProvider,
            &DeployOptions {
                confirm_original_mutation: false,
                deploy_mode: DeployTargetMode::ViseLoose,
                ..Default::default()
            },
        );
        assert!(matches!(deploy_bc, Err(ModError::SafetyRefusal(_))));

        // Sparse file > 256 MiB -> strictly refused.
        let big = File::create(&ttpf_path).unwrap();
        big.set_len(TtpfStore::MAX_EDITABLE_TTPF_BYTES + 1).unwrap();
        drop(big);
        let pf_big = mgr
            .check_deploy_with_options(game.path(), &NoKeyProvider, 8, DeployTargetMode::Hybrid)
            .unwrap();
        assert!(!pf_big.ok);
        assert_eq!(pf_big.archives[0].mode, "refused");
    }
}
