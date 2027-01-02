//! External native game-format source inspection, pre-import 3D Studio preview,
//! 1-click Replace Pack assistant, and non-destructive loose Add-on creation.

use crate::commands::{discover_ttpf_paths, ensure_edit_mode_enabled, open_nested_chain};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::State;
use vicevi_assets::base64_encode;
use vicevi_assets::model::{
    build_vehicle_studio_glb, collision_to_glb, decode_collision, decode_drawable_or_dict,
    decode_fragment, CollisionOverlayData, StudioBuildParams, TextureCatalog, VehicleStudioPayload,
};
use vicevi_assets::texture::ztd::ZtdDictionary;
use vicevi_assets::texture::BcPackTables;
use vicevi_crypto::{KeyProvider, NoKeyProvider, PlatformProfile};
use vicevi_index::{search_entries, EntryRow, IndexDb, SearchQuery};
use vicevi_mods::{
    sha256_hex, EditWorkspace, InstalledMod, ModManager, ModManifest, ModMeta, ModPatch,
    StagedChange,
};
use vicevi_names::NameRegistry;
use vicevi_rpf9::{Archive, LooseResourceHeader};

const MAX_EXTERNAL_ITEMS: usize = 512;
const MAX_EXTERNAL_DEPTH: usize = 6;
const MAX_EXTERNAL_ZIP_BYTES: u64 = 512 * 1024 * 1024;
const MAX_SINGLE_EXTERNAL_FILE: u64 = 128 * 1024 * 1024;
const MAX_COMPANION_EXTERNAL_ZTDS: usize = 12;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalNativeItem {
    pub id: String,
    pub rel_path: String,
    pub display_name: String,
    pub ext: String,
    pub type_id: u8,
    pub asset_kind: String,
    pub size: u64,
    pub virtual_size: Option<u32>,
    pub has_rsc8: bool,
    pub is_hi_variant: bool,
    pub previewable_3d: bool,
    pub source_container: String, // "file" | "folder" | "zip" | "rpf"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuggestedVehicleTarget {
    pub archive_path: String,
    pub entry_path: String,
    pub entry_name64_hex: String,
    pub type_id: u8,
    pub display_name: String,
    pub stem: String,
    pub score: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeReplaceMapping {
    pub item_id: String,
    pub target_archive_path: String,
    pub target_entry_path: String,
    pub target_name64_hex: String,
    pub target_type_id: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalSourceInspection {
    pub source_path: String,
    pub source_kind: String, // "file" | "folder" | "zip" | "rpf"
    pub source_label: String,
    pub items: Vec<ExternalNativeItem>,
    pub is_vehicle_pack: bool,
    pub detected_stem: Option<String>,
    pub suggested_targets: Vec<SuggestedVehicleTarget>,
    pub suggested_mappings: Vec<NativeReplaceMapping>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeReplaceResult {
    pub action: String,
    pub applied_count: usize,
    pub auto_enabled_edit_mode: bool,
    pub staged_changes: Vec<StagedChange>,
    pub exported_mod_dir: Option<String>,
    pub installed_mod: Option<InstalledMod>,
}

struct LoadedPayload {
    item: ExternalNativeItem,
    raw_bytes: Vec<u8>,
}

fn strip_rsc8_if_present(bytes: &[u8]) -> (&[u8], Option<u32>, bool) {
    if let Ok(hdr) = LooseResourceHeader::parse(bytes) {
        (&bytes[16..], Some(hdr.virtual_size()), true)
    } else {
        (bytes, None, false)
    }
}

fn infer_type_id_from_ext(ext: &str) -> u8 {
    match ext.to_ascii_lowercase().as_str() {
        "zdr" => 2,
        "zft" => 3,
        "zdd" => 4,
        "ztd" => 5,
        "zbn" => 6,
        "zbd" => 7,
        _ => 0xFF,
    }
}

fn infer_asset_kind_label(ext: &str, type_id: u8) -> &'static str {
    if type_id == 3 || ext.eq_ignore_ascii_case("zft") {
        "fragment"
    } else if type_id == 2 || ext.eq_ignore_ascii_case("zdr") {
        "drawable"
    } else if type_id == 4 || ext.eq_ignore_ascii_case("zdd") {
        "drawable_dict"
    } else if type_id == 5 || ext.eq_ignore_ascii_case("ztd") {
        "texture_dict"
    } else if matches!(type_id, 6 | 7)
        || ext.eq_ignore_ascii_case("zbn")
        || ext.eq_ignore_ascii_case("zbd")
    {
        "collision"
    } else if matches!(
        ext.to_ascii_lowercase().as_str(),
        "meta" | "xml" | "json" | "txt" | "cfg"
    ) {
        "metadata"
    } else if ext.eq_ignore_ascii_case("awc") {
        "audio"
    } else {
        "raw"
    }
}

fn is_supported_native_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "zft"
            | "zdr"
            | "zdd"
            | "ztd"
            | "zbn"
            | "zbd"
            | "meta"
            | "xml"
            | "json"
            | "awc"
            | "txt"
            | "cfg"
            | "gxt2"
    )
}

fn is_previewable_3d(ext: &str, type_id: u8) -> bool {
    matches!(type_id, 2..=4 | 6 | 7)
        || matches!(
            ext.to_ascii_lowercase().as_str(),
            "zft" | "zdr" | "zdd" | "zbn" | "zbd"
        )
}

fn split_stem_and_hi(name: &str) -> (String, bool) {
    let base = name.replace('\\', "/");
    let file = base.rsplit_once('/').map_or(base.as_str(), |(_, f)| f);
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let lower = stem.to_ascii_lowercase();
    let is_hi = lower.ends_with("_hi") || lower.ends_with("+hi");
    let clean = lower
        .strip_suffix("_hi")
        .or_else(|| lower.strip_suffix("+hi"))
        .or_else(|| lower.strip_suffix("_mid"))
        .unwrap_or(&lower)
        .to_string();
    (clean, is_hi)
}

fn ext_of_path(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn read_bounded_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let meta =
        fs::metadata(path).map_err(|e| format!("failed to inspect '{}': {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("'{}' is not a regular file", path.display()));
    }
    if meta.len() > MAX_SINGLE_EXTERNAL_FILE {
        return Err(format!(
            "'{}' exceeds {} MiB safety limit",
            path.display(),
            MAX_SINGLE_EXTERNAL_FILE / (1024 * 1024)
        ));
    }
    fs::read(path).map_err(|e| format!("failed to read '{}': {e}", path.display()))
}

fn open_external_rpf_bytes(
    bytes: Vec<u8>,
    label: &str,
    keys: &dyn KeyProvider,
) -> Result<Archive, String> {
    Archive::open_bytes(bytes.clone(), label, keys)
        .or_else(|_| Archive::open_bytes(bytes, label, &NoKeyProvider))
        .map_err(|e| format!("failed to open external RPF '{label}': {e}"))
}

fn open_external_rpf_file(path: &Path, keys: &dyn KeyProvider) -> Result<Archive, String> {
    Archive::open_file(path, keys)
        .or_else(|_| Archive::open_file(path, &NoKeyProvider))
        .map_err(|e| format!("failed to open external RPF '{}': {e}", path.display()))
}

fn build_item_from_bytes(
    id: String,
    rel_path: String,
    display_name: String,
    container: &str,
    bytes: &[u8],
    explicit_type_id: Option<u8>,
    explicit_v_sz: Option<u32>,
) -> ExternalNativeItem {
    let ext = ext_of_path(&display_name);
    let (_stripped, rsc8_v_sz, has_rsc8) = strip_rsc8_if_present(bytes);
    let type_id = explicit_type_id.unwrap_or_else(|| infer_type_id_from_ext(&ext));
    let (_, is_hi_variant) = split_stem_and_hi(&display_name);
    let previewable_3d = is_previewable_3d(&ext, type_id);
    ExternalNativeItem {
        id,
        rel_path,
        display_name,
        asset_kind: infer_asset_kind_label(&ext, type_id).into(),
        ext,
        type_id,
        size: bytes.len() as u64,
        virtual_size: explicit_v_sz.or(rsc8_v_sz),
        has_rsc8,
        is_hi_variant,
        previewable_3d,
        source_container: container.into(),
    }
}

fn index_rpf_archive(
    archive: &Archive,
    rpf_prefix: &str,
    keys: &dyn KeyProvider,
    names: &Mutex<NameRegistry>,
    plat: &PlatformProfile,
    out_items: &mut Vec<ExternalNativeItem>,
    out_payloads: Option<&mut HashMap<String, LoadedPayload>>,
) {
    let mut payloads = out_payloads;
    let guard = names.lock().unwrap_or_else(|e| e.into_inner());
    for entry in archive.entries() {
        if out_items.len() >= MAX_EXTERNAL_ITEMS {
            break;
        }
        if entry.is_nested_rpf() {
            continue;
        }
        let res = guard.resolve(entry.name64, entry.joaat, entry.location.type_id, plat);
        let disp = res.display_name;
        let ext = ext_of_path(&disp);
        let tid = entry.location.type_id;
        if !matches!(tid, 2..=7) && !is_supported_native_ext(&ext) {
            continue;
        }
        let id = if rpf_prefix.is_empty() {
            format!("rpf::0x{:016x}_t{tid}", entry.name64)
        } else {
            format!("rpf::{rpf_prefix}::0x{:016x}_t{tid}", entry.name64)
        };
        let rel_path = if rpf_prefix.is_empty() {
            disp.clone()
        } else {
            format!("{rpf_prefix}::{disp}")
        };
        let v_sz = entry.location.virtual_word.map(|w| w & 0x7FFF_FFF0);
        let (_, is_hi_variant) = split_stem_and_hi(&disp);
        let item = ExternalNativeItem {
            id: id.clone(),
            rel_path,
            display_name: disp,
            asset_kind: infer_asset_kind_label(&ext, tid).into(),
            ext,
            type_id: tid,
            size: entry.location.decoded_size,
            virtual_size: v_sz,
            has_rsc8: false,
            is_hi_variant,
            previewable_3d: is_previewable_3d(plat.extension_for_type(tid).unwrap_or(""), tid),
            source_container: "rpf".into(),
        };
        if let Some(ref mut map) = payloads {
            if let Ok(raw_bytes) = archive
                .read_entry(entry, keys)
                .or_else(|_| archive.read_entry(entry, &NoKeyProvider))
            {
                map.insert(
                    id.clone(),
                    LoadedPayload {
                        item: item.clone(),
                        raw_bytes,
                    },
                );
            }
        }
        out_items.push(item);
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_external_folder(
    root: &Path,
    cur: &Path,
    depth: usize,
    keys: &dyn KeyProvider,
    names: &Mutex<NameRegistry>,
    plat: &PlatformProfile,
    out_items: &mut Vec<ExternalNativeItem>,
    mut out_payloads: Option<&mut HashMap<String, LoadedPayload>>,
    warnings: &mut Vec<String>,
) -> Result<(), String> {
    if depth > MAX_EXTERNAL_DEPTH || out_items.len() >= MAX_EXTERNAL_ITEMS {
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(cur)
        .map_err(|e| format!("failed to read folder '{}': {e}", cur.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        if out_items.len() >= MAX_EXTERNAL_ITEMS {
            warnings.push(format!("Scan truncated at {MAX_EXTERNAL_ITEMS} items."));
            break;
        }
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            warnings.push(format!("Skipped symlink '{}'.", path.display()));
            continue;
        }
        if ft.is_dir() {
            walk_external_folder(
                root,
                &path,
                depth + 1,
                keys,
                names,
                plat,
                out_items,
                out_payloads.as_deref_mut(),
                warnings,
            )?;
            continue;
        }
        if !ft.is_file() {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let display_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&rel)
            .to_string();
        let ext = ext_of_path(&display_name);
        if ext == "rpf" {
            match open_external_rpf_file(&path, keys) {
                Ok(arch) => index_rpf_archive(
                    &arch,
                    &rel,
                    keys,
                    names,
                    plat,
                    out_items,
                    out_payloads.as_deref_mut(),
                ),
                Err(e) => warnings.push(e),
            }
            continue;
        }
        if !is_supported_native_ext(&ext) {
            continue;
        }
        let raw_bytes = match read_bounded_bytes(&path) {
            Ok(b) => b,
            Err(e) => {
                warnings.push(e);
                continue;
            }
        };
        let id = format!("file::{rel}");
        let item = build_item_from_bytes(
            id.clone(),
            rel,
            display_name,
            "folder",
            &raw_bytes,
            None,
            None,
        );
        if let Some(ref mut map) = out_payloads {
            let (stripped, v_sz, _) = strip_rsc8_if_present(&raw_bytes);
            let mut clean_item = item.clone();
            clean_item.virtual_size = clean_item.virtual_size.or(v_sz);
            map.insert(
                id,
                LoadedPayload {
                    item: clean_item,
                    raw_bytes: stripped.to_vec(),
                },
            );
        }
        out_items.push(item);
    }
    Ok(())
}

type ScanSourceResult = (
    String,
    Vec<ExternalNativeItem>,
    HashMap<String, LoadedPayload>,
    Vec<String>,
);

fn scan_external_source(
    source_path: &Path,
    keys: &dyn KeyProvider,
    names: &Mutex<NameRegistry>,
    plat: &PlatformProfile,
    collect_payloads: bool,
) -> Result<ScanSourceResult, String> {
    if !source_path.exists() {
        return Err(format!(
            "Source path does not exist: '{}'",
            source_path.display()
        ));
    }
    let meta = fs::symlink_metadata(source_path)
        .map_err(|e| format!("failed to stat '{}': {e}", source_path.display()))?;
    if meta.file_type().is_symlink() {
        return Err("Refusing symlink as external source".into());
    }

    let mut items = Vec::new();
    let mut payloads: HashMap<String, LoadedPayload> = HashMap::new();
    let mut warnings = Vec::new();

    if meta.is_dir() {
        walk_external_folder(
            source_path,
            source_path,
            0,
            keys,
            names,
            plat,
            &mut items,
            collect_payloads.then_some(&mut payloads),
            &mut warnings,
        )?;
        return Ok(("folder".into(), items, payloads, warnings));
    }

    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let file_name = source_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("asset")
        .to_string();

    if ext == "rpf" {
        let arch = open_external_rpf_file(source_path, keys)?;
        index_rpf_archive(
            &arch,
            "",
            keys,
            names,
            plat,
            &mut items,
            collect_payloads.then_some(&mut payloads),
        );
        return Ok(("rpf".into(), items, payloads, warnings));
    }

    if ext == "zip" {
        let file = File::open(source_path)
            .map_err(|e| format!("failed to open zip '{}': {e}", source_path.display()))?;
        let mut zip = zip::ZipArchive::new(file)
            .map_err(|e| format!("invalid zip '{}': {e}", source_path.display()))?;
        let mut total_read = 0u64;
        for i in 0..zip.len() {
            if items.len() >= MAX_EXTERNAL_ITEMS {
                warnings.push(format!("Zip scan truncated at {MAX_EXTERNAL_ITEMS} items."));
                break;
            }
            let f = zip
                .by_index(i)
                .map_err(|e| format!("zip entry error: {e}"))?;
            if f.is_symlink() {
                warnings.push("Skipped symlink entry inside zip.".into());
                continue;
            }
            if f.is_dir() {
                continue;
            }
            let Some(enclosed) = f.enclosed_name() else {
                warnings.push("Skipped unsafe zip-slip entry path.".into());
                continue;
            };
            let rel = enclosed.to_string_lossy().replace('\\', "/");
            let disp = enclosed
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&rel)
                .to_string();
            let entry_ext = ext_of_path(&disp);
            if entry_ext != "rpf" && !is_supported_native_ext(&entry_ext) {
                continue;
            }
            let remaining = MAX_EXTERNAL_ZIP_BYTES.saturating_sub(total_read);
            let cap = remaining.min(MAX_SINGLE_EXTERNAL_FILE);
            let mut buf = Vec::new();
            let read_n = f
                .take(cap.saturating_add(1))
                .read_to_end(&mut buf)
                .map_err(|e| format!("failed to read zip entry '{rel}': {e}"))?
                as u64;
            if read_n > cap {
                return Err(format!("Zip entry '{rel}' exceeds safety size limit"));
            }
            total_read = total_read.saturating_add(read_n);
            if entry_ext == "rpf" {
                match open_external_rpf_bytes(buf, &rel, keys) {
                    Ok(arch) => index_rpf_archive(
                        &arch,
                        &rel,
                        keys,
                        names,
                        plat,
                        &mut items,
                        collect_payloads.then_some(&mut payloads),
                    ),
                    Err(e) => warnings.push(e),
                }
                continue;
            }
            let id = format!("zip::{rel}");
            let item = build_item_from_bytes(id.clone(), rel, disp, "zip", &buf, None, None);
            if collect_payloads {
                let (stripped, v_sz, _) = strip_rsc8_if_present(&buf);
                let mut clean_item = item.clone();
                clean_item.virtual_size = clean_item.virtual_size.or(v_sz);
                payloads.insert(
                    id,
                    LoadedPayload {
                        item: clean_item,
                        raw_bytes: stripped.to_vec(),
                    },
                );
            }
            items.push(item);
        }
        return Ok(("zip".into(), items, payloads, warnings));
    }

    if !is_supported_native_ext(&ext) {
        return Err(format!(
            "Unsupported external format '.{ext}'. Expected .zft, .zdr, .zdd, .ztd, .meta, .xml, .json, .awc, .rpf, .zip, or a folder."
        ));
    }
    let raw_bytes = read_bounded_bytes(source_path)?;
    let id = format!("file::{file_name}");
    let item = build_item_from_bytes(
        id.clone(),
        file_name.clone(),
        file_name,
        "file",
        &raw_bytes,
        None,
        None,
    );
    if collect_payloads {
        let (stripped, v_sz, _) = strip_rsc8_if_present(&raw_bytes);
        let mut clean_item = item.clone();
        clean_item.virtual_size = clean_item.virtual_size.or(v_sz);
        payloads.insert(
            id,
            LoadedPayload {
                item: clean_item,
                raw_bytes: stripped.to_vec(),
            },
        );
    }
    items.push(item);
    Ok(("file".into(), items, payloads, warnings))
}

fn detect_pack_stem(items: &[ExternalNativeItem]) -> (bool, Option<String>) {
    let has_zft = items.iter().any(|i| i.ext == "zft" || i.type_id == 3);
    let has_zdr = items.iter().any(|i| i.ext == "zdr" || i.type_id == 2);
    let has_ztd = items.iter().any(|i| i.ext == "ztd" || i.type_id == 5);
    let is_vehicle_pack = has_zft || (has_zdr && has_ztd);

    let mut stem_counts: BTreeMap<String, usize> = BTreeMap::new();
    for item in items {
        if matches!(item.type_id, 2..=5) {
            let (stem, _) = split_stem_and_hi(&item.display_name);
            if !stem.is_empty() && stem != "vehshare" && !stem.starts_with("0x") {
                *stem_counts.entry(stem).or_insert(0) += 1;
            }
        }
    }
    let detected = stem_counts
        .into_iter()
        .max_by_key(|(stem, count)| (*count, stem.len()))
        .map(|(s, _)| s);
    (is_vehicle_pack, detected)
}

fn suggest_targets_and_mappings(
    db: &IndexDb,
    items: &[ExternalNativeItem],
    detected_stem: Option<&str>,
) -> (Vec<SuggestedVehicleTarget>, Vec<NativeReplaceMapping>) {
    let mut all_zfts = Vec::new();
    if let Ok(page) = search_entries(
        db,
        &SearchQuery {
            extension: Some("zft".into()),
            limit: 120,
            ..Default::default()
        },
    ) {
        all_zfts = page.items;
    }

    let mut targets: Vec<SuggestedVehicleTarget> = Vec::new();
    for row in &all_zfts {
        let (stem, is_hi) = split_stem_and_hi(&row.display_name);
        if is_hi {
            continue;
        }
        let score = if let Some(ds) = detected_stem {
            if stem == ds {
                100
            } else if stem.contains(ds) || ds.contains(&stem) {
                70
            } else {
                30
            }
        } else {
            20
        };
        targets.push(SuggestedVehicleTarget {
            archive_path: row.archive_path.clone(),
            entry_path: row.display_name.clone(),
            entry_name64_hex: row.name64_hex.clone(),
            type_id: u8::try_from(row.type_id).unwrap_or(0xFF),
            display_name: row.display_name.clone(),
            stem,
            score,
        });
    }
    targets.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(a.display_name.cmp(&b.display_name))
    });
    targets.truncate(24);

    let mut mappings = Vec::new();
    if let Some(top) = targets.first() {
        let arch_entries: Vec<EntryRow> = db
            .list_entries_in_archive(&top.archive_path, 500, 0)
            .unwrap_or_default();

        for item in items {
            let candidate = if item.ext == "zft" || item.type_id == 3 {
                arch_entries.iter().find(|e| {
                    let (es, ehi) = split_stem_and_hi(&e.display_name);
                    e.type_id == 3 && es == top.stem && ehi == item.is_hi_variant
                })
            } else if item.ext == "ztd" || item.type_id == 5 {
                let (item_stem, item_hi) = split_stem_and_hi(&item.display_name);
                arch_entries
                    .iter()
                    .find(|e| {
                        let (es, ehi) = split_stem_and_hi(&e.display_name);
                        e.type_id == 5 && es == item_stem && ehi == item_hi
                    })
                    .or_else(|| {
                        arch_entries.iter().find(|e| {
                            let (es, _) = split_stem_and_hi(&e.display_name);
                            e.type_id == 5 && es == top.stem
                        })
                    })
            } else if item.display_name.to_ascii_lowercase().ends_with(".meta") {
                let file_l = item.display_name.to_ascii_lowercase();
                arch_entries
                    .iter()
                    .find(|e| e.display_name.to_ascii_lowercase().ends_with(&file_l))
            } else if item.ext == "zdr" || item.type_id == 2 {
                let (item_stem, _) = split_stem_and_hi(&item.display_name);
                arch_entries.iter().find(|e| {
                    let (es, _) = split_stem_and_hi(&e.display_name);
                    e.type_id == 2 && es == item_stem
                })
            } else {
                None
            };

            if let Some(target_row) = candidate {
                mappings.push(NativeReplaceMapping {
                    item_id: item.id.clone(),
                    target_archive_path: target_row.archive_path.clone(),
                    target_entry_path: target_row.display_name.clone(),
                    target_name64_hex: target_row.name64_hex.clone(),
                    target_type_id: u8::try_from(target_row.type_id).unwrap_or(0xFF),
                });
            }
        }
    }

    (targets, mappings)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn inspect_external_native_source_core(
    db_path: &Path,
    source_path: &Path,
    keys: &dyn KeyProvider,
    names: &Mutex<NameRegistry>,
    plat: &PlatformProfile,
) -> Result<ExternalSourceInspection, String> {
    let (source_kind, items, _payloads, warnings) =
        scan_external_source(source_path, keys, names, plat, false)?;
    let source_label = source_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("source")
        .to_string();
    let (is_vehicle_pack, detected_stem) = detect_pack_stem(&items);
    let (suggested_targets, suggested_mappings) = if db_path.exists() {
        IndexDb::open(db_path)
            .map(|db| suggest_targets_and_mappings(&db, &items, detected_stem.as_deref()))
            .unwrap_or_default()
    } else {
        (Vec::new(), Vec::new())
    };
    Ok(ExternalSourceInspection {
        source_path: source_path.display().to_string(),
        source_kind,
        source_label,
        items,
        is_vehicle_pack,
        detected_stem,
        suggested_targets,
        suggested_mappings,
        warnings,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn preview_external_native_studio_core(
    game_dir: &Path,
    source_path: &Path,
    item_id: &str,
    lod_index: u8,
    keys: &dyn KeyProvider,
    names: &Mutex<NameRegistry>,
    plat: &PlatformProfile,
    bcpack_tables: Option<&BcPackTables>,
) -> Result<VehicleStudioPayload, String> {
    let (_kind, _items, payloads, _warnings) =
        scan_external_source(source_path, keys, names, plat, true)?;
    let target = payloads
        .get(item_id)
        .ok_or_else(|| format!("external item '{item_id}' not found in source"))?;
    if !target.item.previewable_3d {
        return Err(format!(
            "'{}' is not a previewable 3D model (.zft/.zdr/.zdd/.zbn/.zbd)",
            target.item.display_name
        ));
    }
    let (raw_model, rsc8_v, _) = strip_rsc8_if_present(&target.raw_bytes);
    let v_sz = target.item.virtual_size.or(rsc8_v).unwrap_or(0) as usize;
    if v_sz == 0 {
        return Err(format!(
            "'{}' has no known virtual_size (wrap with RSC8 or load from an .rpf archive)",
            target.item.display_name
        ));
    }

    if matches!(target.item.type_id, 6 | 7) || target.item.ext == "zbn" || target.item.ext == "zbd"
    {
        let is_dict = target.item.type_id == 7 || target.item.ext == "zbd";
        let decoded = decode_collision(raw_model, v_sz, is_dict, &target.item.display_name)
            .map_err(|e| e.to_string())?;
        let (glb, summary) = collision_to_glb(&decoded).map_err(|e| e.to_string())?;
        return Ok(VehicleStudioPayload {
            summary,
            glb_base64: base64_encode(&glb),
            available_lods: vec![0],
            active_lod: 0,
            has_hi_variant: false,
            using_hi_variant: false,
            is_vehicle: false,
            bones: Vec::new(),
            parts: Vec::new(),
            materials: Vec::new(),
            liveries: Vec::new(),
            available_rims: Vec::new(),
            active_rim_id: None,
            bcpack_missing: false,
            bcpack_missing_count: 0,
            texture_sources: Default::default(),
            collision: Some(decoded.overlay),
        });
    }

    let drawables = match target.item.type_id {
        3 => decode_fragment(raw_model, v_sz)
            .map(|f| f.drawables)
            .map_err(|e| e.to_string())?,
        4 => decode_drawable_or_dict(raw_model, v_sz, true)
            .map(|m| m.drawables)
            .map_err(|e| e.to_string())?,
        _ => decode_drawable_or_dict(raw_model, v_sz, false)
            .map(|m| m.drawables)
            .map_err(|e| e.to_string())?,
    };

    let mut catalog = TextureCatalog::default();
    for d in &drawables {
        catalog.add_embedded(&d.embedded_textures);
    }

    let (target_stem, _) = split_stem_and_hi(&target.item.display_name);
    let mut ztd_candidates: Vec<(&LoadedPayload, u8)> = payloads
        .values()
        .filter(|p| p.item.type_id == 5 || p.item.ext == "ztd")
        .map(|p| {
            let (s, hi) = split_stem_and_hi(&p.item.display_name);
            let prio = if s == target_stem && !hi {
                0
            } else if s == target_stem && hi {
                1
            } else if s == "vehshare" || s == "vehicles_shared" {
                2
            } else {
                3
            };
            (p, prio)
        })
        .collect();
    ztd_candidates.sort_by_key(|(p, prio)| (*prio, p.item.display_name.clone()));

    let mut loaded_ztds = 0usize;
    for (ztd_loaded, _) in ztd_candidates.into_iter().take(MAX_COMPANION_EXTERNAL_ZTDS) {
        let (ztd_raw, ztd_rsc8_v, _) = strip_rsc8_if_present(&ztd_loaded.raw_bytes);
        let ztd_v = ztd_loaded.item.virtual_size.or(ztd_rsc8_v).unwrap_or(0) as usize;
        if ztd_v < 0x40 {
            continue;
        }
        if let Ok(dict) = ZtdDictionary::parse(ztd_raw, ztd_v) {
            catalog.add_companion_ztd(ztd_loaded.item.display_name.clone(), dict, ztd_raw.to_vec());
            loaded_ztds += 1;
        }
    }

    // Search companion external collision (.zbn/.zbd) matching stem, stem_col, or hi@stem.
    let col_matches = |name: &str| -> Option<u8> {
        let (s, _) = split_stem_and_hi(name);
        if s == target_stem {
            Some(0)
        } else if s == format!("{target_stem}_col") {
            Some(1)
        } else if s == format!("hi@{target_stem}") {
            Some(2)
        } else {
            None
        }
    };
    let mut collision_overlay: Option<CollisionOverlayData> = payloads
        .values()
        .filter_map(|p| {
            let is_col =
                matches!(p.item.type_id, 6 | 7) || p.item.ext == "zbn" || p.item.ext == "zbd";
            if !is_col {
                return None;
            }
            col_matches(&p.item.display_name).map(|prio| (prio, p))
        })
        .min_by_key(|(prio, p)| (*prio, p.item.display_name.clone()))
        .and_then(|(_, p)| {
            let (raw, rsc8_v, _) = strip_rsc8_if_present(&p.raw_bytes);
            let cv = p.item.virtual_size.or(rsc8_v).unwrap_or(0) as usize;
            let is_dict = p.item.type_id == 7 || p.item.ext == "zbd";
            decode_collision(raw, cv, is_dict, &p.item.display_name)
                .ok()
                .map(|d| d.overlay)
        });

    // Bonus: if previewing a standalone file (e.g. my_car.zft), also probe its parent directory
    // non-recursively for matching `<stem>.ztd`, `<stem>_hi.ztd`, `<stem>+hi.ztd`, `vehshare.ztd`,
    // and companion `<stem>.zbn` / `<stem>.zbd`.
    if source_path.is_file() {
        if let Some(parent) = source_path.parent() {
            if let Ok(rd) = fs::read_dir(parent) {
                let mut sib_ztds: Vec<PathBuf> = Vec::new();
                let mut sib_cols: Vec<(u8, PathBuf)> = Vec::new();
                for e in rd.filter_map(Result::ok) {
                    let Ok(ft) = e.file_type() else {
                        continue;
                    };
                    if !ft.is_file() || ft.is_symlink() {
                        continue;
                    }
                    let name = e.file_name().to_string_lossy().to_string();
                    let lower = name.to_ascii_lowercase();
                    if lower.ends_with(".ztd") {
                        let (s, _) = split_stem_and_hi(&name);
                        if s == target_stem || s == "vehshare" || s == "vehicles_shared" {
                            sib_ztds.push(e.path());
                        }
                    } else if lower.ends_with(".zbn") || lower.ends_with(".zbd") {
                        if let Some(prio) = col_matches(&name) {
                            sib_cols.push((prio, e.path()));
                        }
                    }
                }
                sib_ztds.sort();
                for sib in sib_ztds {
                    if loaded_ztds >= MAX_COMPANION_EXTERNAL_ZTDS {
                        break;
                    }
                    if let Ok(bytes) = read_bounded_bytes(&sib) {
                        let (ztd_raw, ztd_v_opt, _) = strip_rsc8_if_present(&bytes);
                        let ztd_v = ztd_v_opt.unwrap_or(0) as usize;
                        if ztd_v >= 0x40 {
                            if let Ok(dict) = ZtdDictionary::parse(ztd_raw, ztd_v) {
                                let label = sib
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("companion.ztd")
                                    .to_string();
                                catalog.add_companion_ztd(label, dict, ztd_raw.to_vec());
                                loaded_ztds += 1;
                            }
                        }
                    }
                }
                if collision_overlay.is_none() {
                    sib_cols.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                    if let Some((_, col_path)) = sib_cols.first() {
                        if let Ok(bytes) = read_bounded_bytes(col_path) {
                            let (c_raw, c_v_opt, _) = strip_rsc8_if_present(&bytes);
                            let c_v = c_v_opt.unwrap_or(0) as usize;
                            let name = col_path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("companion.zbn");
                            let is_dict = name.to_ascii_lowercase().ends_with(".zbd");
                            if let Ok(decoded) = decode_collision(c_raw, c_v, is_dict, name) {
                                collision_overlay = Some(decoded.overlay);
                            }
                        }
                    }
                }
            }
        }
    }

    catalog.add_ttpf_paths(discover_ttpf_paths(game_dir));

    let (_glb, studio) = build_vehicle_studio_glb(StudioBuildParams {
        drawables: &drawables,
        catalog: &catalog,
        bcpack_tables,
        lod_index,
        has_hi_variant: false,
        using_hi_variant: target.item.is_hi_variant,
        available_rims: Vec::new(),
        rim_override: None,
        export_options: None,
        collision: collision_overlay,
    })
    .map_err(|e| e.to_string())?;
    Ok(studio)
}

fn kind_for_staged_item(item: &ExternalNativeItem) -> &'static str {
    match item.type_id {
        2..=4 => "model",
        5 => "texture",
        _ => match item.ext.as_str() {
            "meta" | "xml" | "json" | "txt" | "cfg" => "text",
            "awc" => "audio",
            _ => "raw",
        },
    }
}

fn sanitize_slug(name: &str) -> String {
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
        "native-pack".into()
    } else {
        out
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_native_replace_pack_core(
    game_dir: &Path,
    profile_dir: &Path,
    source_path: &Path,
    mappings: &[NativeReplaceMapping],
    action: &str,
    mod_name: Option<&str>,
    mod_version: Option<&str>,
    mod_description: Option<&str>,
    out_dir: Option<&Path>,
    install_into_manager: bool,
    keys: &dyn KeyProvider,
    names: &Mutex<NameRegistry>,
    plat: &PlatformProfile,
) -> Result<NativeReplaceResult, String> {
    if mappings.is_empty() {
        return Err("No file mappings selected.".into());
    }
    let (_kind, _items, payloads, _warnings) =
        scan_external_source(source_path, keys, names, plat, true)?;

    if action == "stage" {
        let mut ws = EditWorkspace::open(profile_dir).map_err(|e| e.to_string())?;
        let auto_enabled = ensure_edit_mode_enabled(&mut ws)?;
        let mut staged_changes = Vec::new();

        for m in mappings {
            let loaded = payloads
                .get(&m.item_id)
                .ok_or_else(|| format!("external item '{}' not found", m.item_id))?;
            let (raw_payload, rsc8_v, _) = strip_rsc8_if_present(&loaded.raw_bytes);
            let archive = open_nested_chain(game_dir, &m.target_archive_path, keys)?;
            let h64 = u64::from_str_radix(
                m.target_name64_hex
                    .trim_start_matches("0x")
                    .trim_start_matches("0X"),
                16,
            )
            .map_err(|e| format!("invalid target hash64: {e}"))?;
            let entry = archive
                .entries()
                .iter()
                .find(|e| e.name64 == h64 && e.location.type_id == m.target_type_id)
                .or_else(|| archive.find_entry_by_name64(h64))
                .ok_or_else(|| {
                    format!(
                        "target '{}' not found in '{}'",
                        m.target_entry_path, m.target_archive_path
                    )
                })?;
            let orig = archive.read_entry(entry, keys).map_err(|e| e.to_string())?;
            let v_sz = loaded.item.virtual_size.or(rsc8_v);
            let change = ws
                .stage_replacement_with_virtual_size(
                    &m.target_archive_path,
                    &m.target_entry_path,
                    h64,
                    entry.location.type_id,
                    kind_for_staged_item(&loaded.item),
                    &orig,
                    raw_payload,
                    v_sz,
                )
                .map_err(|e| e.to_string())?;
            staged_changes.push(change);
        }

        return Ok(NativeReplaceResult {
            action: "stage".into(),
            applied_count: staged_changes.len(),
            auto_enabled_edit_mode: auto_enabled,
            staged_changes,
            exported_mod_dir: None,
            installed_mod: None,
        });
    }

    if action == "export_mod" {
        let name = mod_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Native Replace Pack");
        let version = mod_version
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("1.0.0");
        let description = mod_description.map(str::trim).unwrap_or("");
        let target_dir = out_dir.map(PathBuf::from).unwrap_or_else(|| {
            profile_dir
                .join("mods")
                .join("exports")
                .join(sanitize_slug(name))
        });
        fs::create_dir_all(target_dir.join("files"))
            .map_err(|e| format!("failed to create export dir: {e}"))?;

        let mut patches = Vec::new();
        for (idx, m) in mappings.iter().enumerate() {
            let loaded = payloads
                .get(&m.item_id)
                .ok_or_else(|| format!("external item '{}' not found", m.item_id))?;
            let (raw_payload, rsc8_v, _) = strip_rsc8_if_present(&loaded.raw_bytes);
            let archive = open_nested_chain(game_dir, &m.target_archive_path, keys)?;
            let h64 = u64::from_str_radix(
                m.target_name64_hex
                    .trim_start_matches("0x")
                    .trim_start_matches("0X"),
                16,
            )
            .map_err(|e| format!("invalid target hash64: {e}"))?;
            let entry = archive
                .entries()
                .iter()
                .find(|e| e.name64 == h64 && e.location.type_id == m.target_type_id)
                .or_else(|| archive.find_entry_by_name64(h64))
                .ok_or_else(|| {
                    format!(
                        "target '{}' not found in '{}'",
                        m.target_entry_path, m.target_archive_path
                    )
                })?;
            let orig = archive.read_entry(entry, keys).map_err(|e| e.to_string())?;
            let rel = format!("files/{idx}_0x{h64:016x}_t{}.bin", entry.location.type_id);
            fs::write(target_dir.join(&rel), raw_payload)
                .map_err(|e| format!("failed to write exported payload: {e}"))?;
            patches.push(ModPatch {
                path: format!("0x{h64:016x}"),
                display_path: Some(m.target_entry_path.clone()),
                archive: Some(m.target_archive_path.clone()),
                type_id: Some(entry.location.type_id),
                virtual_size: loaded.item.virtual_size.or(rsc8_v),
                base_sha256: Some(sha256_hex(&orig)),
                file: Some(rel),
                op: Vec::new(),
            });
        }
        let target_archive = mappings
            .first()
            .map(|m| m.target_archive_path.clone())
            .unwrap_or_default();
        let manifest = ModManifest {
            meta: ModMeta {
                name: name.to_string(),
                version: version.to_string(),
                description: description.to_string(),
                author: String::new(),
                target_archive,
                mode: Some("replace".into()),
            },
            patch: patches,
            addon: Vec::new(),
        };
        manifest
            .save(&target_dir.join("mod.toml"))
            .map_err(|e| e.to_string())?;

        let installed_mod = if install_into_manager {
            let mut mgr = ModManager::open(profile_dir).map_err(|e| e.to_string())?;
            Some(mgr.install_folder(&target_dir).map_err(|e| e.to_string())?)
        } else {
            None
        };

        return Ok(NativeReplaceResult {
            action: "export_mod".into(),
            applied_count: mappings.len(),
            auto_enabled_edit_mode: false,
            staged_changes: Vec::new(),
            exported_mod_dir: Some(target_dir.display().to_string()),
            installed_mod,
        });
    }

    Err(format!("Unsupported native replace action '{action}'"))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn create_native_addon_mod_core(
    profile_dir: &Path,
    source_path: &Path,
    mod_name: &str,
    version: &str,
    description: &str,
    mount_folder: &str,
    item_ids: &[String],
    keys: &dyn KeyProvider,
    names: &Mutex<NameRegistry>,
    plat: &PlatformProfile,
) -> Result<InstalledMod, String> {
    if item_ids.is_empty() {
        return Err("Select at least one file for the add-on mod.".into());
    }
    let (_kind, _items, payloads, _warnings) =
        scan_external_source(source_path, keys, names, plat, true)?;
    let mut addon_items = Vec::with_capacity(item_ids.len());
    for id in item_ids {
        let loaded = payloads
            .get(id)
            .ok_or_else(|| format!("external item '{id}' not found in source"))?;
        let (raw_payload, rsc8_v, _) = strip_rsc8_if_present(&loaded.raw_bytes);
        let file_name = Path::new(&loaded.item.display_name)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&loaded.item.display_name)
            .to_string();
        addon_items.push((
            file_name,
            raw_payload.to_vec(),
            Some(loaded.item.type_id),
            loaded.item.virtual_size.or(rsc8_v),
        ));
    }
    let mut mgr = ModManager::open(profile_dir).map_err(|e| e.to_string())?;
    mgr.create_addon_mod(
        mod_name,
        version,
        description,
        Some(mount_folder),
        &addon_items,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn inspect_external_native_source(
    state: State<'_, AppState>,
    profile_id: String,
    source_path: String,
) -> Result<ExternalSourceInspection, String> {
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let names = state.names_for(&prof, &pdir.join("names.json"));
    let plat = PlatformProfile::for_kind(prof.platform);
    inspect_external_native_source_core(
        &db_path,
        &PathBuf::from(source_path.trim()),
        keys.as_ref(),
        &names,
        &plat,
    )
}

#[tauri::command]
pub fn preview_external_native_studio(
    state: State<'_, AppState>,
    profile_id: String,
    source_path: String,
    item_id: String,
    lod_index: Option<u8>,
) -> Result<VehicleStudioPayload, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let names = state.names_for(&prof, &pdir.join("names.json"));
    let plat = PlatformProfile::for_kind(prof.platform);
    let bcpack_arc = state.bcpack_tables_for(&prof).map(|(_, t)| t);
    preview_external_native_studio_core(
        &prof.game_dir,
        &PathBuf::from(source_path.trim()),
        &item_id,
        lod_index.unwrap_or(0),
        keys.as_ref(),
        &names,
        &plat,
        bcpack_arc.as_deref(),
    )
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn apply_native_replace_pack(
    state: State<'_, AppState>,
    profile_id: String,
    source_path: String,
    mappings: Vec<NativeReplaceMapping>,
    action: String,
    mod_name: Option<String>,
    mod_version: Option<String>,
    mod_description: Option<String>,
    out_dir: Option<String>,
    install_into_manager: Option<bool>,
) -> Result<NativeReplaceResult, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let names = state.names_for(&prof, &pdir.join("names.json"));
    let plat = PlatformProfile::for_kind(prof.platform);
    apply_native_replace_pack_core(
        &prof.game_dir,
        &pdir,
        &PathBuf::from(source_path.trim()),
        &mappings,
        action.trim(),
        mod_name.as_deref(),
        mod_version.as_deref(),
        mod_description.as_deref(),
        out_dir.as_deref().map(Path::new),
        install_into_manager.unwrap_or(false),
        keys.as_ref(),
        &names,
        &plat,
    )
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn create_native_addon_mod(
    state: State<'_, AppState>,
    profile_id: String,
    source_path: String,
    mod_name: String,
    version: String,
    description: String,
    mount_folder: String,
    item_ids: Vec<String>,
) -> Result<InstalledMod, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let names = state.names_for(&prof, &pdir.join("names.json"));
    let plat = PlatformProfile::for_kind(prof.platform);
    create_native_addon_mod_core(
        &pdir,
        &PathBuf::from(source_path.trim()),
        &mod_name,
        &version,
        &description,
        &mount_folder,
        &item_ids,
        keys.as_ref(),
        &names,
        &plat,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::Arc;
    use tempfile::tempdir;
    use vicevi_assets::model::TextureSourceKind;
    use vicevi_fixtures::generate_synthetic_game_dir;
    use vicevi_index::{run_index, IndexConfig, IndexHandle, ProgressSink};
    use vicevi_mods::{DeployOptions, DeployTargetMode};
    use vicevi_rpf9::name64;

    struct NoopSink;
    impl ProgressSink for NoopSink {
        fn on_progress(&self, _p: &vicevi_index::IndexProgress) {}
    }

    async fn setup_fixture_env() -> (
        tempfile::TempDir,
        PathBuf,
        PathBuf,
        PathBuf,
        Arc<Mutex<NameRegistry>>,
        Arc<dyn KeyProvider>,
    ) {
        let tmp = tempdir().unwrap();
        let game_dir = tmp.path().join("game");
        let profile_dir = tmp.path().join("profile");
        let db_path = profile_dir.join("index.sqlite");
        fs::create_dir_all(&profile_dir).unwrap();
        generate_synthetic_game_dir(&game_dir).unwrap();

        let mut reg = NameRegistry::new();
        let dict_path = game_dir.join("vicevi_demo_names.txt");
        if dict_path.exists() {
            let _ = reg.import_dictionary_file(&dict_path);
        }
        let names = Arc::new(Mutex::new(reg));
        let exe_path = game_dir.join("game_scarlett_master.exe");
        let keys: Arc<dyn KeyProvider> = if exe_path.is_file() {
            let mat = vicevi_crypto::scan_pe64_key_material(&exe_path).unwrap();
            vicevi_crypto::MemoryKeyProvider::from_discovered("test-exe", mat).into_arc()
        } else {
            Arc::new(NoKeyProvider)
        };
        let plat = PlatformProfile::xbox_series();
        let handle = IndexHandle::new("test".into());
        run_index(
            game_dir.clone(),
            db_path.clone(),
            plat,
            Arc::clone(&keys),
            Arc::clone(&names),
            IndexConfig::default(),
            handle,
            Arc::new(NoopSink),
        )
        .await
        .unwrap();
        (tmp, game_dir, profile_dir, db_path, names, keys)
    }

    fn extract_rsc8_pair(
        game_dir: &Path,
        entry_stem: &str,
        type_id: u8,
        keys: &dyn KeyProvider,
    ) -> (Vec<u8>, u32) {
        let arch = Archive::open_file(&game_dir.join("vehicles.rpf"), keys).unwrap();
        let h = name64(entry_stem);
        let entry = arch
            .entries()
            .iter()
            .find(|e| e.name64 == h && e.location.type_id == type_id)
            .unwrap();
        let raw = arch.read_entry(entry, keys).unwrap();
        let vw = entry.location.virtual_word.unwrap();
        let pw = entry.location.physical_word.unwrap();
        let hdr = LooseResourceHeader::from_location_words(vw | 1, pw);
        let mut wrapped = Vec::with_capacity(16 + raw.len());
        wrapped.extend_from_slice(&hdr.to_bytes());
        wrapped.extend_from_slice(&raw);
        (wrapped, hdr.virtual_size())
    }

    #[tokio::test]
    async fn inspects_rpf_folder_zip_and_rsc8_loose_sources() {
        let (tmp, game_dir, _pdir, db_path, names, keys) = setup_fixture_env().await;
        let plat = PlatformProfile::xbox_series();

        let (hi_rsc8, hi_vsz) =
            extract_rsc8_pair(&game_dir, "vehicles/vice_gt_hi", 3, keys.as_ref());
        let (ztd_rsc8, _) = extract_rsc8_pair(&game_dir, "vehicles/vice_gt", 5, keys.as_ref());

        let pack_dir = tmp.path().join("ext_pack");
        fs::create_dir_all(&pack_dir).unwrap();
        fs::write(pack_dir.join("vice_gt_hi.zft"), &hi_rsc8).unwrap();
        fs::write(pack_dir.join("vice_gt.ztd"), &ztd_rsc8).unwrap();

        let folder_insp =
            inspect_external_native_source_core(&db_path, &pack_dir, keys.as_ref(), &names, &plat)
                .unwrap();
        assert_eq!(folder_insp.source_kind, "folder");
        assert!(folder_insp.is_vehicle_pack);
        assert!(folder_insp
            .suggested_targets
            .iter()
            .any(|t| t.stem.contains("vice_gt")));
        let hi_item = folder_insp
            .items
            .iter()
            .find(|i| i.display_name == "vice_gt_hi.zft")
            .unwrap();
        assert!(hi_item.has_rsc8);
        assert_eq!(hi_item.virtual_size, Some(hi_vsz));
        assert!(hi_item.previewable_3d);

        // Zip pack inspection
        let zip_path = tmp.path().join("ext_pack.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("vice_gt_hi.zft", zip::write::SimpleFileOptions::default())
                .unwrap();
            zw.write_all(&hi_rsc8).unwrap();
            zw.start_file("vice_gt.ztd", zip::write::SimpleFileOptions::default())
                .unwrap();
            zw.write_all(&ztd_rsc8).unwrap();
            zw.finish().unwrap();
        }
        let zip_insp =
            inspect_external_native_source_core(&db_path, &zip_path, keys.as_ref(), &names, &plat)
                .unwrap();
        assert_eq!(zip_insp.source_kind, "zip");
        assert!(zip_insp.is_vehicle_pack);
        assert_eq!(zip_insp.items.len(), 2);

        // External RPF inspection
        let rpf_insp = inspect_external_native_source_core(
            &db_path,
            &game_dir.join("vehicles.rpf"),
            keys.as_ref(),
            &names,
            &plat,
        )
        .unwrap();
        assert_eq!(rpf_insp.source_kind, "rpf");
        assert!(rpf_insp.items.iter().any(|i| i.ext == "zft"));
    }

    #[tokio::test]
    async fn external_3d_studio_preview_resolves_companion_ztd() {
        let (tmp, game_dir, _pdir, db_path, names, keys) = setup_fixture_env().await;
        let plat = PlatformProfile::xbox_series();

        let (hi_rsc8, _) = extract_rsc8_pair(&game_dir, "vehicles/vice_gt_hi", 3, keys.as_ref());
        let (ztd_rsc8, _) = extract_rsc8_pair(&game_dir, "vehicles/vice_gt", 5, keys.as_ref());
        let pack_dir = tmp.path().join("preview_pack");
        fs::create_dir_all(&pack_dir).unwrap();
        fs::write(pack_dir.join("vice_gt_hi.zft"), &hi_rsc8).unwrap();
        fs::write(pack_dir.join("vice_gt.ztd"), &ztd_rsc8).unwrap();

        let insp =
            inspect_external_native_source_core(&db_path, &pack_dir, keys.as_ref(), &names, &plat)
                .unwrap();
        let hi_item = insp
            .items
            .iter()
            .find(|i| i.display_name == "vice_gt_hi.zft")
            .unwrap();

        let studio = preview_external_native_studio_core(
            &game_dir,
            &pack_dir,
            &hi_item.id,
            0,
            keys.as_ref(),
            &names,
            &plat,
            None,
        )
        .unwrap();
        assert!(studio.summary.triangle_count > 0);
        assert!(studio.summary.bone_count >= 11);
        assert!(studio.glb_base64.starts_with("Z2xURg")); // "glTF"
        assert!(studio
            .materials
            .iter()
            .any(|m| m.diffuse_source == TextureSourceKind::CompanionZtd));
        assert!(studio.liveries.len() >= 2);
    }

    #[tokio::test]
    async fn native_replace_stages_with_virtual_size_and_supports_3d_diff() {
        let (tmp, game_dir, pdir, db_path, names, keys) = setup_fixture_env().await;
        let plat = PlatformProfile::xbox_series();

        let (hi_rsc8, hi_vsz) =
            extract_rsc8_pair(&game_dir, "vehicles/vice_gt_hi", 3, keys.as_ref());
        let pack_dir = tmp.path().join("repl_pack");
        fs::create_dir_all(&pack_dir).unwrap();
        fs::write(pack_dir.join("vice_gt_hi.zft"), &hi_rsc8).unwrap();

        let insp =
            inspect_external_native_source_core(&db_path, &pack_dir, keys.as_ref(), &names, &plat)
                .unwrap();
        let hi_item = insp
            .items
            .iter()
            .find(|i| i.display_name == "vice_gt_hi.zft")
            .unwrap();
        let base_target = insp
            .suggested_targets
            .iter()
            .find(|t| t.stem == "vice_gt")
            .unwrap();

        let mapping = NativeReplaceMapping {
            item_id: hi_item.id.clone(),
            target_archive_path: base_target.archive_path.clone(),
            target_entry_path: base_target.entry_path.clone(),
            target_name64_hex: base_target.entry_name64_hex.clone(),
            target_type_id: base_target.type_id,
        };
        let res = apply_native_replace_pack_core(
            &game_dir,
            &pdir,
            &pack_dir,
            &[mapping],
            "stage",
            None,
            None,
            None,
            None,
            false,
            keys.as_ref(),
            &names,
            &plat,
        )
        .unwrap();
        assert_eq!(res.applied_count, 1);
        assert!(res.auto_enabled_edit_mode);
        assert_eq!(res.staged_changes[0].virtual_size, Some(hi_vsz));

        // Decode vanilla vs staged to verify 3D diff works cleanly across mismatched virtual_size.
        let arch = Archive::open_file(&game_dir.join("vehicles.rpf"), keys.as_ref()).unwrap();
        let orig_entry = arch
            .entries()
            .iter()
            .find(|e| e.name64 == name64("vehicles/vice_gt") && e.location.type_id == 3)
            .unwrap();
        let orig_bytes = arch.read_entry(orig_entry, keys.as_ref()).unwrap();
        let orig_v = (orig_entry.location.virtual_word.unwrap() & 0x7FFF_FFF0) as usize;
        let orig_frag = decode_fragment(&orig_bytes, orig_v).unwrap();

        let staged_bytes = fs::read(&res.staged_changes[0].staged_file).unwrap();
        let staged_frag = decode_fragment(&staged_bytes, hi_vsz as usize).unwrap();
        let orig_tris: usize = orig_frag
            .drawables
            .iter()
            .flat_map(|d| &d.geometries)
            .map(|g| g.indices.len() / 3)
            .sum();
        let staged_tris: usize = staged_frag
            .drawables
            .iter()
            .flat_map(|d| &d.geometries)
            .map(|g| g.indices.len() / 3)
            .sum();
        assert!(staged_tris >= orig_tris);
    }

    #[tokio::test]
    async fn addon_creation_and_loose_deploy_roundtrip() {
        let (tmp, game_dir, pdir, db_path, names, keys) = setup_fixture_env().await;
        let plat = PlatformProfile::xbox_series();

        let (hi_rsc8, hi_vsz) =
            extract_rsc8_pair(&game_dir, "vehicles/vice_gt_hi", 3, keys.as_ref());
        let pack_dir = tmp.path().join("addon_pack");
        fs::create_dir_all(&pack_dir).unwrap();
        fs::write(pack_dir.join("custom_bmw.zft"), &hi_rsc8).unwrap();

        let insp =
            inspect_external_native_source_core(&db_path, &pack_dir, keys.as_ref(), &names, &plat)
                .unwrap();
        let item_ids: Vec<String> = insp.items.iter().map(|i| i.id.clone()).collect();
        let installed = create_native_addon_mod_core(
            &pdir,
            &pack_dir,
            "BMW Addon",
            "1.0.0",
            "Loose add-on test",
            "vehicles",
            &item_ids,
            keys.as_ref(),
            &names,
            &plat,
        )
        .unwrap();
        assert_eq!(installed.mode.as_deref(), Some("addon"));
        assert_eq!(installed.addon_count, 1);

        let mut mgr = ModManager::open(&pdir).unwrap();
        let vise_out = tmp.path().join("vise_out");
        let vise_rec = mgr
            .deploy_with_options(
                &game_dir,
                &vise_out,
                keys.as_ref(),
                &DeployOptions {
                    deploy_mode: DeployTargetMode::ViseLoose,
                    ..Default::default()
                },
            )
            .unwrap();
        let deployed_zft = fs::read(vise_out.join("mods/stream/custom_bmw.zft")).unwrap();
        assert_eq!(
            LooseResourceHeader::parse(&deployed_zft)
                .unwrap()
                .virtual_size(),
            hi_vsz
        );
        assert!(mgr.rollback(&vise_rec.id).unwrap());
        assert!(!vise_out.join("mods/stream/custom_bmw.zft").exists());

        let or_out = tmp.path().join("or_out");
        let or_rec = mgr
            .deploy_with_options(
                &game_dir,
                &or_out,
                keys.as_ref(),
                &DeployOptions {
                    deploy_mode: DeployTargetMode::OpenRageLoose,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(or_out.join("mods/bmw-addon/mod.json").is_file());
        assert!(or_out
            .join("mods/bmw-addon/data/vehicles/custom_bmw.zft")
            .is_file());
        assert!(mgr.rollback(&or_rec.id).unwrap());
        assert!(!or_out.join("mods/bmw-addon").exists());
    }
}
