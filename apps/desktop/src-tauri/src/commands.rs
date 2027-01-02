use crate::state::{AppState, KeySourceStatus};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use vicevi_assets::audio::AwcContainer;
use vicevi_assets::metadata::gxt::TextTable;
use vicevi_assets::metadata::psin::{PsinContainer, PsinResolutionStats};
use vicevi_assets::metadata::rbf0::{rbf0_to_xml, xml_to_rbf0};
use vicevi_assets::model::{
    build_vehicle_studio_glb, collision_to_glb, decode_collision, decode_drawable_or_dict,
    decode_fragment, CollisionOverlayData, DecodedDrawable, StudioBuildParams, StudioRimInfo,
    TextureCatalog, TtpfCatalogSource, VehicleExportOptions, VehicleStudioPayload,
};
use vicevi_assets::raw::inspect_raw;
use vicevi_assets::research::{inspect_research, ResearchReport};
use vicevi_assets::texture::codec::{
    decode_png_rgba, dxgi_format_name, encode_png_rgba, resize_rgba_bilinear,
};
use vicevi_assets::texture::ttpf::{BcPackTables, TtpfStore, TtpfTextureReplacement};
use vicevi_assets::texture::ztd::{ZtdDictionary, ZtdTextureReplacement};
use vicevi_assets::{
    base64_encode, classify_asset, AssetKind, AssetPreview, PreviewPayload, SpecCoverage,
    TexturePreviewItem,
};
use vicevi_crypto::{PlatformKind, PlatformProfile};
use vicevi_fixtures::generate_synthetic_game_dir;
use vicevi_index::{
    auto_detect_installations, harvest_psin_hashes_local, run_harvest, run_index,
    search_entries as run_search, ArchiveRow, DetectedInstallation, EntryListPage, EntryRow,
    EntrySortField, HarvestConfig, HarvestHandle, HarvestProgress, HarvestProgressSink,
    IndexConfig, IndexDb, IndexHandle, IndexProgress, ProfileStoreData, ProfileValidation,
    ProgressSink, SearchQuery, SearchResultPage, SortDir, LOOSE_FILES_ARCHIVE,
};
use vicevi_mods::{
    apply_patch, parse_archive_chain, sha256_hex, ApplyPresetResult, ChangeSetState, DeployOptions,
    DeployPreflight, DeployReceipt, DeployTargetMode, EditWorkspace, InstalledMod, ModManager,
    ModManifest, ModMeta, ModPatch, ModPreset, PatchOp, PresetStore, StagedChange,
};
use vicevi_rpf9::{
    check_edits, name64, verify_archive, Archive, LooseResourceHeader, RawColumnSample,
    SectionBChunkSummary, VerifyReport,
};

const DEV_SANDBOX_PROFILE_NAME: &str = "Dev Sandbox (RPF9)";
const SANDBOX_MARKER_FILE: &str = ".vicevi-sandbox";
const MAX_INDEX_NESTED_DEPTH: usize = 16;
const MAX_LIST_ENTRIES_LIMIT: usize = 5_000;
const MAX_STAGED_TEXT_BYTES: usize = 16 * 1024 * 1024;
const MAX_TEXTURE_REPLACE_BYTES: u64 = 128 * 1024 * 1024;
pub(crate) const MAX_BINARY_REPLACE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_UPDATE_RESPONSE_BYTES: usize = 256 * 1024;
const MAX_UPDATE_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024;
const MAX_THUMB_CACHE_BYTES: u64 = 64 * 1024 * 1024;
const THUMB_CACHE_EVICT_TARGET: u64 = 48 * 1024 * 1024;
const MAX_TTPF_AUTO_THUMB_BYTES: u64 = 32 * 1024 * 1024;
const THUMB_DIM: u32 = 128;

fn write_sandbox_marker(dir: &std::path::Path) -> Result<(), String> {
    std::fs::write(dir.join(SANDBOX_MARKER_FILE), b"vicevi-dev-sandbox\n")
        .map_err(|e| format!("failed to write sandbox marker: {e}"))
}

fn safe_reset_sandbox_dir(
    dir: &std::path::Path,
    default_sandbox_dir: &std::path::Path,
) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    let has_marker = dir.join(SANDBOX_MARKER_FILE).is_file();
    let is_default_sandbox = dir.canonicalize().ok() == default_sandbox_dir.canonicalize().ok()
        || dir == default_sandbox_dir;
    if !has_marker && !is_default_sandbox {
        return Err(format!(
            "Refusing to reset '{}' because it is not marked as a ViceVI dev sandbox (missing {SANDBOX_MARKER_FILE}).",
            dir.display()
        ));
    }
    std::fs::remove_dir_all(dir).map_err(|e| format!("failed to reset sandbox directory: {e}"))
}

struct TauriProgressSink {
    app: AppHandle,
}

impl ProgressSink for TauriProgressSink {
    fn on_progress(&self, progress: &IndexProgress) {
        let _ = self.app.emit("vicevi://index-progress", progress);
    }
}

fn seed_dev_sandbox_mods(profile_dir: &std::path::Path) -> Result<(), String> {
    let mut mgr = ModManager::open(profile_dir).map_err(|e| e.to_string())?;
    if !mgr.list_mods().is_empty() {
        return Ok(());
    }
    let seed_root = profile_dir.join("mods").join("_seed");
    let _ = std::fs::remove_dir_all(&seed_root);

    let mod1_dir = seed_root.join("mass_tune");
    ModManifest {
        meta: ModMeta {
            name: "Dev Handling Mass Tune".into(),
            version: "1.0.0".into(),
            description: "Reduces synthetic demo vehicle mass (1450 -> 1180) via structural XML patch".into(),
            author: "ViceVI Dev Sandbox".into(),
            target_archive: "common.rpf".into(),
            mode: Some("replace".into()),
        },
        patch: vec![ModPatch {
            path: "data/handling.meta".into(),
            display_path: None,
            archive: None,
            type_id: None,
            virtual_size: None,
            base_sha256: None,
            file: None,
            op: vec![PatchOp::Xml {
                path: "CHandlingDataMgr/HandlingData/Item/fMass".into(),
                attr: Some("value".into()),
                value: "1180.000000".into(),
                expect: Some("1450.000000".into()),
            }],
        }],
        addon: Vec::new(),
    }
    .save(&mod1_dir.join("mod.toml"))
    .map_err(|e| e.to_string())?;

    let mod2_dir = seed_root.join("speed_and_text");
    ModManifest {
        meta: ModMeta {
            name: "Dev Speed & Text Pack".into(),
            version: "1.0.0".into(),
            description: "Boosts top speed (auto-merges with Mass Tune on handling.meta) and updates GXT welcome text".into(),
            author: "ViceVI Dev Sandbox".into(),
            target_archive: "common.rpf".into(),
            mode: Some("replace".into()),
        },
        patch: vec![
            ModPatch {
                path: "data/handling.meta".into(),
                display_path: None,
                archive: Some("common.rpf".into()),
                type_id: None,
                virtual_size: None,
                base_sha256: None,
                file: None,
                op: vec![PatchOp::Xml {
                    path: "CHandlingDataMgr/HandlingData/Item/fInitialDriveMaxFlatVel".into(),
                    attr: Some("value".into()),
                    value: "225.000000".into(),
                    expect: Some("155.000000".into()),
                }],
            },
            ModPatch {
                path: "lang/american_demo".into(),
                display_path: None,
                archive: Some("data.rpf".into()),
                type_id: Some(111),
                virtual_size: None,
                base_sha256: None,
                file: None,
                op: vec![PatchOp::Gxt {
                    key: "HELLO_MSG".into(),
                    value: "Welcome to ViceVI Dev Sandbox!".into(),
                    expect: Some("Welcome to ViceVI!".into()),
                }],
            },
        ],
        addon: Vec::new(),
    }
    .save(&mod2_dir.join("mod.toml"))
    .map_err(|e| e.to_string())?;

    let install_res = mgr
        .install_folder(&mod1_dir)
        .and_then(|_| mgr.install_folder(&mod2_dir));
    let _ = std::fs::remove_dir_all(&seed_root);
    install_res.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn detect_installations() -> Vec<DetectedInstallation> {
    auto_detect_installations()
}

#[tauri::command]
pub fn get_profiles(state: State<'_, AppState>) -> Result<ProfileStoreData, String> {
    let store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
    Ok(store.data.clone())
}

#[tauri::command]
pub fn create_demo_profile(
    state: State<'_, AppState>,
    name: String,
    target_dir: String,
) -> Result<vicevi_index::GameProfile, String> {
    let dir = if target_dir.trim().is_empty() {
        let store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
        store.root_dir().join("dev-sandbox")
    } else {
        PathBuf::from(target_dir.trim())
    };
    generate_synthetic_game_dir(&dir).map_err(|e| e.to_string())?;
    write_sandbox_marker(&dir)?;
    let mut store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
    let prof = store
        .add_profile(name, dir, Some(PlatformKind::SyntheticDemo))
        .map_err(|e| e.to_string())?;
    Ok(prof)
}

#[tauri::command]
pub async fn launch_dev_sandbox(
    app: AppHandle,
    state: State<'_, AppState>,
    target_dir: Option<String>,
    reset: Option<bool>,
) -> Result<vicevi_index::GameProfile, String> {
    let do_reset = reset.unwrap_or(false);
    let (dir, default_sandbox_dir, existing_id) = {
        let store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
        let default_dir = store.root_dir().join("dev-sandbox");
        let resolved_dir = match target_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(s) => PathBuf::from(s),
            None => default_dir.clone(),
        };
        let existing = store
            .data
            .profiles
            .iter()
            .find(|p| {
                p.name == DEV_SANDBOX_PROFILE_NAME
                    || (p.platform == PlatformKind::SyntheticDemo && p.game_dir == resolved_dir)
            })
            .map(|p| p.id.clone());
        (resolved_dir, default_dir, existing)
    };

    let needs_gen = do_reset
        || !dir.join("common.rpf").exists()
        || !dir.join("game_scarlett_master.exe").exists();

    if needs_gen {
        if do_reset && dir.exists() {
            safe_reset_sandbox_dir(&dir, &default_sandbox_dir)?;
        }
        generate_synthetic_game_dir(&dir).map_err(|e| e.to_string())?;
        write_sandbox_marker(&dir)?;
    }

    let (prof, pdir, db_path) = {
        let mut store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
        let p = if let Some(ref id) = existing_id {
            if let Some(p_mut) = store.find_mut(id) {
                p_mut.game_dir = dir.clone();
                p_mut.platform = PlatformKind::SyntheticDemo;
                p_mut.exe_path = Some(dir.join("game_scarlett_master.exe"));
                p_mut.last_opened_at = jiff::Timestamp::now();
            }
            store.set_active(id).map_err(|e| e.to_string())?
        } else {
            store
                .add_profile(
                    DEV_SANDBOX_PROFILE_NAME.into(),
                    dir.clone(),
                    Some(PlatformKind::SyntheticDemo),
                )
                .map_err(|e| e.to_string())?
        };
        let pdir = store.profile_dir(&p.id);
        let db_path = store.profile_db_path(&p.id);
        (p, pdir, db_path)
    };

    if needs_gen {
        if let Ok(mut kc) = state.key_cache.lock() {
            kc.remove(&prof.id);
        }
        if let Ok(mut nc) = state.names_cache.lock() {
            nc.remove(&prof.id);
        }
    }

    if do_reset {
        let _ = std::fs::remove_dir_all(pdir.join("mods"));
    }
    seed_dev_sandbox_mods(&pdir)?;

    let keys = state.keys_for(&prof);
    let names = state.names_for(&prof, &pdir.join("names.json"));
    let handle = IndexHandle::new(prof.id.clone());
    if let Ok(mut map) = state.index_handles.lock() {
        map.insert(prof.id.clone(), handle.clone());
    }
    let sink = Arc::new(TauriProgressSink { app });
    run_index(
        prof.game_dir.clone(),
        db_path,
        PlatformProfile::for_kind(prof.platform),
        keys,
        names,
        IndexConfig {
            full_reindex: true,
            max_nested_depth: 8,
            ..Default::default()
        },
        handle,
        sink,
    )
    .await
    .map_err(|e| e.to_string())?;

    let updated = {
        let mut store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
        if let Some(p_mut) = store.find_mut(&prof.id) {
            p_mut.last_indexed_at = Some(jiff::Timestamp::now());
        }
        let cloned = store
            .find(&prof.id)
            .cloned()
            .ok_or_else(|| "dev sandbox profile vanished".to_string())?;
        store.save().map_err(|e| e.to_string())?;
        cloned
    };

    Ok(updated)
}

#[tauri::command]
pub fn add_profile(
    state: State<'_, AppState>,
    name: String,
    game_dir: String,
    platform: Option<PlatformKind>,
) -> Result<vicevi_index::GameProfile, String> {
    let mut store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
    store
        .add_profile(name, PathBuf::from(game_dir), platform)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_active_profile(
    state: State<'_, AppState>,
    id_or_name: String,
) -> Result<vicevi_index::GameProfile, String> {
    let mut store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
    store.set_active(&id_or_name).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn validate_profile(
    state: State<'_, AppState>,
    id_or_name: String,
) -> Result<ProfileValidation, String> {
    let store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
    let prof = store
        .find(&id_or_name)
        .ok_or_else(|| format!("profile '{id_or_name}' not found"))?;
    Ok(store.validate(prof))
}

#[tauri::command]
pub fn relink_profile(
    state: State<'_, AppState>,
    id_or_name: String,
    new_dir: String,
) -> Result<vicevi_index::GameProfile, String> {
    let mut store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
    let updated = store
        .relink_profile(&id_or_name, PathBuf::from(new_dir))
        .map_err(|e| e.to_string())?;
    if let Ok(mut kc) = state.key_cache.lock() {
        kc.remove(&updated.id);
    }
    if let Ok(mut nc) = state.names_cache.lock() {
        nc.remove(&updated.id);
    }
    Ok(updated)
}

#[tauri::command]
pub async fn start_index(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    full_reindex: bool,
    max_nested_depth: usize,
) -> Result<IndexProgress, String> {
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let names = state.names_for(&prof, &pdir.join("names.json"));
    let handle = IndexHandle::new(prof.id.clone());
    if let Ok(mut map) = state.index_handles.lock() {
        map.insert(prof.id.clone(), handle.clone());
    }
    let sink = Arc::new(TauriProgressSink { app });
    let prog = run_index(
        prof.game_dir.clone(),
        db_path,
        PlatformProfile::for_kind(prof.platform),
        keys,
        names,
        IndexConfig {
            full_reindex,
            max_nested_depth: max_nested_depth.clamp(1, MAX_INDEX_NESTED_DEPTH),
            ..Default::default()
        },
        handle,
        sink,
    )
    .await
    .map_err(|e| e.to_string())?;
    if let Ok(mut store) = state.profiles.lock() {
        if let Some(p) = store.find_mut(&prof.id) {
            p.last_indexed_at = Some(jiff::Timestamp::now());
        }
        let _ = store.save();
    }
    Ok(prog)
}

#[tauri::command]
pub fn pause_index(state: State<'_, AppState>, profile_id: String) -> Result<(), String> {
    if let Ok(map) = state.index_handles.lock() {
        if let Some(h) = map.get(&profile_id) {
            h.pause();
        }
    }
    Ok(())
}

#[tauri::command]
pub fn resume_index(state: State<'_, AppState>, profile_id: String) -> Result<(), String> {
    if let Ok(map) = state.index_handles.lock() {
        if let Some(h) = map.get(&profile_id) {
            h.resume();
        }
    }
    Ok(())
}

#[tauri::command]
pub fn cancel_index(state: State<'_, AppState>, profile_id: String) -> Result<(), String> {
    if let Ok(map) = state.index_handles.lock() {
        if let Some(h) = map.get(&profile_id) {
            h.cancel();
        }
    }
    Ok(())
}

#[tauri::command]
pub fn get_index_status(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<IndexProgress, String> {
    if let Ok(map) = state.index_handles.lock() {
        if let Some(h) = map.get(&profile_id) {
            return Ok(h.status());
        }
    }
    Ok(IndexHandle::new(profile_id).status())
}

#[tauri::command]
pub fn list_archives(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<Vec<ArchiveRow>, String> {
    let (_, _, db_path) = state.profile(&profile_id)?;
    let db = IndexDb::open(&db_path).map_err(|e| e.to_string())?;
    db.list_archives().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_archive_entries(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    limit: usize,
    offset: usize,
) -> Result<Vec<EntryRow>, String> {
    let (_, _, db_path) = state.profile(&profile_id)?;
    let db = IndexDb::open(&db_path).map_err(|e| e.to_string())?;
    db.list_entries_in_archive(
        &archive_virtual_path,
        limit.min(MAX_LIST_ENTRIES_LIMIT),
        offset,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_archive_entries_paged(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    limit: usize,
    offset: usize,
    sort_by: Option<EntrySortField>,
    sort_dir: Option<SortDir>,
) -> Result<EntryListPage, String> {
    let (_, _, db_path) = state.profile(&profile_id)?;
    let db = IndexDb::open(&db_path).map_err(|e| e.to_string())?;
    db.list_entries_in_archive_paged(
        &archive_virtual_path,
        limit.min(MAX_LIST_ENTRIES_LIMIT),
        offset,
        sort_by.unwrap_or_default(),
        sort_dir.unwrap_or_default(),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn search_entries(
    state: State<'_, AppState>,
    profile_id: String,
    query: SearchQuery,
) -> Result<SearchResultPage, String> {
    let (_, _, db_path) = state.profile(&profile_id)?;
    let db = IndexDb::open(&db_path).map_err(|e| e.to_string())?;
    run_search(&db, &query).map_err(|e| e.to_string())
}

fn ttpf_staged_key(archive_rel_path: &str) -> (u64, u8) {
    (name64(archive_rel_path), 0xFF)
}

pub(crate) fn load_staged_payload_with_meta(
    pdir: &std::path::Path,
    archive_virtual_path: &str,
    entry_name64: u64,
    type_id: u8,
) -> Option<(Vec<u8>, Option<u32>)> {
    let ws = EditWorkspace::open(pdir).ok()?;
    let id = format!("0x{entry_name64:016x}_t{type_id}");
    let ch = ws
        .state
        .changes
        .iter()
        .find(|c| c.archive_rel_path == archive_virtual_path && c.id == id)?;
    let bytes = std::fs::read(&ch.staged_file).ok()?;
    Some((bytes, ch.virtual_size))
}

fn load_staged_payload(
    pdir: &std::path::Path,
    archive_virtual_path: &str,
    entry_name64: u64,
    type_id: u8,
) -> Option<Vec<u8>> {
    load_staged_payload_with_meta(pdir, archive_virtual_path, entry_name64, type_id).map(|(b, _)| b)
}

fn load_staged_ttpf_payload(pdir: &std::path::Path, archive_virtual_path: &str) -> Option<Vec<u8>> {
    let (h64, tid) = ttpf_staged_key(archive_virtual_path);
    load_staged_payload(pdir, archive_virtual_path, h64, tid)
        .or_else(|| load_staged_payload(pdir, archive_virtual_path, 0, 0))
}

fn resolve_outer_archive_rel_path(vpath: &str) -> String {
    let base = vpath.split("::").next().unwrap_or(vpath);
    let mut parts = Vec::new();
    for seg in base.split(['/', '\\']) {
        if seg.is_empty() {
            continue;
        }
        parts.push(seg);
        let lower = seg.to_ascii_lowercase();
        if lower.ends_with(".rpf") || lower.ends_with(".ttpf") {
            break;
        }
    }
    if parts.is_empty() {
        base.to_string()
    } else {
        parts.join("/")
    }
}

fn resolve_loose_disk_path(
    db_path: &std::path::Path,
    game_dir: &std::path::Path,
    entry_name64_hex: &str,
    fallback_rel_path: Option<&str>,
) -> Result<(String, PathBuf), String> {
    let db_rel = IndexDb::open(db_path)
        .ok()
        .and_then(|db| {
            db.find_entry_by_archive_and_hash(LOOSE_FILES_ARCHIVE, entry_name64_hex, None)
                .ok()
                .flatten()
        })
        .map(|row| row.display_name);
    let rel_str = db_rel
        .or_else(|| {
            fallback_rel_path
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .ok_or_else(|| format!("loose file {entry_name64_hex} not found in index"))?;
    let segs = safe_virtual_rel_path(&rel_str)?;
    let normalized = segs.join("/");
    let mut disk_path = game_dir.to_path_buf();
    for seg in segs {
        disk_path.push(seg);
    }
    let contained = ensure_within_dir(game_dir, &disk_path)?;
    Ok((normalized, contained))
}

fn read_bounded_slice_at(
    path: &std::path::Path,
    offset: u64,
    max_len: usize,
) -> Result<(Vec<u8>, u64), String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let total = f.metadata().map_err(|e| e.to_string())?.len();
    if offset >= total {
        return Ok((Vec::new(), total));
    }
    f.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
    let to_read = (total - offset).min(max_len as u64) as usize;
    let mut buf = vec![0u8; to_read];
    let n = f.read(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(n);
    Ok((buf, total))
}

#[allow(clippy::too_many_arguments)]
fn resolve_psin_with_auto_harvest(
    state: &AppState,
    prof: &vicevi_index::GameProfile,
    pdir: &std::path::Path,
    db_path: &std::path::Path,
    keys: &dyn vicevi_crypto::KeyProvider,
    names: &std::sync::Mutex<vicevi_names::NameRegistry>,
    current_archive: Option<&str>,
    psin: &PsinContainer,
) -> (String, PsinResolutionStats) {
    let (h64_all, hj_all) = psin.collect_hashes();
    let (unres64, unres_j) = {
        let guard = names.lock().unwrap_or_else(|e| e.into_inner());
        let u64s: std::collections::HashSet<u64> = h64_all
            .iter()
            .copied()
            .filter(|h| !guard.has_resolved_name64(*h))
            .collect();
        let ujs: std::collections::HashSet<u32> = hj_all
            .iter()
            .copied()
            .filter(|h| !guard.has_resolved_joaat(*h))
            .collect();
        (u64s, ujs)
    };

    let (need64, need_j) = {
        let mut cache = state
            .psin_auto_harvested
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let entry = cache.entry(prof.id.clone()).or_default();
        let n64: std::collections::HashSet<u64> =
            unres64.into_iter().filter(|h| entry.0.insert(*h)).collect();
        let nj: std::collections::HashSet<u32> =
            unres_j.into_iter().filter(|h| entry.1.insert(*h)).collect();
        (n64, nj)
    };

    let auto_harvested_now = if !need64.is_empty() || !need_j.is_empty() {
        let mut guard = names.lock().unwrap_or_else(|e| e.into_inner());
        let gained = harvest_psin_hashes_local(
            prof,
            db_path,
            &mut guard,
            keys,
            current_archive,
            &need64,
            &need_j,
        );
        if gained > 0 {
            let _ = guard.save_json(&pdir.join("names.json"));
        }
        gained
    } else {
        0
    };

    let guard = names.lock().unwrap_or_else(|e| e.into_inner());
    let mut stats = psin.resolution_stats(Some(&guard));
    stats.auto_harvested_now = auto_harvested_now;
    let xml = psin.to_xml(Some(&guard));
    (xml, stats)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn preview_entry(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
    hex_offset: u64,
    bypass_staged: Option<bool>,
    texture_offset: Option<usize>,
    texture_limit: Option<usize>,
    lod_index: Option<u8>,
) -> Result<AssetPreview, String> {
    let bypass_staged = bypass_staged.unwrap_or(false);
    let tex_offset = texture_offset.unwrap_or(0);
    let tex_limit = texture_limit.unwrap_or(64).clamp(1, 256);
    let requested_lod = lod_index.unwrap_or(0);
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let names = state.names_for(&prof, &pdir.join("names.json"));
    let plat = PlatformProfile::for_kind(prof.platform);

    // Handle loose non-archive files on disk (`@loose`).
    if archive_virtual_path == LOOSE_FILES_ARCHIVE {
        let (rel_path, disk_path) =
            resolve_loose_disk_path(&db_path, &prof.game_dir, &entry_name64_hex, None)?;
        let h64 = name64(&rel_path);
        let ext = std::path::Path::new(&rel_path)
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase());
        let staged_opt = if !bypass_staged {
            load_staged_payload(&pdir, LOOSE_FILES_ARCHIVE, h64, 0xFF)
        } else {
            None
        };
        let (head, total_size) = if let Some(ref sb) = staged_opt {
            (sb[..sb.len().min(32)].to_vec(), sb.len() as u64)
        } else {
            read_bounded_slice_at(&disk_path, 0, 32)?
        };
        let (kind, coverage) = classify_asset(0xFF, ext.as_deref(), Some(&head));

        let can_read_full = match kind {
            AssetKind::XmlText
            | AssetKind::MetadataRbf0
            | AssetKind::TextTable
            | AssetKind::MetadataPsin => total_size <= MAX_STAGED_TEXT_BYTES as u64,
            AssetKind::AudioAwc => total_size <= MAX_BINARY_REPLACE_BYTES,
            _ => false,
        };
        if !can_read_full {
            let info = if let Some(ref sb) = staged_opt {
                inspect_raw(
                    sb,
                    total_size,
                    hex_offset,
                    512,
                    "Unverified or oversized loose file — read-only raw/hex inspector",
                )
            } else {
                // O(1) RAM hex preview: read bounded entropy head + requested hex window only.
                let (head_for_entropy, _) = read_bounded_slice_at(&disk_path, 0, 64 * 1024)?;
                let mut info = inspect_raw(
                    &head_for_entropy,
                    total_size,
                    0,
                    512,
                    "Unverified or oversized loose file — read-only raw/hex inspector",
                );
                if hex_offset > 0 {
                    let (window, _) = read_bounded_slice_at(&disk_path, hex_offset, 512)?;
                    info.page_offset = hex_offset;
                    info.page_len = window.len();
                    info.hex_lines = vicevi_assets::raw::format_hex_lines(&window, hex_offset);
                }
                info
            };
            return Ok(AssetPreview {
                kind,
                coverage: SpecCoverage::UnverifiedRaw,
                editable: false,
                summary: format!(
                    "Loose binary ({total_size} bytes, entropy {:.2} bits/B)",
                    info.entropy_bits_per_byte
                ),
                warnings: Some(vec![info.reason.clone()]),
                payload: PreviewPayload::Raw { info },
            });
        }

        let data = if let Some(sb) = staged_opt {
            sb
        } else {
            std::fs::read(&disk_path).map_err(|e| e.to_string())?
        };
        return match kind {
            AssetKind::XmlText => {
                let text = String::from_utf8_lossy(&data).to_string();
                let lc = text.lines().count();
                let lang = if ext.as_deref() == Some("json") || text.trim_start().starts_with('{') {
                    "json"
                } else if matches!(ext.as_deref(), Some("xml") | Some("meta"))
                    || text.trim_start().starts_with('<')
                {
                    "xml"
                } else {
                    "text"
                };
                Ok(AssetPreview {
                    kind,
                    coverage,
                    editable: true,
                    summary: format!("Loose UTF-8 {lang} ({lc} lines)"),
                    warnings: None,
                    payload: PreviewPayload::Text {
                        language: lang.into(),
                        content: text,
                        line_count: lc,
                        psin_stats: None,
                    },
                })
            }
            AssetKind::MetadataRbf0 => match rbf0_to_xml(&data) {
                Ok(xml) => {
                    let lc = xml.lines().count();
                    Ok(AssetPreview {
                        kind,
                        coverage: SpecCoverage::Verified,
                        editable: true,
                        summary: format!("Loose RBF0 binary XML ({lc} lines)"),
                        warnings: None,
                        payload: PreviewPayload::Text {
                            language: "xml".into(),
                            content: xml,
                            line_count: lc,
                            psin_stats: None,
                        },
                    })
                }
                Err(e) => Ok(raw_fallback(&data, total_size, hex_offset, e.to_string())),
            },
            AssetKind::TextTable => match TextTable::parse(&data) {
                Ok(tbl) => Ok(AssetPreview {
                    kind,
                    coverage: SpecCoverage::Verified,
                    editable: true,
                    summary: format!("Loose 0DRP text table ({} entries)", tbl.entries.len()),
                    warnings: None,
                    payload: PreviewPayload::TextTable {
                        entries: tbl.entries,
                        groups: tbl.groups,
                        string_pages: tbl.string_pages,
                    },
                }),
                Err(e) => Ok(raw_fallback(&data, total_size, hex_offset, e.to_string())),
            },
            AssetKind::MetadataPsin if data.starts_with(b"PSIN") => {
                match PsinContainer::parse(&data) {
                    Ok(psin) => {
                        let (xml, psin_stats) = resolve_psin_with_auto_harvest(
                            &state,
                            &prof,
                            &pdir,
                            &db_path,
                            keys.as_ref(),
                            &names,
                            Some(LOOSE_FILES_ARCHIVE),
                            &psin,
                        );
                        let lc = xml.lines().count();
                        Ok(AssetPreview {
                            kind,
                            coverage: SpecCoverage::Partial,
                            editable: false,
                            summary: format!(
                                "Loose PSIN PSO v122 ({} nodes, {} structs)",
                                psin.nodes.len(),
                                psin.structs.len()
                            ),
                            warnings: Some(vec!["PSIN is read-only.".into()]),
                            payload: PreviewPayload::Text {
                                language: "xml".into(),
                                content: xml,
                                line_count: lc,
                                psin_stats: Some(psin_stats),
                            },
                        })
                    }
                    Err(e) => Ok(raw_fallback(&data, total_size, hex_offset, e.to_string())),
                }
            }
            AssetKind::AudioAwc => match AwcContainer::parse(data.clone()) {
                Ok(awc) => {
                    let streams = awc.summaries();
                    Ok(AssetPreview {
                        kind,
                        coverage: SpecCoverage::Verified,
                        editable: false,
                        summary: format!("Loose ADAT AWC bank ({} stream(s))", streams.len()),
                        warnings: None,
                        payload: PreviewPayload::Audio { streams },
                    })
                }
                Err(e) => Ok(raw_fallback(&data, total_size, hex_offset, e.to_string())),
            },
            _ => Ok(raw_fallback(
                &data,
                total_size,
                hex_offset,
                "Unverified loose file — read-only raw/hex inspector".into(),
            )),
        };
    }

    // Handle loose `.ttpf` stores directly (preferring staged sandbox rebuild unless bypassed).
    if archive_virtual_path.to_ascii_lowercase().ends_with(".ttpf") {
        let store = if !bypass_staged {
            if let Some(staged_bytes) = load_staged_ttpf_payload(&pdir, &archive_virtual_path) {
                TtpfStore::from_bytes(staged_bytes).map_err(|e| e.to_string())?
            } else {
                let segs = safe_virtual_rel_path(&archive_virtual_path)?;
                let mut ttpf_path = prof.game_dir.clone();
                for seg in segs {
                    ttpf_path.push(seg);
                }
                let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
                TtpfStore::open(&contained).map_err(|e| e.to_string())?
            }
        } else {
            let segs = safe_virtual_rel_path(&archive_virtual_path)?;
            let mut ttpf_path = prof.game_dir.clone();
            for seg in segs {
                ttpf_path.push(seg);
            }
            let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
            TtpfStore::open(&contained).map_err(|e| e.to_string())?
        };
        let bcpack = state.bcpack_tables_for(&prof);
        let bcpack_ref = bcpack.as_ref().map(|(_, t)| t.as_ref());
        let has_bcpack = store.has_bcpack_chunks();
        let bcpack_missing = has_bcpack && bcpack_ref.is_none();
        let texs = store.textures().map_err(|e| e.to_string())?;
        let total_textures = texs.len();
        let clamped_offset = tex_offset.min(total_textures);
        let editable_ttpf = !has_bcpack && store.file_len() <= TtpfStore::MAX_EDITABLE_TTPF_BYTES;
        let items: Vec<TexturePreviewItem> = texs
            .iter()
            .skip(clamped_offset)
            .take(tex_limit)
            .map(|t| {
                let (png_b64, note) = match store.decode_texture_rgba(t, bcpack_ref) {
                    Ok(rgba) => (
                        encode_png_rgba(&rgba, t.width, t.height)
                            .ok()
                            .map(|p| base64_encode(&p)),
                        None,
                    ),
                    Err(e) => (None, Some(e.to_string())),
                };
                TexturePreviewItem {
                    name: format!("0x{:016x}", t.hash),
                    hash_hex: format!("0x{:016x}", t.hash),
                    width: t.width,
                    height: t.height,
                    mips: t.mips,
                    dxgi: t.dxgi,
                    format_name: dxgi_format_name(t.dxgi).into(),
                    tile_mode: t.tile_mode,
                    png_base64: png_b64,
                    note,
                }
            })
            .collect();
        return Ok(AssetPreview {
            kind: AssetKind::TextureStore,
            coverage: SpecCoverage::Verified,
            editable: editable_ttpf,
            summary: format!("RDS5/ETPF store ({total_textures} texture(s))"),
            warnings: (!editable_ttpf).then(|| {
                vec!["Loose .ttpf store is BCPack-compressed or > 256 MiB (read-only).".into()]
            }),
            payload: PreviewPayload::Textures {
                textures: items,
                total_textures,
                offset: clamped_offset,
                bcpack_missing,
            },
        });
    }

    let hash64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;

    let archive = open_nested_chain(&prof.game_dir, &archive_virtual_path, keys.as_ref())?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == hash64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(hash64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found in {archive_virtual_path}"))?;

    let (data, staged_v_sz) = if !bypass_staged {
        if let Some((staged, sv)) = load_staged_payload_with_meta(
            &pdir,
            &archive_virtual_path,
            hash64,
            entry.location.type_id,
        ) {
            (staged, sv)
        } else {
            (
                archive
                    .read_entry(entry, keys.as_ref())
                    .map_err(|e| e.to_string())?,
                None,
            )
        }
    } else {
        (
            archive
                .read_entry(entry, keys.as_ref())
                .map_err(|e| e.to_string())?,
            None,
        )
    };
    let ext = plat.extension_for_type(entry.location.type_id);
    let (kind, coverage) = classify_asset(entry.location.type_id, ext, Some(&data));

    match kind {
        AssetKind::TextureDict => {
            let v_sz = staged_v_sz
                .map(|v| (v & 0x7FFF_FFF0) as usize)
                .unwrap_or_else(|| {
                    entry
                        .location
                        .virtual_word
                        .map(|w| (w & 0x7FFF_FFF0) as usize)
                        .unwrap_or(0)
                });
            match ZtdDictionary::parse(&data, v_sz) {
                Ok(dict) => {
                    let total_textures = dict.textures.len();
                    let clamped_offset = tex_offset.min(total_textures);
                    let items = dict
                        .textures
                        .iter()
                        .enumerate()
                        .skip(clamped_offset)
                        .take(tex_limit)
                        .map(|(i, t)| {
                            let png_b64 = dict
                                .decode_rgba(&data, i)
                                .and_then(|rgba| {
                                    encode_png_rgba(&rgba, t.width as u32, t.height as u32)
                                })
                                .ok()
                                .map(|b| base64_encode(&b));
                            TexturePreviewItem {
                                name: t.name.clone(),
                                hash_hex: format!("0x{:08x}", t.hash),
                                width: t.width as u32,
                                height: t.height as u32,
                                mips: t.levels as u32,
                                dxgi: t.dxgi as u32,
                                format_name: dxgi_format_name(t.dxgi as u32).into(),
                                tile_mode: t.tile_mode as u32,
                                png_base64: png_b64,
                                note: None,
                            }
                        })
                        .collect();
                    Ok(AssetPreview {
                        kind,
                        coverage: SpecCoverage::Verified,
                        editable: true,
                        summary: format!(".ztd dictionary ({total_textures} texture(s))"),
                        warnings: None,
                        payload: PreviewPayload::Textures {
                            textures: items,
                            total_textures,
                            offset: clamped_offset,
                            bcpack_missing: false,
                        },
                    })
                }
                Err(e) => Ok(raw_fallback(
                    &data,
                    entry.location.decoded_size,
                    hex_offset,
                    e.to_string(),
                )),
            }
        }
        AssetKind::Collision => {
            let v_sz = staged_v_sz
                .map(|v| (v & 0x7FFF_FFF0) as usize)
                .unwrap_or_else(|| {
                    entry
                        .location
                        .virtual_word
                        .map(|w| (w & 0x7FFF_FFF0) as usize)
                        .unwrap_or(0)
                });
            let disp = {
                let guard = names.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .resolve(entry.name64, entry.joaat, entry.location.type_id, &plat)
                    .display_name
            };
            let is_dict = entry.location.type_id == 7;
            match decode_collision(&data, v_sz, is_dict, &disp) {
                Ok(decoded) => match collision_to_glb(&decoded) {
                    Ok((glb, summary)) => Ok(AssetPreview {
                        kind,
                        coverage: SpecCoverage::Partial,
                        editable: false,
                        summary: format!(
                            "Collision {} ({} shape(s), {} edge(s))",
                            if is_dict { ".zbd" } else { ".zbn" },
                            decoded.overlay.shape_count,
                            decoded.overlay.edge_count
                        ),
                        warnings: Some(vec![
                            "Collision bounds are read-only (.zbn/.zbd).".to_string()
                        ]),
                        payload: PreviewPayload::Model {
                            summary,
                            glb_base64: base64_encode(&glb),
                        },
                    }),
                    Err(e) => Ok(raw_fallback(
                        &data,
                        entry.location.decoded_size,
                        hex_offset,
                        e.to_string(),
                    )),
                },
                Err(e) => Ok(raw_fallback(
                    &data,
                    entry.location.decoded_size,
                    hex_offset,
                    e.to_string(),
                )),
            }
        }
        AssetKind::Drawable | AssetKind::DrawableDict | AssetKind::Fragment => {
            let v_sz = staged_v_sz
                .map(|v| (v & 0x7FFF_FFF0) as usize)
                .unwrap_or_else(|| {
                    entry
                        .location
                        .virtual_word
                        .map(|w| (w & 0x7FFF_FFF0) as usize)
                        .unwrap_or(0)
                });
            let bcpack_arc = state.bcpack_tables_for(&prof).map(|(_, t)| t);
            match build_vehicle_studio_for_entry(
                &archive,
                &archive_virtual_path,
                &pdir,
                &prof.game_dir,
                &db_path,
                entry,
                &data,
                v_sz,
                kind,
                requested_lod,
                false,
                None,
                None,
                keys.as_ref(),
                &names,
                &plat,
                bcpack_arc.as_deref(),
            ) {
                Ok((_glb, studio)) => {
                    let mut warnings = Vec::new();
                    warnings.push("3D models & vehicles are export-only (.glb) in v0.8.0.".into());
                    if studio.bcpack_missing {
                        warnings.push(
                            "Some .ttpf textures need bcpack-tables.bin and fell back to gray."
                                .into(),
                        );
                    }
                    let summary = studio.summary.clone();
                    Ok(AssetPreview {
                        kind,
                        coverage: SpecCoverage::Partial,
                        editable: false,
                        summary: format!(
                            "{} drawable(s), {} verts, {} tris, {} bone(s)",
                            summary.drawable_count,
                            summary.vertex_count,
                            summary.triangle_count,
                            summary.bone_count
                        ),
                        warnings: Some(warnings),
                        payload: PreviewPayload::Model {
                            summary,
                            glb_base64: studio.glb_base64,
                        },
                    })
                }
                Err(e) => Ok(raw_fallback(
                    &data,
                    entry.location.decoded_size,
                    hex_offset,
                    e,
                )),
            }
        }
        AssetKind::MetadataPsin if data.starts_with(b"PSIN") => {
            match PsinContainer::parse(&data) {
                Ok(psin) => {
                    let (xml, psin_stats) = resolve_psin_with_auto_harvest(
                        &state,
                        &prof,
                        &pdir,
                        &db_path,
                        keys.as_ref(),
                        &names,
                        Some(&archive_virtual_path),
                        &psin,
                    );
                    let lc = xml.lines().count();
                    let warnings = psin.has_unverified_sections.then(|| {
                        vec!["PSIN contains unverified sections (LSNS/LGID/LRSC/CHKS); read-only view.".into()]
                    });
                    Ok(AssetPreview {
                        kind,
                        coverage: SpecCoverage::Partial,
                        editable: false,
                        summary: format!(
                            "PSIN PSO v122 ({} nodes, {} structs)",
                            psin.nodes.len(),
                            psin.structs.len()
                        ),
                        warnings,
                        payload: PreviewPayload::Text {
                            language: "xml".into(),
                            content: xml,
                            line_count: lc,
                            psin_stats: Some(psin_stats),
                        },
                    })
                }
                Err(e) => Ok(raw_fallback(
                    &data,
                    entry.location.decoded_size,
                    hex_offset,
                    e.to_string(),
                )),
            }
        }
        AssetKind::MetadataRbf0 => match rbf0_to_xml(&data) {
            Ok(xml) => {
                let lc = xml.lines().count();
                Ok(AssetPreview {
                    kind,
                    coverage: SpecCoverage::Verified,
                    editable: true,
                    summary: format!("RBF0 binary XML ({lc} lines)"),
                    warnings: None,
                    payload: PreviewPayload::Text {
                        language: "xml".into(),
                        content: xml,
                        line_count: lc,
                        psin_stats: None,
                    },
                })
            }
            Err(e) => Ok(raw_fallback(
                &data,
                entry.location.decoded_size,
                hex_offset,
                e.to_string(),
            )),
        },
        AssetKind::TextTable => match TextTable::parse(&data) {
            Ok(tbl) => Ok(AssetPreview {
                kind,
                coverage: SpecCoverage::Verified,
                editable: true,
                summary: format!("0DRP text table ({} entries)", tbl.entries.len()),
                warnings: None,
                payload: PreviewPayload::TextTable {
                    entries: tbl.entries,
                    groups: tbl.groups,
                    string_pages: tbl.string_pages,
                },
            }),
            Err(e) => Ok(raw_fallback(
                &data,
                entry.location.decoded_size,
                hex_offset,
                e.to_string(),
            )),
        },
        AssetKind::XmlText => {
            let text = String::from_utf8_lossy(&data).to_string();
            let lc = text.lines().count();
            let lang = if text.trim_start().starts_with('{') {
                "json"
            } else if text.trim_start().starts_with('<') {
                "xml"
            } else {
                "text"
            };
            Ok(AssetPreview {
                kind,
                coverage,
                editable: true,
                summary: format!("UTF-8 {lang} ({lc} lines)"),
                warnings: None,
                payload: PreviewPayload::Text {
                    language: lang.into(),
                    content: text,
                    line_count: lc,
                    psin_stats: None,
                },
            })
        }
        AssetKind::AudioAwc => match AwcContainer::parse(data.clone()) {
            Ok(awc) => {
                let streams = awc.summaries();
                Ok(AssetPreview {
                    kind,
                    coverage: SpecCoverage::Verified,
                    editable: true,
                    summary: format!("ADAT AWC bank ({} stream(s))", streams.len()),
                    warnings: None,
                    payload: PreviewPayload::Audio { streams },
                })
            }
            Err(e) => Ok(raw_fallback(
                &data,
                entry.location.decoded_size,
                hex_offset,
                e.to_string(),
            )),
        },
        _ => Ok(raw_fallback(
            &data,
            entry.location.decoded_size,
            hex_offset,
            "Unverified or binary format — safe read-only raw/hex inspector".into(),
        )),
    }
}

fn raw_fallback(data: &[u8], total_size: u64, hex_offset: u64, reason: String) -> AssetPreview {
    let info = inspect_raw(data, total_size, hex_offset, 512, reason);
    AssetPreview {
        kind: AssetKind::Unknown,
        coverage: SpecCoverage::UnverifiedRaw,
        editable: false,
        summary: format!(
            "Raw binary ({total_size} bytes, entropy {:.2} bits/B)",
            info.entropy_bits_per_byte
        ),
        warnings: Some(vec![info.reason.clone()]),
        payload: PreviewPayload::Raw { info },
    }
}

fn safe_virtual_rel_path(rel: &str) -> Result<Vec<&str>, String> {
    if rel.is_empty() {
        return Err("empty archive path".into());
    }
    if rel.contains('\\') || rel.contains('\0') || rel.contains(':') {
        return Err(format!("invalid archive path '{rel}'"));
    }
    if rel.starts_with('/') {
        return Err(format!("absolute archive path not allowed: '{rel}'"));
    }
    let segs: Vec<&str> = rel.split('/').collect();
    for seg in &segs {
        if seg.is_empty() || *seg == "." || *seg == ".." {
            return Err(format!(
                "path traversal or empty segment not allowed in '{rel}'"
            ));
        }
    }
    Ok(segs)
}

fn ensure_within_dir(
    root: &std::path::Path,
    candidate: &std::path::Path,
) -> Result<PathBuf, String> {
    let root_canon = root
        .canonicalize()
        .map_err(|e| format!("failed to resolve root directory '{}': {e}", root.display()))?;
    let cand_canon = candidate
        .canonicalize()
        .map_err(|e| format!("failed to resolve path '{}': {e}", candidate.display()))?;
    if !cand_canon.starts_with(&root_canon) {
        return Err(format!(
            "Refusing symlink/path escape outside game directory: '{}'",
            candidate.display()
        ));
    }
    Ok(cand_canon)
}

pub(crate) fn open_nested_chain(
    game_dir: &std::path::Path,
    virtual_path: &str,
    keys: &dyn vicevi_crypto::KeyProvider,
) -> Result<Archive, String> {
    let parts = safe_virtual_rel_path(virtual_path)?;
    let mut disk_idx = 0usize;
    let mut candidate = game_dir.to_path_buf();
    for (i, part) in parts.iter().enumerate() {
        candidate.push(part);
        if candidate.is_file() {
            disk_idx = i + 1;
            break;
        }
    }
    let contained = ensure_within_dir(game_dir, &candidate)?;
    let mut arch = Archive::open_file(&contained, keys).map_err(|e| e.to_string())?;
    for seg in &parts[disk_idx..] {
        let h = if let Some(hx) = seg.strip_prefix("0x").or_else(|| seg.strip_prefix("0X")) {
            u64::from_str_radix(hx, 16).unwrap_or_else(|_| vicevi_rpf9::name64(seg))
        } else {
            let stem = seg.strip_suffix(".rpf").unwrap_or(seg);
            vicevi_rpf9::name64(stem)
        };
        let entry = arch
            .find_entry_by_name64(h)
            .cloned()
            .ok_or_else(|| format!("nested segment '{seg}' not found"))?;
        arch = arch.open_nested(&entry, keys).map_err(|e| e.to_string())?;
    }
    Ok(arch)
}

#[tauri::command]
pub fn set_custom_label(
    state: State<'_, AppState>,
    profile_id: String,
    hash64_hex: String,
    joaat_hex: Option<String>,
    label: String,
) -> Result<(), String> {
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    let db = IndexDb::open(&db_path).map_err(|e| e.to_string())?;
    db.set_custom_label(&hash64_hex, joaat_hex.as_deref(), &label)
        .map_err(|e| e.to_string())?;
    let names_path = pdir.join("names.json");
    let names = state.names_for(&prof, &names_path);
    let mut guard = names.lock().map_err(|_| "names lock poisoned")?;
    let h64 = u64::from_str_radix(hash64_hex.trim_start_matches("0x"), 16)
        .map_err(|e| format!("invalid hash64: {e}"))?;
    let j = joaat_hex
        .as_deref()
        .and_then(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok());
    guard.set_custom_label(h64, j, Some(label));
    guard.save_json(&names_path).map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ImportDictionaryResult {
    pub lines_read: usize,
    pub entries_added: usize,
    pub mismatched_hashes: usize,
    pub entries_updated: usize,
}

#[tauri::command]
pub fn import_name_dictionary(
    state: State<'_, AppState>,
    profile_id: String,
    dictionary_path: String,
) -> Result<ImportDictionaryResult, String> {
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    let names_path = pdir.join("names.json");
    let names = state.names_for(&prof, &names_path);
    let mut guard = names.lock().map_err(|_| "names lock poisoned")?;
    let stats = guard
        .import_dictionary_file(&PathBuf::from(dictionary_path))
        .map_err(|e| e.to_string())?;
    guard.save_json(&names_path).map_err(|e| e.to_string())?;
    if let Ok(mut cache) = state.psin_auto_harvested.lock() {
        cache.remove(&prof.id);
    }
    let entries_updated = if db_path.exists() {
        let mut db = IndexDb::open(&db_path).map_err(|e| e.to_string())?;
        db.refresh_resolved_names(&guard, prof.platform)
            .map_err(|e| e.to_string())?
    } else {
        0
    };
    Ok(ImportDictionaryResult {
        lines_read: stats.lines_read,
        entries_added: stats.entries_added,
        mismatched_hashes: stats.mismatched_hashes,
        entries_updated,
    })
}

#[tauri::command]
pub fn get_edit_workspace(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<ChangeSetState, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    Ok(ws.state)
}

#[tauri::command]
pub fn set_edit_mode(
    state: State<'_, AppState>,
    profile_id: String,
    enabled: bool,
) -> Result<ChangeSetState, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    ws.set_edit_mode(enabled).map_err(|e| e.to_string())?;
    Ok(ws.state)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct StageReplaceResult {
    pub change: StagedChange,
    pub auto_enabled_edit_mode: bool,
    pub warning: Option<String>,
}

pub(crate) fn read_bounded_file(path: &std::path::Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("'{}' is not a regular file", path.display()));
    }
    if meta.len() > max_bytes {
        return Err(format!(
            "File '{}' ({:.1} MiB) exceeds safety limit ({} MiB).",
            path.display(),
            meta.len() as f64 / (1024.0 * 1024.0),
            max_bytes / (1024 * 1024)
        ));
    }
    std::fs::read(path).map_err(|e| format!("failed to read '{}': {e}", path.display()))
}

pub(crate) fn ensure_edit_mode_enabled(ws: &mut EditWorkspace) -> Result<bool, String> {
    if !ws.state.edit_mode_enabled {
        ws.set_edit_mode(true).map_err(|e| e.to_string())?;
        return Ok(true);
    }
    Ok(false)
}

#[derive(Debug, serde::Deserialize)]
struct StagedGxtPayload {
    entries: Vec<StagedGxtEntry>,
}

#[derive(Debug, serde::Deserialize)]
struct StagedGxtEntry {
    hash_hex: String,
    text: String,
}

fn encode_staged_text_payload(
    kind: AssetKind,
    orig: &[u8],
    new_text: &str,
) -> Result<(&'static str, Vec<u8>), String> {
    match kind {
        AssetKind::MetadataRbf0 => {
            let encoded = xml_to_rbf0(new_text)
                .map_err(|e| format!("Invalid RBF0 XML (cannot re-encode): {e}"))?;
            Ok(("rbf0", encoded))
        }
        AssetKind::TextTable => {
            let parsed_json: StagedGxtPayload = serde_json::from_str(new_text)
                .map_err(|e| format!("Invalid GXT edit JSON payload: {e}"))?;
            let mut tbl = TextTable::parse(orig)
                .map_err(|e| format!("Original 0DRP text table parse failed: {e}"))?;
            for item in parsed_json.entries {
                tbl.set_label(&item.hash_hex, item.text);
            }
            let encoded = tbl
                .to_bytes()
                .map_err(|e| format!("Failed to re-encode 0DRP text table: {e}"))?;
            Ok(("gxt", encoded))
        }
        AssetKind::XmlText => Ok(("text", new_text.as_bytes().to_vec())),
        other => Err(format!(
            "Entry format '{other:?}' is read-only and cannot be staged as text."
        )),
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn stage_text_edit(
    state: State<'_, AppState>,
    profile_id: String,
    archive_rel_path: String,
    entry_path: String,
    entry_name64_hex: String,
    type_id: u8,
    new_text: String,
) -> Result<StagedChange, String> {
    if new_text.len() > MAX_STAGED_TEXT_BYTES {
        return Err(format!(
            "Staged text edit exceeds maximum allowed size ({} MiB).",
            MAX_STAGED_TEXT_BYTES / (1024 * 1024)
        ));
    }
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    if archive_rel_path == LOOSE_FILES_ARCHIVE {
        let (rel_path, disk_path) = resolve_loose_disk_path(
            &db_path,
            &prof.game_dir,
            &entry_name64_hex,
            Some(&entry_path),
        )?;
        let h64 = name64(&rel_path);
        let orig = read_bounded_file(&disk_path, MAX_STAGED_TEXT_BYTES as u64)?;
        let ext = std::path::Path::new(&rel_path)
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase());
        let (kind, _) = classify_asset(0xFF, ext.as_deref(), Some(&orig));
        let (stage_kind, encoded_payload) = encode_staged_text_payload(kind, &orig, &new_text)?;
        let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
        let _ = ensure_edit_mode_enabled(&mut ws)?;
        return ws
            .stage_replacement(
                LOOSE_FILES_ARCHIVE,
                &rel_path,
                h64,
                0xFF,
                stage_kind,
                &orig,
                &encoded_payload,
            )
            .map_err(|e| e.to_string());
    }
    let keys = state.keys_for(&prof);
    let plat = PlatformProfile::for_kind(prof.platform);
    let archive = open_nested_chain(&prof.game_dir, &archive_rel_path, keys.as_ref())?;
    let h64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == h64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(h64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found"))?;
    let orig = archive
        .read_entry(entry, keys.as_ref())
        .map_err(|e| e.to_string())?;
    let ext = plat.extension_for_type(entry.location.type_id);
    let (kind, _) = classify_asset(entry.location.type_id, ext, Some(&orig));
    let (stage_kind, encoded_payload) = encode_staged_text_payload(kind, &orig, &new_text)?;

    let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    let _ = ensure_edit_mode_enabled(&mut ws)?;
    ws.stage_replacement(
        &archive_rel_path,
        &entry_path,
        h64,
        entry.location.type_id,
        stage_kind,
        &orig,
        &encoded_payload,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn stage_texture_replace(
    state: State<'_, AppState>,
    profile_id: String,
    archive_rel_path: String,
    entry_path: String,
    entry_name64_hex: String,
    type_id: u8,
    texture_index: usize,
    source_file_path: String,
    allow_auto_resize: bool,
) -> Result<StageReplaceResult, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let src_path = PathBuf::from(source_file_path.trim());
    let src_bytes = read_bounded_file(&src_path, MAX_TEXTURE_REPLACE_BYTES)?;
    let is_dds = src_bytes.starts_with(b"DDS ")
        || src_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("dds"));
    let is_png = src_bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        || src_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if !is_dds && !is_png {
        return Err("Unsupported texture file. Please choose a .dds (DX10) or .png image.".into());
    }

    let mut warning: Option<String> = None;

    // Case A: Loose `.ttpf` store (sandbox rebuild in mods/workspace/ if non-BCPack & <= 256 MiB).
    if archive_rel_path.to_ascii_lowercase().ends_with(".ttpf") {
        let segs = safe_virtual_rel_path(&archive_rel_path)?;
        let mut ttpf_path = prof.game_dir.clone();
        for seg in segs {
            ttpf_path.push(seg);
        }
        let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
        let orig_bytes = read_bounded_file(&contained, TtpfStore::MAX_EDITABLE_TTPF_BYTES)?;
        let base_store = if let Some(staged) = load_staged_ttpf_payload(&pdir, &archive_rel_path) {
            TtpfStore::from_bytes(staged).map_err(|e| e.to_string())?
        } else {
            TtpfStore::from_bytes(orig_bytes.clone()).map_err(|e| e.to_string())?
        };
        let texs = base_store.textures().map_err(|e| e.to_string())?;
        let tex = texs
            .get(texture_index)
            .ok_or_else(|| "texture index out of range".to_string())?;

        let rebuilt = if is_dds {
            base_store
                .rebuild_with_replaced_texture(
                    texture_index,
                    TtpfTextureReplacement::Dds(&src_bytes),
                )
                .map_err(|e| e.to_string())?
        } else {
            let (mut rgba, mut w, mut h) =
                decode_png_rgba(&src_bytes).map_err(|e| e.to_string())?;
            if w != tex.width || h != tex.height {
                if allow_auto_resize {
                    warning = Some(format!(
                        "PNG auto-resized from {w}x{h} to {}x{} (bilinear resampling may soften fine details).",
                        tex.width, tex.height
                    ));
                    rgba = resize_rgba_bilinear(&rgba, w, h, tex.width, tex.height);
                    w = tex.width;
                    h = tex.height;
                } else {
                    return Err(format!(
                        "PNG dimensions ({w}x{h}) do not match target texture ({}x{}, DXGI {} / {}). Resize your PNG or enable Auto-resize.",
                        tex.width,
                        tex.height,
                        tex.dxgi,
                        dxgi_format_name(tex.dxgi)
                    ));
                }
            }
            base_store
                .rebuild_with_replaced_texture(
                    texture_index,
                    TtpfTextureReplacement::Rgba { rgba: &rgba, w, h },
                )
                .map_err(|e| e.to_string())?
        };

        let (ttpf_h64, ttpf_tid) = ttpf_staged_key(&archive_rel_path);
        let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
        let auto_enabled = ensure_edit_mode_enabled(&mut ws)?;
        let change = ws
            .stage_replacement(
                &archive_rel_path,
                &entry_path,
                ttpf_h64,
                ttpf_tid,
                "texture",
                &orig_bytes,
                &rebuilt,
            )
            .map_err(|e| e.to_string())?;
        return Ok(StageReplaceResult {
            change,
            auto_enabled_edit_mode: auto_enabled,
            warning,
        });
    }

    // Case B: `.ztd` texture dictionary inside RPF9 archive.
    let keys = state.keys_for(&prof);
    let archive = open_nested_chain(&prof.game_dir, &archive_rel_path, keys.as_ref())?;
    let h64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == h64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(h64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found in {archive_rel_path}"))?;
    let orig = archive
        .read_entry(entry, keys.as_ref())
        .map_err(|e| e.to_string())?;
    let (working, staged_v_sz) =
        load_staged_payload_with_meta(&pdir, &archive_rel_path, h64, entry.location.type_id)
            .unwrap_or_else(|| (orig.clone(), None));
    let orig_v_sz = entry
        .location
        .virtual_word
        .map(|w| (w & 0x7FFF_FFF0) as usize)
        .unwrap_or(0);
    let v_sz = staged_v_sz
        .map(|v| (v & 0x7FFF_FFF0) as usize)
        .unwrap_or(orig_v_sz);
    let dict = ZtdDictionary::parse(&working, v_sz).map_err(|e| e.to_string())?;
    let tex = dict
        .textures
        .get(texture_index)
        .ok_or_else(|| "texture index out of range".to_string())?;

    let res = if is_dds {
        dict.rebuild_replace_texture(
            &working,
            texture_index,
            ZtdTextureReplacement::Dds(&src_bytes),
        )
        .map_err(|e| e.to_string())?
    } else {
        let (mut rgba, mut w, mut h) = decode_png_rgba(&src_bytes).map_err(|e| e.to_string())?;
        let dims_differ = w != tex.width as u32 || h != tex.height as u32;
        if dims_differ && allow_auto_resize {
            warning = Some(format!(
                "PNG auto-resized from {w}x{h} to {}x{} (bilinear resampling may soften fine details).",
                tex.width, tex.height
            ));
            rgba = resize_rgba_bilinear(&rgba, w, h, tex.width as u32, tex.height as u32);
            w = tex.width as u32;
            h = tex.height as u32;
        }
        let gen_mips = dims_differ && !allow_auto_resize && tex.levels > 1;
        let out = dict
            .rebuild_replace_texture(
                &working,
                texture_index,
                ZtdTextureReplacement::Rgba {
                    rgba: &rgba,
                    w,
                    h,
                    target_dxgi: None,
                    generate_mips: gen_mips,
                },
            )
            .map_err(|e| e.to_string())?;
        if dims_differ && !allow_auto_resize && !out.used_in_place_fallback {
            warning = Some(format!(
                "Full .ztd rebuild: resized texture from {}x{} to {w}x{h}.",
                tex.width, tex.height
            ));
        }
        out
    };
    if res.used_in_place_fallback && warning.is_none() {
        warning = res
            .fallback_reason
            .map(|r| format!("Safe in-place fallback used ({r})."));
    }

    let staged_v_opt = if res.data.len() != orig.len() || res.virtual_size as usize != orig_v_sz {
        Some(res.virtual_size)
    } else {
        None
    };

    let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    let auto_enabled = ensure_edit_mode_enabled(&mut ws)?;
    let change = ws
        .stage_replacement_with_virtual_size(
            &archive_rel_path,
            &entry_path,
            h64,
            entry.location.type_id,
            "texture",
            &orig,
            &res.data,
            staged_v_opt,
        )
        .map_err(|e| e.to_string())?;
    Ok(StageReplaceResult {
        change,
        auto_enabled_edit_mode: auto_enabled,
        warning,
    })
}

fn classify_texture_source(src_bytes: &[u8], src_path: &std::path::Path) -> Result<bool, String> {
    let is_dds = src_bytes.starts_with(b"DDS ")
        || src_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("dds"));
    let is_png = src_bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        || src_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if !is_dds && !is_png {
        return Err("Unsupported texture file. Please choose a .dds (DX10) or .png image.".into());
    }
    Ok(is_dds)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn stage_ztd_add_texture(
    state: State<'_, AppState>,
    profile_id: String,
    archive_rel_path: String,
    entry_path: String,
    entry_name64_hex: String,
    type_id: u8,
    texture_name: String,
    source_file_path: String,
    target_dxgi: Option<u8>,
    generate_mips: Option<bool>,
) -> Result<StageReplaceResult, String> {
    if archive_rel_path.to_ascii_lowercase().ends_with(".ttpf") {
        return Err("Adding textures is supported for .ztd dictionaries only.".into());
    }
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let src_path = PathBuf::from(source_file_path.trim());
    let src_bytes = read_bounded_file(&src_path, MAX_TEXTURE_REPLACE_BYTES)?;
    let is_dds = classify_texture_source(&src_bytes, &src_path)?;

    let keys = state.keys_for(&prof);
    let archive = open_nested_chain(&prof.game_dir, &archive_rel_path, keys.as_ref())?;
    let h64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == h64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(h64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found in {archive_rel_path}"))?;
    let orig = archive
        .read_entry(entry, keys.as_ref())
        .map_err(|e| e.to_string())?;
    let (working, staged_v_sz) =
        load_staged_payload_with_meta(&pdir, &archive_rel_path, h64, entry.location.type_id)
            .unwrap_or_else(|| (orig.clone(), None));
    let v_sz = staged_v_sz
        .map(|v| (v & 0x7FFF_FFF0) as usize)
        .unwrap_or_else(|| {
            entry
                .location
                .virtual_word
                .map(|w| (w & 0x7FFF_FFF0) as usize)
                .unwrap_or(0)
        });
    let dict = ZtdDictionary::parse(&working, v_sz).map_err(|e| e.to_string())?;
    let res = if is_dds {
        dict.rebuild_add_texture(
            &working,
            &texture_name,
            ZtdTextureReplacement::Dds(&src_bytes),
        )
        .map_err(|e| e.to_string())?
    } else {
        let (rgba, w, h) = decode_png_rgba(&src_bytes).map_err(|e| e.to_string())?;
        dict.rebuild_add_texture(
            &working,
            &texture_name,
            ZtdTextureReplacement::Rgba {
                rgba: &rgba,
                w,
                h,
                target_dxgi,
                generate_mips: generate_mips.unwrap_or(false),
            },
        )
        .map_err(|e| e.to_string())?
    };

    let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    let auto_enabled = ensure_edit_mode_enabled(&mut ws)?;
    let change = ws
        .stage_replacement_with_virtual_size(
            &archive_rel_path,
            &entry_path,
            h64,
            entry.location.type_id,
            "texture",
            &orig,
            &res.data,
            Some(res.virtual_size),
        )
        .map_err(|e| e.to_string())?;
    Ok(StageReplaceResult {
        change,
        auto_enabled_edit_mode: auto_enabled,
        warning: Some(format!(
            "Added texture '{}' via full .ztd rebuild.",
            texture_name.trim()
        )),
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn stage_ztd_remove_texture(
    state: State<'_, AppState>,
    profile_id: String,
    archive_rel_path: String,
    entry_path: String,
    entry_name64_hex: String,
    type_id: u8,
    texture_index: usize,
) -> Result<StageReplaceResult, String> {
    if archive_rel_path.to_ascii_lowercase().ends_with(".ttpf") {
        return Err("Removing textures is supported for .ztd dictionaries only.".into());
    }
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let archive = open_nested_chain(&prof.game_dir, &archive_rel_path, keys.as_ref())?;
    let h64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == h64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(h64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found in {archive_rel_path}"))?;
    let orig = archive
        .read_entry(entry, keys.as_ref())
        .map_err(|e| e.to_string())?;
    let (working, staged_v_sz) =
        load_staged_payload_with_meta(&pdir, &archive_rel_path, h64, entry.location.type_id)
            .unwrap_or_else(|| (orig.clone(), None));
    let v_sz = staged_v_sz
        .map(|v| (v & 0x7FFF_FFF0) as usize)
        .unwrap_or_else(|| {
            entry
                .location
                .virtual_word
                .map(|w| (w & 0x7FFF_FFF0) as usize)
                .unwrap_or(0)
        });
    let dict = ZtdDictionary::parse(&working, v_sz).map_err(|e| e.to_string())?;
    let removed_name = dict
        .textures
        .get(texture_index)
        .map(|t| t.name.clone())
        .ok_or_else(|| "texture index out of range".to_string())?;
    let res = dict
        .rebuild_remove_texture(&working, texture_index)
        .map_err(|e| e.to_string())?;

    let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    let auto_enabled = ensure_edit_mode_enabled(&mut ws)?;
    let change = ws
        .stage_replacement_with_virtual_size(
            &archive_rel_path,
            &entry_path,
            h64,
            entry.location.type_id,
            "texture",
            &orig,
            &res.data,
            Some(res.virtual_size),
        )
        .map_err(|e| e.to_string())?;
    Ok(StageReplaceResult {
        change,
        auto_enabled_edit_mode: auto_enabled,
        warning: Some(format!(
            "Removed texture '{removed_name}' via full .ztd rebuild."
        )),
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn stage_audio_replace(
    state: State<'_, AppState>,
    profile_id: String,
    archive_rel_path: String,
    entry_path: String,
    entry_name64_hex: String,
    type_id: u8,
    stream_index: usize,
    wav_file_path: String,
) -> Result<StageReplaceResult, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let wav_bytes = read_bounded_file(
        &PathBuf::from(wav_file_path.trim()),
        MAX_BINARY_REPLACE_BYTES,
    )?;
    let keys = state.keys_for(&prof);
    let archive = open_nested_chain(&prof.game_dir, &archive_rel_path, keys.as_ref())?;
    let h64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == h64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(h64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found in {archive_rel_path}"))?;
    let orig = archive
        .read_entry(entry, keys.as_ref())
        .map_err(|e| e.to_string())?;
    let working = load_staged_payload(&pdir, &archive_rel_path, h64, entry.location.type_id)
        .unwrap_or_else(|| orig.clone());

    let awc = AwcContainer::parse(working).map_err(|e| e.to_string())?;
    let rebuilt = awc
        .replace_stream_with_wav(stream_index, &wav_bytes)
        .map_err(|e| e.to_string())?;

    let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    let auto_enabled = ensure_edit_mode_enabled(&mut ws)?;
    let change = ws
        .stage_replacement(
            &archive_rel_path,
            &entry_path,
            h64,
            entry.location.type_id,
            "audio",
            &orig,
            &rebuilt,
        )
        .map_err(|e| e.to_string())?;
    Ok(StageReplaceResult {
        change,
        auto_enabled_edit_mode: auto_enabled,
        warning: None,
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn stage_raw_replace(
    state: State<'_, AppState>,
    profile_id: String,
    archive_rel_path: String,
    entry_path: String,
    entry_name64_hex: String,
    type_id: u8,
    bin_file_path: String,
) -> Result<StageReplaceResult, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let new_bytes = read_bounded_file(
        &PathBuf::from(bin_file_path.trim()),
        MAX_BINARY_REPLACE_BYTES,
    )?;
    let keys = state.keys_for(&prof);
    let archive = open_nested_chain(&prof.game_dir, &archive_rel_path, keys.as_ref())?;
    let h64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == h64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(h64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found in {archive_rel_path}"))?;
    let orig = archive
        .read_entry(entry, keys.as_ref())
        .map_err(|e| e.to_string())?;

    let (payload, virtual_size) = if let Ok(hdr) = LooseResourceHeader::parse(&new_bytes) {
        (&new_bytes[16..], Some(hdr.virtual_size()))
    } else {
        (new_bytes.as_slice(), None)
    };
    let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    let auto_enabled = ensure_edit_mode_enabled(&mut ws)?;
    let change = ws
        .stage_replacement_with_virtual_size(
            &archive_rel_path,
            &entry_path,
            h64,
            entry.location.type_id,
            "raw",
            &orig,
            payload,
            virtual_size,
        )
        .map_err(|e| e.to_string())?;
    Ok(StageReplaceResult {
        change,
        auto_enabled_edit_mode: auto_enabled,
        warning: None,
    })
}

#[tauri::command]
pub fn revert_staged_change(
    state: State<'_, AppState>,
    profile_id: String,
    archive_rel_path: String,
    change_id: String,
) -> Result<bool, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    ws.revert_change(&archive_rel_path, &change_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_mods(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<Vec<InstalledMod>, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    Ok(mgr.list_mods().to_vec())
}

#[tauri::command]
pub fn install_mod_folder(
    state: State<'_, AppState>,
    profile_id: String,
    folder_path: String,
) -> Result<InstalledMod, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    mgr.install_folder(&PathBuf::from(folder_path))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_mod_enabled(
    state: State<'_, AppState>,
    profile_id: String,
    mod_id: String,
    enabled: bool,
) -> Result<bool, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    mgr.set_enabled(&mod_id, enabled).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn check_deploy(
    state: State<'_, AppState>,
    profile_id: String,
    deploy_mode: Option<DeployTargetMode>,
) -> Result<DeployPreflight, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    mgr.check_deploy_with_options(
        &prof.game_dir,
        keys.as_ref(),
        prof.max_nested_depth,
        deploy_mode.unwrap_or_default(),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn deploy_mods(
    state: State<'_, AppState>,
    profile_id: String,
    target_dir: String,
    confirm_original_mutation: bool,
    reencrypt_ctr: Option<bool>,
    reencrypt_toc: Option<bool>,
    deploy_mode: Option<DeployTargetMode>,
) -> Result<DeployReceipt, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    mgr.deploy_with_options(
        &prof.game_dir,
        &PathBuf::from(target_dir),
        keys.as_ref(),
        &DeployOptions {
            confirm_original_mutation,
            reencrypt_ctr: reencrypt_ctr.unwrap_or(false),
            reencrypt_toc: reencrypt_toc.unwrap_or(false),
            max_nested_depth: prof.max_nested_depth,
            deploy_mode: deploy_mode.unwrap_or_default(),
        },
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn rollback_deploy(
    state: State<'_, AppState>,
    profile_id: String,
    receipt_id: String,
) -> Result<bool, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    mgr.rollback(&receipt_id).map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
pub struct ExtractResult {
    pub path: String,
    pub bytes_written: u64,
}

#[derive(serde::Serialize)]
pub struct ExportedAudioStream {
    pub ext: String,
    pub mime: String,
    pub data_base64: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ExportModResult {
    pub out_dir: String,
    pub total_patches: usize,
    pub structural_patches: usize,
    pub binary_patches: usize,
}

#[tauri::command]
pub fn install_mod_package(
    state: State<'_, AppState>,
    profile_id: String,
    package_path: String,
) -> Result<InstalledMod, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    let path = PathBuf::from(&package_path);
    if package_path.to_ascii_lowercase().ends_with(".zip") {
        mgr.install_zip(&path).map_err(|e| e.to_string())
    } else {
        mgr.install_folder(&path).map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub fn reorder_mods(
    state: State<'_, AppState>,
    profile_id: String,
    ordered_ids: Vec<String>,
) -> Result<Vec<InstalledMod>, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    mgr.reorder(&ordered_ids).map_err(|e| e.to_string())?;
    Ok(mgr.list_mods().to_vec())
}

#[tauri::command]
pub fn list_deploy_receipts(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<Vec<DeployReceipt>, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    Ok(mgr.receipts().to_vec())
}

#[tauri::command]
pub fn revert_all_staged_changes(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<ChangeSetState, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    ws.clear_all().map_err(|e| e.to_string())?;
    Ok(ws.state)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn export_staged_as_mod(
    state: State<'_, AppState>,
    profile_id: String,
    mod_name: String,
    version: String,
    description: String,
    out_dir: String,
    install_into_manager: bool,
    prefer_structural: Option<bool>,
) -> Result<ExportModResult, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    let stats = ws
        .export_as_mod_package_with_options(
            &mod_name,
            &version,
            &description,
            &PathBuf::from(&out_dir),
            prefer_structural.unwrap_or(true),
        )
        .map_err(|e| e.to_string())?;
    if install_into_manager {
        let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
        mgr.install_folder(&stats.out_dir)
            .map_err(|e| e.to_string())?;
    }
    Ok(ExportModResult {
        out_dir: stats.out_dir.display().to_string(),
        total_patches: stats.total_patches,
        structural_patches: stats.structural_patches,
        binary_patches: stats.binary_patches,
    })
}

#[tauri::command]
pub fn extract_entry_to_file(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
    dest_path: String,
) -> Result<ExtractResult, String> {
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    let out = PathBuf::from(&dest_path);
    if archive_virtual_path == LOOSE_FILES_ARCHIVE {
        let (rel_path, disk_path) =
            resolve_loose_disk_path(&db_path, &prof.game_dir, &entry_name64_hex, None)?;
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let h64 = name64(&rel_path);
        let bytes_written =
            if let Some(staged) = load_staged_payload(&pdir, LOOSE_FILES_ARCHIVE, h64, 0xFF) {
                std::fs::write(&out, &staged).map_err(|e| e.to_string())?;
                staged.len() as u64
            } else {
                std::fs::copy(&disk_path, &out).map_err(|e| e.to_string())?
            };
        return Ok(ExtractResult {
            path: out.display().to_string(),
            bytes_written,
        });
    }
    let data = if archive_virtual_path.to_ascii_lowercase().ends_with(".ttpf") {
        if let Some(staged) = load_staged_ttpf_payload(&pdir, &archive_virtual_path) {
            staged
        } else {
            let segs = safe_virtual_rel_path(&archive_virtual_path)?;
            let mut ttpf_path = prof.game_dir.clone();
            for seg in segs {
                ttpf_path.push(seg);
            }
            let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
            std::fs::read(&contained).map_err(|e| e.to_string())?
        }
    } else {
        let keys = state.keys_for(&prof);
        let hash64 = u64::from_str_radix(
            entry_name64_hex
                .trim_start_matches("0x")
                .trim_start_matches("0X"),
            16,
        )
        .map_err(|e| format!("invalid hash64: {e}"))?;
        let archive = open_nested_chain(&prof.game_dir, &archive_virtual_path, keys.as_ref())?;
        let entry = archive
            .entries()
            .iter()
            .find(|e| e.name64 == hash64 && e.location.type_id == type_id)
            .or_else(|| archive.find_entry_by_name64(hash64))
            .ok_or_else(|| {
                format!("entry {entry_name64_hex} not found in {archive_virtual_path}")
            })?;
        if let Some(staged) =
            load_staged_payload(&pdir, &archive_virtual_path, hash64, entry.location.type_id)
        {
            staged
        } else {
            archive
                .read_entry(entry, keys.as_ref())
                .map_err(|e| e.to_string())?
        }
    };
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, &data).map_err(|e| e.to_string())?;
    Ok(ExtractResult {
        path: out.display().to_string(),
        bytes_written: data.len() as u64,
    })
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct BatchExtractItem {
    pub archive_virtual_path: String,
    pub entry_name64_hex: String,
    pub type_id: u8,
    pub relative_path: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct BatchExtractProgress {
    pub done: usize,
    pub total: usize,
    pub current_name: String,
    pub bytes_written: u64,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct BatchExtractResult {
    pub extracted: usize,
    pub bytes_written: u64,
    pub dest_dir: String,
    pub errors: Vec<String>,
}

fn sanitize_batch_rel_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim().replace('\\', "/");
    let mut rel = PathBuf::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains('\0') || seg.contains(':') {
            continue;
        }
        rel.push(seg);
    }
    if rel.as_os_str().is_empty() {
        return Err("empty relative extraction path".into());
    }
    Ok(rel)
}

#[tauri::command]
pub async fn batch_extract_entries(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    items: Vec<BatchExtractItem>,
    dest_dir: String,
) -> Result<BatchExtractResult, String> {
    if items.is_empty() {
        return Ok(BatchExtractResult {
            extracted: 0,
            bytes_written: 0,
            dest_dir,
            errors: Vec::new(),
        });
    }
    if items.len() > MAX_LIST_ENTRIES_LIMIT {
        return Err(format!(
            "Batch extract capped at {MAX_LIST_ENTRIES_LIMIT} entries per operation."
        ));
    }
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let root_dest = PathBuf::from(dest_dir.trim());
    std::fs::create_dir_all(&root_dest)
        .map_err(|e| format!("failed to create destination folder: {e}"))?;
    let root_canon = root_dest
        .canonicalize()
        .map_err(|e| format!("failed to resolve destination folder: {e}"))?;

    tokio::task::spawn_blocking(move || {
        let total = items.len();
        let mut extracted = 0usize;
        let mut bytes_written = 0u64;
        let mut errors = Vec::new();
        let mut archive_cache: std::collections::HashMap<String, Archive> =
            std::collections::HashMap::new();

        for (idx, item) in items.into_iter().enumerate() {
            let label = item.relative_path.clone();
            let step: Result<u64, String> = (|| {
                let arch_rel = sanitize_batch_rel_path(&item.archive_virtual_path)?;
                let entry_rel = sanitize_batch_rel_path(&item.relative_path)?;
                let out_path = root_canon.join(&arch_rel).join(&entry_rel);
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    let parent_canon = parent.canonicalize().map_err(|e| e.to_string())?;
                    if !parent_canon.starts_with(&root_canon) {
                        return Err("Refusing path escape outside destination folder".into());
                    }
                }
                if item.archive_virtual_path == LOOSE_FILES_ARCHIVE {
                    let (rel_path, disk_path) = resolve_loose_disk_path(
                        &db_path,
                        &prof.game_dir,
                        &item.entry_name64_hex,
                        Some(&item.relative_path),
                    )?;
                    let h64 = name64(&rel_path);
                    if let Some(staged) = load_staged_payload(&pdir, LOOSE_FILES_ARCHIVE, h64, 0xFF)
                    {
                        std::fs::write(&out_path, &staged).map_err(|e| e.to_string())?;
                        return Ok(staged.len() as u64);
                    }
                    return std::fs::copy(&disk_path, &out_path).map_err(|e| e.to_string());
                }
                let data = if item
                    .archive_virtual_path
                    .to_ascii_lowercase()
                    .ends_with(".ttpf")
                {
                    if let Some(staged) =
                        load_staged_ttpf_payload(&pdir, &item.archive_virtual_path)
                    {
                        staged
                    } else {
                        let segs = safe_virtual_rel_path(&item.archive_virtual_path)?;
                        let mut ttpf_path = prof.game_dir.clone();
                        for seg in segs {
                            ttpf_path.push(seg);
                        }
                        let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
                        std::fs::read(&contained).map_err(|e| e.to_string())?
                    }
                } else {
                    let hash64 = u64::from_str_radix(
                        item.entry_name64_hex
                            .trim_start_matches("0x")
                            .trim_start_matches("0X"),
                        16,
                    )
                    .map_err(|e| format!("invalid hash64: {e}"))?;

                    if let Some(staged) =
                        load_staged_payload(&pdir, &item.archive_virtual_path, hash64, item.type_id)
                    {
                        staged
                    } else {
                        if !archive_cache.contains_key(&item.archive_virtual_path) {
                            let arch = open_nested_chain(
                                &prof.game_dir,
                                &item.archive_virtual_path,
                                keys.as_ref(),
                            )?;
                            archive_cache.insert(item.archive_virtual_path.clone(), arch);
                        }
                        let arch = archive_cache.get(&item.archive_virtual_path).unwrap();
                        let entry = arch
                            .entries()
                            .iter()
                            .find(|e| e.name64 == hash64 && e.location.type_id == item.type_id)
                            .or_else(|| arch.find_entry_by_name64(hash64))
                            .ok_or_else(|| format!("entry {} not found", item.entry_name64_hex))?;
                        arch.read_entry(entry, keys.as_ref())
                            .map_err(|e| e.to_string())?
                    }
                };
                std::fs::write(&out_path, &data).map_err(|e| e.to_string())?;
                Ok(data.len() as u64)
            })();

            match step {
                Ok(n) => {
                    extracted += 1;
                    bytes_written += n;
                }
                Err(err) => {
                    errors.push(format!("{label}: {err}"));
                }
            }

            let _ = app.emit(
                "vicevi://batch-extract-progress",
                BatchExtractProgress {
                    done: idx + 1,
                    total,
                    current_name: label,
                    bytes_written,
                    errors: errors.clone(),
                },
            );
        }

        Ok(BatchExtractResult {
            extracted,
            bytes_written,
            dest_dir: root_canon.display().to_string(),
            errors,
        })
    })
    .await
    .map_err(|e| format!("batch extract task panicked: {e}"))?
}

#[derive(serde::Serialize)]
pub struct ExportedBinary {
    pub filename: String,
    pub ext: String,
    pub mime: String,
    pub data_base64: String,
}

#[tauri::command]
pub fn export_texture_dds(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
    texture_index: usize,
) -> Result<ExportedBinary, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;

    if archive_virtual_path.to_ascii_lowercase().ends_with(".ttpf") {
        let store = if let Some(staged) = load_staged_ttpf_payload(&pdir, &archive_virtual_path) {
            TtpfStore::from_bytes(staged).map_err(|e| e.to_string())?
        } else {
            let segs = safe_virtual_rel_path(&archive_virtual_path)?;
            let mut ttpf_path = prof.game_dir.clone();
            for seg in segs {
                ttpf_path.push(seg);
            }
            let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
            TtpfStore::open(&contained).map_err(|e| e.to_string())?
        };
        let texs = store.textures().map_err(|e| e.to_string())?;
        let tex = texs
            .get(texture_index)
            .ok_or_else(|| "texture index out of range".to_string())?;
        let bcpack = state.bcpack_tables_for(&prof);
        let dds = store
            .export_texture_dds(tex, bcpack.as_ref().map(|(_, t)| t.as_ref()))
            .map_err(|e| e.to_string())?;
        return Ok(ExportedBinary {
            filename: format!("0x{:016x}.dds", tex.hash),
            ext: "dds".into(),
            mime: "image/vnd-ms.dds".into(),
            data_base64: base64_encode(&dds),
        });
    }

    let keys = state.keys_for(&prof);
    let hash64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;
    let archive = open_nested_chain(&prof.game_dir, &archive_virtual_path, keys.as_ref())?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == hash64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(hash64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found in {archive_virtual_path}"))?;
    let (data, staged_v_sz) =
        load_staged_payload_with_meta(&pdir, &archive_virtual_path, hash64, entry.location.type_id)
            .unwrap_or_else(|| {
                (
                    archive.read_entry(entry, keys.as_ref()).unwrap_or_default(),
                    None,
                )
            });
    let data = if data.is_empty() {
        archive
            .read_entry(entry, keys.as_ref())
            .map_err(|e| e.to_string())?
    } else {
        data
    };
    let v_sz = staged_v_sz
        .map(|v| (v & 0x7FFF_FFF0) as usize)
        .unwrap_or_else(|| {
            entry
                .location
                .virtual_word
                .map(|w| (w & 0x7FFF_FFF0) as usize)
                .unwrap_or(0)
        });
    let dict = ZtdDictionary::parse(&data, v_sz).map_err(|e| e.to_string())?;
    let tex = dict
        .textures
        .get(texture_index)
        .ok_or_else(|| "texture index out of range".to_string())?;
    let dds = dict
        .export_dds(&data, texture_index)
        .map_err(|e| e.to_string())?;
    Ok(ExportedBinary {
        filename: format!("{}.dds", tex.name),
        ext: "dds".into(),
        mime: "image/vnd-ms.dds".into(),
        data_base64: base64_encode(&dds),
    })
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TextureMipPreview {
    pub texture_index: usize,
    pub mip_level: usize,
    pub width: u32,
    pub height: u32,
    pub png_base64: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ExportAllTexturesResult {
    pub exported: usize,
    pub failed: usize,
    pub bytes_written: u64,
    pub dest_dir: String,
    pub errors: Vec<String>,
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn preview_texture_mip(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
    texture_index: usize,
    mip_level: usize,
    bypass_staged: bool,
) -> Result<TextureMipPreview, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;

    if archive_virtual_path.to_ascii_lowercase().ends_with(".ttpf") {
        let store = if !bypass_staged {
            if let Some(staged) = load_staged_ttpf_payload(&pdir, &archive_virtual_path) {
                TtpfStore::from_bytes(staged).map_err(|e| e.to_string())?
            } else {
                let segs = safe_virtual_rel_path(&archive_virtual_path)?;
                let mut ttpf_path = prof.game_dir.clone();
                for seg in segs {
                    ttpf_path.push(seg);
                }
                let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
                TtpfStore::open(&contained).map_err(|e| e.to_string())?
            }
        } else {
            let segs = safe_virtual_rel_path(&archive_virtual_path)?;
            let mut ttpf_path = prof.game_dir.clone();
            for seg in segs {
                ttpf_path.push(seg);
            }
            let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
            TtpfStore::open(&contained).map_err(|e| e.to_string())?
        };
        let texs = store.textures().map_err(|e| e.to_string())?;
        let tex = texs
            .get(texture_index)
            .ok_or_else(|| "texture index out of range".to_string())?;
        if mip_level >= tex.mips.max(1) as usize {
            return Err("mip level out of range".into());
        }
        let exp_w = (tex.width >> mip_level).max(1);
        let exp_h = (tex.height >> mip_level).max(1);
        let bcpack = state.bcpack_tables_for(&prof);
        return match store.decode_texture_rgba_mip(
            tex,
            mip_level,
            bcpack.as_ref().map(|(_, t)| t.as_ref()),
        ) {
            Ok((rgba, w, h)) => {
                let png = encode_png_rgba(&rgba, w, h).map_err(|e| e.to_string())?;
                Ok(TextureMipPreview {
                    texture_index,
                    mip_level,
                    width: w,
                    height: h,
                    png_base64: Some(base64_encode(&png)),
                    note: None,
                })
            }
            Err(e) => Ok(TextureMipPreview {
                texture_index,
                mip_level,
                width: exp_w,
                height: exp_h,
                png_base64: None,
                note: Some(e.to_string()),
            }),
        };
    }

    let keys = state.keys_for(&prof);
    let hash64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;
    let archive = open_nested_chain(&prof.game_dir, &archive_virtual_path, keys.as_ref())?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == hash64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(hash64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found in {archive_virtual_path}"))?;
    let (data, staged_v_sz) = if !bypass_staged {
        if let Some((staged, sv)) = load_staged_payload_with_meta(
            &pdir,
            &archive_virtual_path,
            hash64,
            entry.location.type_id,
        ) {
            (staged, sv)
        } else {
            (
                archive
                    .read_entry(entry, keys.as_ref())
                    .map_err(|e| e.to_string())?,
                None,
            )
        }
    } else {
        (
            archive
                .read_entry(entry, keys.as_ref())
                .map_err(|e| e.to_string())?,
            None,
        )
    };
    let v_sz = staged_v_sz
        .map(|v| (v & 0x7FFF_FFF0) as usize)
        .unwrap_or_else(|| {
            entry
                .location
                .virtual_word
                .map(|w| (w & 0x7FFF_FFF0) as usize)
                .unwrap_or(0)
        });
    let dict = ZtdDictionary::parse(&data, v_sz).map_err(|e| e.to_string())?;
    let tex = dict
        .textures
        .get(texture_index)
        .ok_or_else(|| "texture index out of range".to_string())?;
    if mip_level >= tex.levels.max(1) as usize {
        return Err("mip level out of range".into());
    }
    let exp_w = ((tex.width as u32) >> mip_level).max(1);
    let exp_h = ((tex.height as u32) >> mip_level).max(1);
    match dict.decode_rgba_mip(&data, texture_index, mip_level) {
        Ok((rgba, w, h)) => {
            let png = encode_png_rgba(&rgba, w, h).map_err(|e| e.to_string())?;
            Ok(TextureMipPreview {
                texture_index,
                mip_level,
                width: w,
                height: h,
                png_base64: Some(base64_encode(&png)),
                note: None,
            })
        }
        Err(e) => Ok(TextureMipPreview {
            texture_index,
            mip_level,
            width: exp_w,
            height: exp_h,
            png_base64: None,
            note: Some(e.to_string()),
        }),
    }
}

fn sanitize_texture_filename(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', '_', ' ']);
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(120).collect()
    }
}

fn unique_export_path(
    dest_dir: &std::path::Path,
    base: &str,
    ext: &str,
    used: &mut std::collections::HashSet<String>,
) -> Result<PathBuf, String> {
    let dest_canon = dest_dir.canonicalize().map_err(|e| {
        format!(
            "failed to resolve export directory '{}': {e}",
            dest_dir.display()
        )
    })?;
    let mut candidate = format!("{base}.{ext}");
    let mut suffix = 1usize;
    while !used.insert(candidate.to_ascii_lowercase()) {
        candidate = format!("{base}_{suffix}.{ext}");
        suffix += 1;
    }
    let rel = std::path::Path::new(&candidate);
    let mut comps = rel.components();
    match (comps.next(), comps.next()) {
        (Some(std::path::Component::Normal(_)), None) => {}
        _ => return Err(format!("invalid export filename '{candidate}'")),
    }
    let joined = dest_canon.join(rel);
    if joined.parent() != Some(dest_canon.as_path()) {
        return Err(format!(
            "export path escapes destination directory: '{candidate}'"
        ));
    }
    Ok(joined)
}

fn push_capped_error(errors: &mut Vec<String>, msg: String) {
    if errors.len() < 50 {
        errors.push(msg);
    }
}

fn export_all_ztd_textures_to_dir(
    dict: &ZtdDictionary,
    data: &[u8],
    dest_dir: &std::path::Path,
    ext: &str,
) -> Result<ExportAllTexturesResult, String> {
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("create_dir_all failed: {e}"))?;
    let mut used = std::collections::HashSet::new();
    let mut exported = 0usize;
    let mut failed = 0usize;
    let mut bytes_written = 0u64;
    let mut errors = Vec::new();

    for (i, tex) in dict.textures.iter().enumerate() {
        let base = sanitize_texture_filename(&tex.name, &format!("tex_{i}"));
        let target = match unique_export_path(dest_dir, &base, ext, &mut used) {
            Ok(p) => p,
            Err(e) => {
                failed += 1;
                push_capped_error(&mut errors, format!("{base}: {e}"));
                continue;
            }
        };
        let encoded = if ext == "dds" {
            dict.export_dds(data, i).map_err(|e| e.to_string())
        } else {
            dict.decode_rgba(data, i)
                .and_then(|rgba| encode_png_rgba(&rgba, tex.width as u32, tex.height as u32))
                .map_err(|e| e.to_string())
        };
        match encoded {
            Ok(bytes) => {
                if let Err(e) = std::fs::write(&target, &bytes) {
                    failed += 1;
                    push_capped_error(&mut errors, format!("{base}: {e}"));
                } else {
                    exported += 1;
                    bytes_written += bytes.len() as u64;
                }
            }
            Err(e) => {
                failed += 1;
                push_capped_error(&mut errors, format!("{base}: {e}"));
            }
        }
    }

    Ok(ExportAllTexturesResult {
        exported,
        failed,
        bytes_written,
        dest_dir: dest_dir.to_string_lossy().to_string(),
        errors,
    })
}

fn export_all_ttpf_textures_to_dir(
    store: &TtpfStore,
    bcpack: Option<&BcPackTables>,
    dest_dir: &std::path::Path,
    ext: &str,
) -> Result<ExportAllTexturesResult, String> {
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("create_dir_all failed: {e}"))?;
    let texs = store.textures().map_err(|e| e.to_string())?;
    let mut used = std::collections::HashSet::new();
    let mut exported = 0usize;
    let mut failed = 0usize;
    let mut bytes_written = 0u64;
    let mut errors = Vec::new();

    for (i, tex) in texs.iter().enumerate() {
        let base = sanitize_texture_filename(&format!("0x{:016x}", tex.hash), &format!("tex_{i}"));
        let target = match unique_export_path(dest_dir, &base, ext, &mut used) {
            Ok(p) => p,
            Err(e) => {
                failed += 1;
                push_capped_error(&mut errors, format!("{base}: {e}"));
                continue;
            }
        };
        let encoded = if ext == "dds" {
            store
                .export_texture_dds(tex, bcpack)
                .map_err(|e| e.to_string())
        } else {
            store
                .decode_texture_rgba(tex, bcpack)
                .and_then(|rgba| encode_png_rgba(&rgba, tex.width, tex.height))
                .map_err(|e| e.to_string())
        };
        match encoded {
            Ok(bytes) => {
                if let Err(e) = std::fs::write(&target, &bytes) {
                    failed += 1;
                    push_capped_error(&mut errors, format!("{base}: {e}"));
                } else {
                    exported += 1;
                    bytes_written += bytes.len() as u64;
                }
            }
            Err(e) => {
                failed += 1;
                push_capped_error(&mut errors, format!("{base}: {e}"));
            }
        }
    }

    Ok(ExportAllTexturesResult {
        exported,
        failed,
        bytes_written,
        dest_dir: dest_dir.to_string_lossy().to_string(),
        errors,
    })
}

#[tauri::command]
pub async fn export_all_textures(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
    format: String,
    dest_dir: String,
) -> Result<ExportAllTexturesResult, String> {
    let ext = match format.trim().to_ascii_lowercase().as_str() {
        "png" => "png",
        "dds" => "dds",
        other => {
            return Err(format!(
                "Unsupported export format '{other}' (use 'png' or 'dds')."
            ))
        }
    };
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let bcpack = state.bcpack_tables_for(&prof);
    let dest = PathBuf::from(dest_dir.trim());

    tokio::task::spawn_blocking(move || {
        if archive_virtual_path.to_ascii_lowercase().ends_with(".ttpf") {
            let store = if let Some(staged) = load_staged_ttpf_payload(&pdir, &archive_virtual_path)
            {
                TtpfStore::from_bytes(staged).map_err(|e| e.to_string())?
            } else {
                let segs = safe_virtual_rel_path(&archive_virtual_path)?;
                let mut ttpf_path = prof.game_dir.clone();
                for seg in segs {
                    ttpf_path.push(seg);
                }
                let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
                TtpfStore::open(&contained).map_err(|e| e.to_string())?
            };
            return export_all_ttpf_textures_to_dir(
                &store,
                bcpack.as_ref().map(|(_, t)| t.as_ref()),
                &dest,
                ext,
            );
        }

        let hash64 = u64::from_str_radix(
            entry_name64_hex
                .trim_start_matches("0x")
                .trim_start_matches("0X"),
            16,
        )
        .map_err(|e| format!("invalid hash64: {e}"))?;
        let archive = open_nested_chain(&prof.game_dir, &archive_virtual_path, keys.as_ref())?;
        let entry = archive
            .entries()
            .iter()
            .find(|e| e.name64 == hash64 && e.location.type_id == type_id)
            .or_else(|| archive.find_entry_by_name64(hash64))
            .ok_or_else(|| {
                format!("entry {entry_name64_hex} not found in {archive_virtual_path}")
            })?;
        let (data, staged_v_sz) = if let Some((staged, sv)) = load_staged_payload_with_meta(
            &pdir,
            &archive_virtual_path,
            hash64,
            entry.location.type_id,
        ) {
            (staged, sv)
        } else {
            (
                archive
                    .read_entry(entry, keys.as_ref())
                    .map_err(|e| e.to_string())?,
                None,
            )
        };
        let v_sz = staged_v_sz
            .map(|v| (v & 0x7FFF_FFF0) as usize)
            .unwrap_or_else(|| {
                entry
                    .location
                    .virtual_word
                    .map(|w| (w & 0x7FFF_FFF0) as usize)
                    .unwrap_or(0)
            });
        let dict = ZtdDictionary::parse(&data, v_sz).map_err(|e| e.to_string())?;
        export_all_ztd_textures_to_dir(&dict, &data, &dest, ext)
    })
    .await
    .map_err(|e| format!("export worker panicked: {e}"))?
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ExportAllAudioResult {
    pub exported: usize,
    pub failed: usize,
    pub skipped: usize,
    pub dest_dir: String,
    pub warnings: Vec<String>,
}

fn export_all_awc_streams_to_dir(
    awc: &AwcContainer,
    dest_dir: &std::path::Path,
) -> Result<ExportAllAudioResult, String> {
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("failed to create export directory: {e}"))?;
    let mut exported = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut warnings = Vec::new();
    let mut used = std::collections::HashSet::new();

    for summary in awc.summaries() {
        match awc.export_stream(summary.index) {
            Ok((bytes, ext)) => {
                let safe_ext: String = if !ext.is_empty()
                    && ext.len() <= 8
                    && ext.chars().all(|c| c.is_ascii_alphanumeric())
                {
                    ext.to_ascii_lowercase()
                } else {
                    "bin".to_string()
                };
                let base = format!("stream_{:03}_0x{:08x}", summary.index, summary.id);
                let target =
                    unique_export_path(dest_dir, &base, &safe_ext, &mut used).and_then(|p| match p
                        .symlink_metadata()
                    {
                        Ok(m) if m.file_type().is_symlink() => {
                            Err(format!("refusing to overwrite symlink '{}'", p.display()))
                        }
                        _ => Ok(p),
                    });
                match target {
                    Ok(contained) => match std::fs::write(&contained, &bytes) {
                        Ok(()) => exported += 1,
                        Err(e) => {
                            failed += 1;
                            warnings.push(format!("stream #{}: write failed: {e}", summary.index));
                        }
                    },
                    Err(e) => {
                        failed += 1;
                        warnings.push(format!("stream #{}: {e}", summary.index));
                    }
                }
            }
            Err(vicevi_assets::AssetError::Unverified(msg)) => {
                skipped += 1;
                warnings.push(format!("stream #{}: skipped ({msg})", summary.index));
            }
            Err(e) => {
                let msg = e.to_string();
                let lower = msg.to_ascii_lowercase();
                if lower.contains("fourier")
                    || lower.contains("xma")
                    || lower.contains("unsupported")
                {
                    skipped += 1;
                    warnings.push(format!("stream #{}: skipped ({msg})", summary.index));
                } else {
                    failed += 1;
                    warnings.push(format!("stream #{}: {msg}", summary.index));
                }
            }
        }
    }

    Ok(ExportAllAudioResult {
        exported,
        failed,
        skipped,
        dest_dir: dest_dir.display().to_string(),
        warnings,
    })
}

fn read_awc_bytes(
    prof: &vicevi_index::GameProfile,
    pdir: &std::path::Path,
    db_path: &std::path::Path,
    keys: &dyn vicevi_crypto::KeyProvider,
    archive_virtual_path: &str,
    entry_name64_hex: &str,
    type_id: u8,
) -> Result<Vec<u8>, String> {
    if archive_virtual_path == LOOSE_FILES_ARCHIVE {
        let (rel_path, disk_path) =
            resolve_loose_disk_path(db_path, &prof.game_dir, entry_name64_hex, None)?;
        let h64 = name64(&rel_path);
        return if let Some(staged) = load_staged_payload(pdir, LOOSE_FILES_ARCHIVE, h64, 0xFF) {
            Ok(staged)
        } else {
            std::fs::read(&disk_path).map_err(|e| e.to_string())
        };
    }

    let hash64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;
    let archive = open_nested_chain(&prof.game_dir, archive_virtual_path, keys)?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == hash64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(hash64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found in {archive_virtual_path}"))?;
    if let Some(staged) =
        load_staged_payload(pdir, archive_virtual_path, hash64, entry.location.type_id)
    {
        Ok(staged)
    } else {
        archive.read_entry(entry, keys).map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub fn export_audio_stream(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
    stream_index: usize,
) -> Result<ExportedAudioStream, String> {
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let data = read_awc_bytes(
        &prof,
        &pdir,
        &db_path,
        keys.as_ref(),
        &archive_virtual_path,
        &entry_name64_hex,
        type_id,
    )?;
    let awc = AwcContainer::parse(data).map_err(|e| e.to_string())?;
    let (bytes, ext) = awc.export_stream(stream_index).map_err(|e| e.to_string())?;
    let mime = match ext {
        "wav" => "audio/wav",
        "opus" => "audio/ogg; codecs=opus",
        _ => "application/octet-stream",
    };
    Ok(ExportedAudioStream {
        ext: ext.to_string(),
        mime: mime.to_string(),
        data_base64: base64_encode(&bytes),
    })
}

#[tauri::command]
pub async fn export_all_audio_streams(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
    dest_dir: String,
) -> Result<ExportAllAudioResult, String> {
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let dest = PathBuf::from(dest_dir.trim());
    tokio::task::spawn_blocking(move || {
        let data = read_awc_bytes(
            &prof,
            &pdir,
            &db_path,
            keys.as_ref(),
            &archive_virtual_path,
            &entry_name64_hex,
            type_id,
        )?;
        let awc = AwcContainer::parse(data).map_err(|e| e.to_string())?;
        export_all_awc_streams_to_dir(&awc, &dest)
    })
    .await
    .map_err(|e| format!("audio export worker panicked: {e}"))?
}

#[tauri::command]
pub fn find_entry(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: Option<u8>,
) -> Result<Option<EntryRow>, String> {
    let (_, _, db_path) = state.profile(&profile_id)?;
    if !db_path.exists() {
        return Ok(None);
    }
    let db = IndexDb::open(&db_path).map_err(|e| e.to_string())?;
    if let Some(row) = db
        .find_entry_by_archive_and_hash(
            &archive_virtual_path,
            &entry_name64_hex,
            type_id.map(i64::from),
        )
        .map_err(|e| e.to_string())?
    {
        return Ok(Some(row));
    }
    if archive_virtual_path.to_ascii_lowercase().ends_with(".ttpf") {
        if let Ok(rows) = db.list_entries_in_archive(&archive_virtual_path, 1, 0) {
            if let Some(first) = rows.into_iter().next() {
                return Ok(Some(first));
            }
        }
        if let Ok(Some(arch)) = db.lookup_archive(&archive_virtual_path) {
            let fname = arch
                .virtual_path
                .rsplit('/')
                .next()
                .unwrap_or(&arch.virtual_path)
                .to_string();
            return Ok(Some(EntryRow {
                id: -arch.id.abs().max(1),
                archive_id: arch.id,
                archive_path: arch.virtual_path.clone(),
                entry_index: 0,
                virtual_path: arch.virtual_path.clone(),
                display_name: fname,
                extension: Some("ttpf".into()),
                name64_hex: format!("0x{:016x}", name64(&arch.virtual_path)),
                joaat_hex: None,
                type_id: 0xFF,
                asset_kind: "texture_store".into(),
                spec_coverage: "verified".into(),
                storage_form: "loose_file".into(),
                stored_size: arch.file_size,
                decoded_size: arch.file_size,
                is_encrypted: false,
                is_nested_rpf: false,
                name_source: "disk".into(),
            }));
        }
    }
    Ok(None)
}

#[tauri::command]
pub fn exit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn reveal_in_file_manager(
    state: State<'_, AppState>,
    profile_id: String,
    target_kind: String,
    archive_virtual_path: Option<String>,
    entry_name64_hex: Option<String>,
    type_id: Option<u8>,
) -> Result<String, String> {
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    let target_path: PathBuf = match target_kind.as_str() {
        "game_dir" => prof.game_dir.clone(),
        "mods_dir" => {
            let mods_dir = pdir.join("mods");
            std::fs::create_dir_all(&mods_dir)
                .map_err(|e| format!("failed to prepare mods directory: {e}"))?;
            ensure_within_dir(&pdir, &mods_dir)?
        }
        "archive" => {
            let vpath = archive_virtual_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "archive_virtual_path is required".to_string())?;
            if vpath == LOOSE_FILES_ARCHIVE {
                if let Some(hex_opt) = entry_name64_hex
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    resolve_loose_disk_path(&db_path, &prof.game_dir, hex_opt, None)?.1
                } else {
                    prof.game_dir.clone()
                }
            } else {
                let outer = resolve_outer_archive_rel_path(vpath);
                let segs = safe_virtual_rel_path(&outer)?;
                let mut candidate = prof.game_dir.clone();
                for seg in segs {
                    candidate.push(seg);
                }
                ensure_within_dir(&prof.game_dir, &candidate)?
            }
        }
        "staged" => {
            let vpath = archive_virtual_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "archive_virtual_path is required".to_string())?;
            let hash64 = entry_name64_hex
                .as_deref()
                .and_then(|h| {
                    u64::from_str_radix(h.trim_start_matches("0x").trim_start_matches("0X"), 16)
                        .ok()
                })
                .unwrap_or(0);
            let tid = type_id.unwrap_or(0);
            let id = format!("0x{hash64:016x}_t{tid}");
            let is_ttpf = vpath.to_ascii_lowercase().ends_with(".ttpf");
            let ttpf_id = is_ttpf.then(|| {
                let (th, ttid) = ttpf_staged_key(vpath);
                format!("0x{th:016x}_t{ttid}")
            });
            let ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
            let ch = ws
                .state
                .changes
                .iter()
                .find(|c| {
                    c.archive_rel_path == vpath
                        && (c.id == id
                            || ttpf_id.as_deref() == Some(c.id.as_str())
                            || (is_ttpf && c.id == "0x0000000000000000_t0"))
                })
                .ok_or_else(|| "no staged sandbox file found for this entry".to_string())?;
            ensure_within_dir(&pdir, &ch.staged_file)?
        }
        other => return Err(format!("unsupported reveal target '{other}'")),
    };

    if !target_path.is_file() && !target_path.is_dir() {
        return Err(format!(
            "target path does not exist: {}",
            target_path.display()
        ));
    }
    let open_target = target_path;

    #[cfg(target_os = "windows")]
    {
        if open_target.is_file() {
            std::process::Command::new("explorer")
                .arg(format!("/select,{}", open_target.display()))
                .spawn()
                .map_err(|e| format!("Failed to open Windows Explorer: {e}"))?;
        } else {
            std::process::Command::new("explorer")
                .arg(&open_target)
                .spawn()
                .map_err(|e| format!("Failed to open Windows Explorer: {e}"))?;
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        if open_target.is_file() {
            cmd.arg("-R");
        }
        cmd.arg(&open_target)
            .spawn()
            .map_err(|e| format!("Failed to open Finder: {e}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = if open_target.is_file() {
            open_target.parent().unwrap_or(&open_target)
        } else {
            &open_target
        };
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("Failed to open file manager: {e}"))?;
    }

    Ok(open_target.display().to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallMode {
    WindowsNsis,
    WindowsMsi,
    WindowsPortable,
    LinuxAppImage,
    LinuxDeb,
    LinuxPortable,
    MacosApp,
    MacosPortable,
}

impl InstallMode {
    pub fn supports_silent_self_update(&self) -> bool {
        matches!(
            self,
            Self::WindowsNsis
                | Self::WindowsMsi
                | Self::WindowsPortable
                | Self::LinuxAppImage
                | Self::LinuxPortable
                | Self::MacosPortable
        )
    }
}

#[cfg(any(target_os = "windows", test))]
fn detect_windows_install_mode(exe_path: &std::path::Path) -> InstallMode {
    if exe_path
        .parent()
        .is_some_and(|d| d.join("uninstall.exe").is_file() || d.join("uninst.exe").is_file())
    {
        return InstallMode::WindowsNsis;
    }
    let norm = exe_path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if norm.contains("/appdata/local/vicevi/") {
        InstallMode::WindowsNsis
    } else if norm.contains("/program files/") || norm.contains("/program files (x86)/") {
        InstallMode::WindowsMsi
    } else {
        InstallMode::WindowsPortable
    }
}

#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn detect_linux_install_mode(
    exe_path: &std::path::Path,
    appimage_env: Option<&str>,
) -> InstallMode {
    if appimage_env.is_some_and(|v| !v.trim().is_empty()) {
        InstallMode::LinuxAppImage
    } else if exe_path.starts_with("/usr/") || exe_path.starts_with("/opt/") {
        InstallMode::LinuxDeb
    } else {
        InstallMode::LinuxPortable
    }
}

#[cfg(any(target_os = "macos", test))]
fn detect_macos_install_mode(exe_path: &std::path::Path) -> InstallMode {
    let norm = exe_path.to_string_lossy();
    if norm.contains(".app/Contents/MacOS/") {
        InstallMode::MacosApp
    } else {
        InstallMode::MacosPortable
    }
}

fn detect_current_install_mode() -> InstallMode {
    let exe_path = std::env::current_exe().unwrap_or_default();
    #[cfg(target_os = "windows")]
    {
        detect_windows_install_mode(&exe_path)
    }
    #[cfg(target_os = "macos")]
    {
        detect_macos_install_mode(&exe_path)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let appimage = std::env::var("APPIMAGE").ok();
        detect_linux_install_mode(&exe_path, appimage.as_deref())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApplyStrategy {
    WindowsNsisSilent,
    WindowsMsiPassive,
    WindowsPortableSwap,
    UnixSelfSwap,
    OpenPackageFallback,
}

fn determine_apply_strategy(mode: InstallMode, asset_filename: &str) -> ApplyStrategy {
    let low = asset_filename.to_ascii_lowercase();
    match mode {
        InstallMode::WindowsNsis | InstallMode::WindowsMsi | InstallMode::WindowsPortable => {
            if low.ends_with("-setup.exe") {
                ApplyStrategy::WindowsNsisSilent
            } else if low.ends_with(".msi") {
                ApplyStrategy::WindowsMsiPassive
            } else if low.ends_with(".exe") {
                ApplyStrategy::WindowsPortableSwap
            } else {
                ApplyStrategy::OpenPackageFallback
            }
        }
        InstallMode::LinuxAppImage | InstallMode::LinuxPortable | InstallMode::MacosPortable => {
            if low.ends_with(".deb") || low.ends_with(".dmg") {
                ApplyStrategy::OpenPackageFallback
            } else {
                ApplyStrategy::UnixSelfSwap
            }
        }
        InstallMode::LinuxDeb | InstallMode::MacosApp => ApplyStrategy::OpenPackageFallback,
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub status: String, // "up_to_date" | "update_available" | "not_configured" | "not_found" | "error"
    pub message: String,
    pub release_name: Option<String>,
    pub release_notes: Option<String>,
    pub published_at: Option<String>,
    pub release_url: Option<String>,
    pub download_url: Option<String>,
    pub download_name: Option<String>,
    pub checksums_url: Option<String>,
    pub is_official_repo: bool,
    pub checked_repo: Option<String>,
    pub install_mode: InstallMode,
    pub auto_apply_supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PendingUpdate {
    pub version: String,
    pub current_version: String,
    pub file_path: String,
    pub file_name: String,
    pub sha256: String,
    pub bytes_written: u64,
    pub install_mode: InstallMode,
    pub auto_apply_supported: bool,
    pub release_notes: Option<String>,
    pub release_url: Option<String>,
    pub downloaded_at: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AutoUpdateOutcome {
    pub status: String, // "ready" | "up_to_date" | "not_official_build" | "no_asset" | "busy" | "error"
    pub message: String,
    pub install_mode: InstallMode,
    pub pending: Option<PendingUpdate>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ApplyUpdateResult {
    pub restarting: bool,
    pub action: String,
    pub message: String,
}

static AUTO_UPDATE_RUNNING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

struct AutoUpdateLockGuard;

impl AutoUpdateLockGuard {
    fn try_acquire() -> Option<Self> {
        AUTO_UPDATE_RUNNING
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
            )
            .ok()
            .map(|_| Self)
    }
}

impl Drop for AutoUpdateLockGuard {
    fn drop(&mut self) {
        AUTO_UPDATE_RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

fn validate_github_repo(raw: &str) -> Result<String, String> {
    let mut s = raw.trim();
    if let Some(rest) = s.strip_prefix("https://github.com/") {
        s = rest;
    } else if let Some(rest) = s.strip_prefix("http://github.com/") {
        s = rest;
    }
    s = s.trim_end_matches('/');
    if let Some(rest) = s.strip_suffix(".git") {
        s = rest;
    }
    let parts: Vec<&str> = s.split('/').collect();
    if parts.len() != 2 {
        return Err("Invalid repository format. Use 'owner/repo'.".into());
    }
    for part in &parts {
        if part.is_empty()
            || *part == "."
            || *part == ".."
            || !part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            return Err("Invalid repository name. Use 'owner/repo'.".into());
        }
    }
    Ok(format!("{}/{}", parts[0], parts[1]))
}

fn parse_semver(s: &str) -> Option<(u64, u64, u64, bool)> {
    let trimmed = s.trim().trim_start_matches(['v', 'V']);
    let (core, is_prerelease) = match trimmed.split_once('-') {
        Some((c, _)) => (c, true),
        None => (trimmed, false),
    };
    let core = core.split_once('+').map(|(c, _)| c).unwrap_or(core);
    let mut parts = core.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = parts.next()?.parse().ok()?;
    let patch: u64 = match parts.next() {
        Some(p) => p.parse().ok()?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, is_prerelease))
}

fn is_newer_semver(current: &str, latest: &str) -> bool {
    let (Some((cm, cn, cp, cpre)), Some((lm, ln, lp, lpre))) =
        (parse_semver(current), parse_semver(latest))
    else {
        return false;
    };
    match (lm, ln, lp).cmp(&(cm, cn, cp)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => cpre && !lpre,
    }
}

fn is_ignorable_release_asset(low: &str) -> bool {
    low == "sha256sums.txt" || low.ends_with(".txt") || low.ends_with(".sig")
}

fn pick_platform_asset_for_mode(
    assets: &[(String, String)],
    mode: InstallMode,
) -> Option<(String, String)> {
    let find_matching = |pred: fn(&str) -> bool| -> Option<(String, String)> {
        assets
            .iter()
            .find(|(n, _)| {
                let low = n.to_ascii_lowercase();
                !is_ignorable_release_asset(&low) && pred(&low)
            })
            .map(|(n, u)| (n.clone(), u.clone()))
    };

    match mode {
        InstallMode::WindowsNsis => find_matching(|l| l.ends_with("-setup.exe"))
            .or_else(|| find_matching(|l| l.ends_with(".msi")))
            .or_else(|| find_matching(|l| l.contains("windows") && l.ends_with(".exe"))),
        InstallMode::WindowsMsi => find_matching(|l| l.ends_with(".msi"))
            .or_else(|| find_matching(|l| l.ends_with("-setup.exe")))
            .or_else(|| find_matching(|l| l.contains("windows") && l.ends_with(".exe"))),
        InstallMode::WindowsPortable => find_matching(|l| {
            l.contains("windows") && l.ends_with(".exe") && !l.ends_with("-setup.exe")
        })
        .or_else(|| find_matching(|l| l.ends_with("-setup.exe")))
        .or_else(|| find_matching(|l| l.ends_with(".msi"))),
        InstallMode::LinuxAppImage => find_matching(|l| l.ends_with(".appimage"))
            .or_else(|| {
                find_matching(|l| {
                    l.contains("linux") && !l.ends_with(".deb") && !l.ends_with(".rpm")
                })
            })
            .or_else(|| find_matching(|l| l.ends_with(".deb"))),
        InstallMode::LinuxDeb => find_matching(|l| l.ends_with(".deb"))
            .or_else(|| find_matching(|l| l.ends_with(".appimage")))
            .or_else(|| find_matching(|l| l.contains("linux") && !l.ends_with(".rpm"))),
        InstallMode::LinuxPortable => find_matching(|l| {
            l.contains("linux")
                && !l.ends_with(".appimage")
                && !l.ends_with(".deb")
                && !l.ends_with(".rpm")
        })
        .or_else(|| find_matching(|l| l.ends_with(".appimage")))
        .or_else(|| find_matching(|l| l.ends_with(".deb"))),
        InstallMode::MacosApp => find_matching(|l| l.ends_with(".dmg"))
            .or_else(|| find_matching(|l| l.contains("macos"))),
        InstallMode::MacosPortable => {
            find_matching(|l| l.contains("macos") && !l.ends_with(".dmg"))
                .or_else(|| find_matching(|l| l.ends_with(".dmg")))
        }
    }
}

#[cfg(test)]
fn pick_platform_asset(assets: &[(String, String)]) -> Option<(String, String)> {
    pick_platform_asset_for_mode(assets, detect_current_install_mode())
}

fn truncate_notes(notes: &str, max_chars: usize) -> String {
    let trimmed = notes.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars).collect();
    out.push('…');
    out
}

#[derive(serde::Deserialize)]
struct GitHubReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(serde::Deserialize)]
struct GitHubLatestRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    published_at: Option<String>,
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubReleaseAsset>,
}

fn official_update_repo() -> Option<String> {
    option_env!("VICEVI_UPDATE_REPO").and_then(|raw| validate_github_repo(raw).ok())
}

fn empty_update_result(
    current_version: String,
    status: &str,
    message: String,
    checked_repo: Option<String>,
    is_official_repo: bool,
    install_mode: InstallMode,
) -> UpdateCheckResult {
    UpdateCheckResult {
        current_version,
        latest_version: None,
        update_available: false,
        status: status.into(),
        message,
        release_name: None,
        release_notes: None,
        published_at: None,
        release_url: None,
        download_url: None,
        download_name: None,
        checksums_url: None,
        is_official_repo,
        checked_repo,
        install_mode,
        auto_apply_supported: install_mode.supports_silent_self_update(),
    }
}

async fn check_for_updates_inner(
    repo: Option<String>,
    mode: InstallMode,
) -> Result<UpdateCheckResult, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let official = official_update_repo();
    let raw_repo = repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(option_env!("VICEVI_UPDATE_REPO"));

    let Some(raw) = raw_repo else {
        return Ok(empty_update_result(
            current_version,
            "not_configured",
            "Enter a public GitHub release repository (owner/repo) to check for updates.".into(),
            None,
            false,
            mode,
        ));
    };

    let owner_repo = match validate_github_repo(raw) {
        Ok(r) => r,
        Err(msg) => {
            return Ok(empty_update_result(
                current_version,
                "error",
                msg,
                None,
                false,
                mode,
            ));
        }
    };
    let is_official = official
        .as_deref()
        .is_some_and(|off| off.eq_ignore_ascii_case(&owner_repo));

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("ViceVI/{current_version}"))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let api_url = format!("https://api.github.com/repos/{owner_repo}/releases/latest");
    let resp = match client
        .get(&api_url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return Ok(empty_update_result(
                current_version,
                "error",
                format!("Network error while checking updates: {e}"),
                Some(owner_repo),
                is_official,
                mode,
            ));
        }
    };

    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(empty_update_result(
            current_version,
            "not_found",
            format!(
                "No public release found for '{owner_repo}' (the repository may be private or have no releases yet)."
            ),
            Some(owner_repo),
            is_official,
            mode,
        ));
    }
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS
    {
        return Ok(empty_update_result(
            current_version,
            "error",
            "GitHub API rate limit reached. Please try again later.".into(),
            Some(owner_repo),
            is_official,
            mode,
        ));
    }
    if !status.is_success() {
        return Ok(empty_update_result(
            current_version,
            "error",
            format!("GitHub returned HTTP {}.", status.as_u16()),
            Some(owner_repo),
            is_official,
            mode,
        ));
    }

    if let Some(len) = resp.content_length() {
        if len > MAX_UPDATE_RESPONSE_BYTES as u64 {
            return Ok(empty_update_result(
                current_version,
                "error",
                "Release metadata response exceeded safety size limit.".into(),
                Some(owner_repo),
                is_official,
                mode,
            ));
        }
    }

    let body_bytes = match resp.bytes().await {
        Ok(b) if b.len() <= MAX_UPDATE_RESPONSE_BYTES => b,
        Ok(_) => {
            return Ok(empty_update_result(
                current_version,
                "error",
                "Release metadata response exceeded safety size limit.".into(),
                Some(owner_repo),
                is_official,
                mode,
            ));
        }
        Err(e) => {
            return Ok(empty_update_result(
                current_version,
                "error",
                format!("Network error reading GitHub release metadata: {e}"),
                Some(owner_repo),
                is_official,
                mode,
            ));
        }
    };

    let release: GitHubLatestRelease = match serde_json::from_slice(&body_bytes) {
        Ok(r) => r,
        Err(e) => {
            return Ok(empty_update_result(
                current_version,
                "error",
                format!("Invalid release metadata returned by GitHub: {e}"),
                Some(owner_repo),
                is_official,
                mode,
            ));
        }
    };

    let latest_clean = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    let update_available = is_newer_semver(&current_version, &release.tag_name);
    let asset_pairs: Vec<(String, String)> = release
        .assets
        .iter()
        .filter(|a| validate_release_url(&a.browser_download_url).is_ok())
        .map(|a| (a.name.clone(), a.browser_download_url.clone()))
        .collect();
    let picked = pick_platform_asset_for_mode(&asset_pairs, mode);
    let checksums_url = asset_pairs
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|(_, u)| u.clone());
    let safe_release_url = release.html_url.filter(|u| validate_release_url(u).is_ok());
    let auto_apply_supported = picked
        .as_ref()
        .map(|(n, _)| determine_apply_strategy(mode, n) != ApplyStrategy::OpenPackageFallback)
        .unwrap_or_else(|| mode.supports_silent_self_update());
    let message = if update_available {
        format!("Update available: v{latest_clean} (installed: v{current_version}).")
    } else {
        format!("ViceVI v{current_version} is up to date (latest: v{latest_clean}).")
    };

    Ok(UpdateCheckResult {
        current_version,
        latest_version: Some(latest_clean),
        update_available,
        status: if update_available {
            "update_available".into()
        } else {
            "up_to_date".into()
        },
        message,
        release_name: release.name,
        release_notes: release.body.map(|b| truncate_notes(&b, 600)),
        published_at: release.published_at,
        release_url: safe_release_url,
        download_name: picked.as_ref().map(|(n, _)| n.clone()),
        download_url: picked.map(|(_, u)| u),
        checksums_url,
        is_official_repo: is_official,
        checked_repo: Some(owner_repo),
        install_mode: mode,
        auto_apply_supported,
    })
}

#[tauri::command]
pub async fn check_for_updates(repo: Option<String>) -> Result<UpdateCheckResult, String> {
    check_for_updates_inner(repo, detect_current_install_mode()).await
}

fn validate_release_url(url: &str) -> Result<(), String> {
    if url.len() > 512 {
        return Err("Release URL exceeds maximum allowed length.".into());
    }
    let Some(rest) = url.strip_prefix("https://github.com/") else {
        return Err("Only clean https://github.com/ release URLs can be opened.".into());
    };
    if url.contains('?')
        || url.contains('#')
        || url.contains('\\')
        || url.contains('@')
        || url.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || !c.is_ascii()
                || matches!(
                    c,
                    '"' | '\'' | ',' | '&' | ';' | '`' | '<' | '>' | '|' | '$' | '(' | ')'
                )
        })
    {
        return Err("Release URL contains disallowed characters.".into());
    }
    let segs: Vec<&str> = rest.split('/').collect();
    // Require https://github.com/<owner>/<repo>/releases...
    if segs.len() < 3 || segs[2] != "releases" {
        return Err("Only GitHub /releases URLs can be opened.".into());
    }
    for seg in &segs {
        if seg.is_empty() || *seg == "." || *seg == ".." {
            return Err("Release URL contains invalid path segment.".into());
        }
    }
    Ok(())
}

fn validate_official_download_url(url: &str, official_repo: &str) -> Result<(), String> {
    validate_release_url(url)?;
    let expected_prefix = format!("https://github.com/{official_repo}/releases/download/");
    if !url
        .to_ascii_lowercase()
        .starts_with(&expected_prefix.to_ascii_lowercase())
    {
        return Err(format!(
            "Refusing in-app update download: URL does not belong to official release repository '{official_repo}'."
        ));
    }
    Ok(())
}

fn sanitize_asset_filename(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 160
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(format!("Invalid release asset filename '{trimmed}'."));
    }
    Ok(trimmed.to_string())
}

fn parse_sha256sums(contents: &str, target_filename: &str) -> Option<String> {
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(raw_name) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let clean_name = raw_name.trim_start_matches('*').trim_start_matches("./");
        if clean_name == target_filename {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn github_cdn_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Too many redirects while downloading release asset.");
        }
        let url = attempt.url();
        let is_https = url.scheme() == "https";
        let allowed_host = matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "objects.githubusercontent.com"
                    | "release-assets.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        );
        if is_https && allowed_host {
            attempt.follow()
        } else {
            attempt.error("Refused redirect outside official HTTPS GitHub release CDN hosts.")
        }
    })
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct VerifiedUpdateDownload {
    pub file_path: String,
    pub file_name: String,
    pub sha256: String,
    pub bytes_written: u64,
}

const PENDING_UPDATE_META_FILE: &str = "pending-update.json";

fn updates_cache_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .app_cache_dir()
        .map_err(|e| format!("failed to resolve app cache dir: {e}"))?;
    let dir = base.join("updates");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("failed to create updates cache dir: {e}"))?;
    Ok(dir)
}

fn pending_update_meta_path(cache_dir: &std::path::Path) -> PathBuf {
    cache_dir.join(PENDING_UPDATE_META_FILE)
}

fn save_pending_update(cache_dir: &std::path::Path, pending: &PendingUpdate) -> Result<(), String> {
    let meta_path = pending_update_meta_path(cache_dir);
    let tmp_path = cache_dir.join(format!("{PENDING_UPDATE_META_FILE}.tmp"));
    let json = serde_json::to_vec_pretty(pending)
        .map_err(|e| format!("Failed to serialize pending update metadata: {e}"))?;
    std::fs::write(&tmp_path, &json)
        .map_err(|e| format!("Failed to write pending update metadata: {e}"))?;
    if let Err(e) = std::fs::rename(&tmp_path, &meta_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("Failed to commit pending update metadata: {e}"));
    }
    Ok(())
}

fn clear_stale_update_files(cache_dir: &std::path::Path, keep_filename: Option<&str>) {
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == PENDING_UPDATE_META_FILE {
            continue;
        }
        if keep_filename.is_some_and(|keep| keep == name_str.as_ref()) {
            continue;
        }
        let _ = std::fs::remove_file(&path);
    }
}

fn load_valid_pending_update(
    cache_dir: &std::path::Path,
    current_version: &str,
) -> Option<PendingUpdate> {
    let meta_path = pending_update_meta_path(cache_dir);
    if !meta_path.is_file() {
        return None;
    }
    let meta_bytes = read_bounded_file(&meta_path, MAX_UPDATE_RESPONSE_BYTES as u64).ok()?;
    let pending: PendingUpdate = match serde_json::from_slice(&meta_bytes) {
        Ok(p) => p,
        Err(_) => {
            let _ = std::fs::remove_file(&meta_path);
            return None;
        }
    };

    // Automatic post-upgrade cleanup if current version is already >= pending version.
    if !is_newer_semver(current_version, &pending.version) {
        let _ = std::fs::remove_file(&meta_path);
        clear_stale_update_files(cache_dir, None);
        return None;
    }

    let contained = match ensure_within_dir(cache_dir, &PathBuf::from(&pending.file_path)) {
        Ok(p) => p,
        Err(_) => {
            let _ = std::fs::remove_file(&meta_path);
            return None;
        }
    };
    let bytes = match read_bounded_file(&contained, MAX_UPDATE_DOWNLOAD_BYTES) {
        Ok(b) => b,
        Err(_) => {
            let _ = std::fs::remove_file(&contained);
            let _ = std::fs::remove_file(&meta_path);
            return None;
        }
    };
    let actual_sha = hex::encode(Sha256::digest(&bytes));
    if actual_sha != pending.sha256.trim().to_ascii_lowercase() {
        let _ = std::fs::remove_file(&contained);
        let _ = std::fs::remove_file(&meta_path);
        return None;
    }

    Some(pending)
}

async fn download_and_verify_update_inner(
    cache_dir: &std::path::Path,
    official_repo: &str,
    download_url: &str,
    asset_name: &str,
    checksums_url: &str,
) -> Result<VerifiedUpdateDownload, String> {
    validate_official_download_url(download_url, official_repo)?;
    validate_official_download_url(checksums_url, official_repo)?;
    let safe_name = sanitize_asset_filename(asset_name)?;

    let current_version = env!("CARGO_PKG_VERSION");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .redirect(github_cdn_redirect_policy())
        .user_agent(format!("ViceVI/{current_version}"))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    // 1. Download and parse mandatory SHA256SUMS.txt first.
    let sums_resp = client
        .get(checksums_url)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch SHA256SUMS.txt: {e}"))?;
    if !sums_resp.status().is_success() {
        return Err(format!(
            "Failed to fetch SHA256SUMS.txt (HTTP {}). Refusing unverified update.",
            sums_resp.status().as_u16()
        ));
    }
    let sums_bytes = sums_resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read SHA256SUMS.txt: {e}"))?;
    if sums_bytes.len() > MAX_UPDATE_RESPONSE_BYTES {
        return Err("SHA256SUMS.txt exceeded safety size limit.".into());
    }
    let sums_text = String::from_utf8(sums_bytes.to_vec())
        .map_err(|_| "SHA256SUMS.txt is not valid UTF-8.".to_string())?;
    let expected_sha256 = parse_sha256sums(&sums_text, &safe_name).ok_or_else(|| {
        format!("SHA256SUMS.txt does not contain a valid SHA-256 entry for '{safe_name}'. Refusing download.")
    })?;

    // 2. Download installer into <app_cache_dir>/updates/<safe_name> while hashing.
    let target_path = cache_dir.join(&safe_name);
    let _ = std::fs::remove_file(&target_path);

    let mut asset_resp = client
        .get(download_url)
        .send()
        .await
        .map_err(|e| format!("Failed to download update installer: {e}"))?;
    if !asset_resp.status().is_success() {
        return Err(format!(
            "Update download failed with HTTP {}.",
            asset_resp.status().as_u16()
        ));
    }
    if let Some(cl) = asset_resp.content_length() {
        if cl > MAX_UPDATE_DOWNLOAD_BYTES {
            return Err("Update installer exceeds 256 MiB safety cap.".into());
        }
    }

    let mut file = std::fs::File::create(&target_path)
        .map_err(|e| format!("Failed to create update file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut total_written = 0u64;
    use std::io::Write;

    while let Some(chunk) = asset_resp.chunk().await.map_err(|e| {
        let _ = std::fs::remove_file(&target_path);
        format!("Network error while downloading update: {e}")
    })? {
        total_written = total_written.saturating_add(chunk.len() as u64);
        if total_written > MAX_UPDATE_DOWNLOAD_BYTES {
            drop(file);
            let _ = std::fs::remove_file(&target_path);
            return Err("Update installer exceeded 256 MiB safety cap; deleted.".into());
        }
        hasher.update(&chunk);
        if let Err(e) = file.write_all(&chunk) {
            drop(file);
            let _ = std::fs::remove_file(&target_path);
            return Err(format!("Failed writing update file: {e}"));
        }
    }
    file.flush()
        .map_err(|e| format!("Failed flushing update file: {e}"))?;
    drop(file);

    // 3. Enforce exact SHA-256 integrity match — delete immediately on mismatch.
    let actual_sha256 = hex::encode(hasher.finalize());
    if actual_sha256 != expected_sha256 {
        let _ = std::fs::remove_file(&target_path);
        return Err(format!(
            "SHA-256 mismatch for '{safe_name}'! Expected {expected_sha256}, got {actual_sha256}. File deleted."
        ));
    }

    Ok(VerifiedUpdateDownload {
        file_path: target_path.display().to_string(),
        file_name: safe_name,
        sha256: actual_sha256,
        bytes_written: total_written,
    })
}

#[tauri::command]
pub async fn download_and_verify_update(
    app: AppHandle,
    download_url: String,
    asset_name: String,
    checksums_url: String,
) -> Result<VerifiedUpdateDownload, String> {
    let official_repo = official_update_repo().ok_or_else(|| {
        "In-app verified downloads are enabled only in official release builds (VICEVI_UPDATE_REPO unset).".to_string()
    })?;
    let cache_dir = updates_cache_dir(&app)?;
    download_and_verify_update_inner(
        &cache_dir,
        &official_repo,
        &download_url,
        &asset_name,
        &checksums_url,
    )
    .await
}

#[tauri::command]
pub fn get_pending_update(app: AppHandle) -> Result<Option<PendingUpdate>, String> {
    let cache_dir = updates_cache_dir(&app)?;
    Ok(load_valid_pending_update(
        &cache_dir,
        env!("CARGO_PKG_VERSION"),
    ))
}

#[tauri::command]
pub async fn auto_check_and_download_update(app: AppHandle) -> Result<AutoUpdateOutcome, String> {
    let mode = detect_current_install_mode();
    let Some(_guard) = AutoUpdateLockGuard::try_acquire() else {
        return Ok(AutoUpdateOutcome {
            status: "busy".into(),
            message: "An automatic update check is already running.".into(),
            install_mode: mode,
            pending: None,
        });
    };

    let Some(official_repo) = official_update_repo() else {
        return Ok(AutoUpdateOutcome {
            status: "not_official_build".into(),
            message: "Automatic background updates are enabled only in official release builds."
                .into(),
            install_mode: mode,
            pending: None,
        });
    };

    let current_version = env!("CARGO_PKG_VERSION");
    let cache_dir = updates_cache_dir(&app)?;
    let existing = load_valid_pending_update(&cache_dir, current_version);

    let check = check_for_updates_inner(Some(official_repo.clone()), mode).await?;
    if check.status == "error" || check.status == "not_found" {
        if let Some(pending) = existing {
            let _ = app.emit("vicevi://update-ready", &pending);
            return Ok(AutoUpdateOutcome {
                status: "ready".into(),
                message: format!("Update v{} is already verified and ready.", pending.version),
                install_mode: mode,
                pending: Some(pending),
            });
        }
        return Ok(AutoUpdateOutcome {
            status: "error".into(),
            message: check.message,
            install_mode: mode,
            pending: None,
        });
    }

    if !check.update_available {
        let _ = std::fs::remove_file(pending_update_meta_path(&cache_dir));
        clear_stale_update_files(&cache_dir, None);
        return Ok(AutoUpdateOutcome {
            status: "up_to_date".into(),
            message: check.message,
            install_mode: mode,
            pending: None,
        });
    }

    let latest_version = check.latest_version.clone().unwrap_or_default();
    if let Some(pending) = existing {
        if pending.version == latest_version {
            let _ = app.emit("vicevi://update-ready", &pending);
            return Ok(AutoUpdateOutcome {
                status: "ready".into(),
                message: format!(
                    "Update v{} is verified and ready to install.",
                    pending.version
                ),
                install_mode: mode,
                pending: Some(pending),
            });
        }
    }

    let (Some(dl_url), Some(dl_name), Some(sums_url)) =
        (check.download_url, check.download_name, check.checksums_url)
    else {
        return Ok(AutoUpdateOutcome {
            status: "no_asset".into(),
            message: format!(
                "Update v{latest_version} is available, but no matching verified package was found for this platform."
            ),
            install_mode: mode,
            pending: None,
        });
    };

    let verified = match download_and_verify_update_inner(
        &cache_dir,
        &official_repo,
        &dl_url,
        &dl_name,
        &sums_url,
    )
    .await
    {
        Ok(v) => v,
        Err(err) => {
            return Ok(AutoUpdateOutcome {
                status: "error".into(),
                message: err,
                install_mode: mode,
                pending: None,
            });
        }
    };

    clear_stale_update_files(&cache_dir, Some(&verified.file_name));
    let auto_apply_supported =
        determine_apply_strategy(mode, &verified.file_name) != ApplyStrategy::OpenPackageFallback;
    let pending = PendingUpdate {
        version: latest_version.clone(),
        current_version: current_version.to_string(),
        file_path: verified.file_path,
        file_name: verified.file_name,
        sha256: verified.sha256,
        bytes_written: verified.bytes_written,
        install_mode: mode,
        auto_apply_supported,
        release_notes: check.release_notes,
        release_url: check.release_url,
        downloaded_at: jiff::Timestamp::now().to_string(),
    };
    save_pending_update(&cache_dir, &pending)?;
    let _ = app.emit("vicevi://update-ready", &pending);

    Ok(AutoUpdateOutcome {
        status: "ready".into(),
        message: format!("Update v{latest_version} downloaded and SHA-256 verified."),
        install_mode: mode,
        pending: Some(pending),
    })
}

#[cfg(unix)]
fn atomic_unix_replace_binary(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let parent = dst.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "destination executable has no parent directory",
        )
    })?;
    let staging = parent.join(format!(".vicevi-update.{}.tmp", std::process::id()));
    if let Err(e) = std::fs::copy(src, &staging) {
        let _ = std::fs::remove_file(&staging);
        return Err(e);
    }
    if let Err(e) = std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o755)) {
        let _ = std::fs::remove_file(&staging);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&staging, dst) {
        let _ = std::fs::remove_file(&staging);
        return Err(e);
    }
    Ok(())
}

fn spawn_open_package(contained: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let is_msi = contained
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("msi"));
        if is_msi {
            std::process::Command::new("msiexec")
                .arg("/i")
                .arg(contained)
                .spawn()
                .map_err(|e| format!("Failed to launch MSI installer: {e}"))?;
        } else {
            std::process::Command::new(contained)
                .spawn()
                .map_err(|e| format!("Failed to launch installer: {e}"))?;
        }
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(contained)
            .spawn()
            .map_err(|e| format!("Failed to open installer: {e}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(contained)
            .spawn()
            .map_err(|e| format!("Failed to open update package: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub fn apply_update_and_restart(
    app: AppHandle,
    file_path: String,
    expected_sha256: String,
) -> Result<ApplyUpdateResult, String> {
    let _official_repo = official_update_repo().ok_or_else(|| {
        "Automatic update installation is restricted to official release builds (VICEVI_UPDATE_REPO unset).".to_string()
    })?;
    let cache_dir = updates_cache_dir(&app)?;
    let meta_path = pending_update_meta_path(&cache_dir);
    let contained = ensure_within_dir(&cache_dir, &PathBuf::from(file_path.trim()))?;

    // Re-hash right before applying to prevent TOCTOU tampering.
    let bytes = read_bounded_file(&contained, MAX_UPDATE_DOWNLOAD_BYTES)?;
    let actual = hex::encode(Sha256::digest(&bytes));
    if actual != expected_sha256.trim().to_ascii_lowercase() {
        let _ = std::fs::remove_file(&contained);
        let _ = std::fs::remove_file(&meta_path);
        return Err("Update integrity check failed prior to install; file deleted.".into());
    }

    let file_name = contained
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let mode = detect_current_install_mode();
    let strategy = determine_apply_strategy(mode, &file_name);

    match strategy {
        ApplyStrategy::WindowsNsisSilent
        | ApplyStrategy::WindowsMsiPassive
        | ApplyStrategy::WindowsPortableSwap => {
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                let current_exe = std::env::current_exe()
                    .map_err(|e| format!("Failed to resolve current executable path: {e}"))?;
                let (action, message, script) = match strategy {
                    ApplyStrategy::WindowsNsisSilent => (
                        "nsis_silent",
                        "Installing update silently and restarting ViceVI…",
                        "$p = [int]$env:VICEVI_UPD_PID; \
                         for ($i = 0; $i -lt 60; $i++) { if (-not (Get-Process -Id $p -ErrorAction SilentlyContinue)) { break }; Start-Sleep -Milliseconds 500 }; \
                         $proc = Start-Process -FilePath $env:VICEVI_UPD_SRC -ArgumentList '/S' -Wait -PassThru; \
                         if ($proc.ExitCode -eq 0) { \
                           Remove-Item -LiteralPath $env:VICEVI_UPD_META -Force -ErrorAction SilentlyContinue; \
                           if (Test-Path -LiteralPath $env:VICEVI_UPD_DST) { Start-Process -FilePath $env:VICEVI_UPD_DST } \
                         }",
                    ),
                    ApplyStrategy::WindowsMsiPassive => (
                        "msi_passive",
                        "Applying MSI update and restarting ViceVI…",
                        "$p = [int]$env:VICEVI_UPD_PID; \
                         for ($i = 0; $i -lt 60; $i++) { if (-not (Get-Process -Id $p -ErrorAction SilentlyContinue)) { break }; Start-Sleep -Milliseconds 500 }; \
                         $proc = Start-Process -FilePath 'msiexec.exe' -ArgumentList @('/i', $env:VICEVI_UPD_SRC, '/passive') -Wait -PassThru; \
                         if ($proc.ExitCode -eq 0) { \
                           Remove-Item -LiteralPath $env:VICEVI_UPD_META -Force -ErrorAction SilentlyContinue; \
                           if (Test-Path -LiteralPath $env:VICEVI_UPD_DST) { Start-Process -FilePath $env:VICEVI_UPD_DST } \
                         }",
                    ),
                    _ => (
                        "windows_portable_swap",
                        "Replacing ViceVI executable and restarting…",
                        "$p = [int]$env:VICEVI_UPD_PID; \
                         for ($i = 0; $i -lt 60; $i++) { if (-not (Get-Process -Id $p -ErrorAction SilentlyContinue)) { break }; Start-Sleep -Milliseconds 500 }; \
                         $dst = $env:VICEVI_UPD_DST; \
                         $old = \"$dst.old\"; \
                         $ok = $false; \
                         for ($i = 0; $i -lt 20; $i++) { \
                           try { \
                             if (Test-Path -LiteralPath $old) { Remove-Item -LiteralPath $old -Force -ErrorAction SilentlyContinue }; \
                             Move-Item -LiteralPath $dst -Destination $old -Force -ErrorAction Stop; \
                             try { \
                               Copy-Item -LiteralPath $env:VICEVI_UPD_SRC -Destination $dst -Force -ErrorAction Stop; \
                               $ok = $true; \
                               break \
                             } catch { \
                               if (Test-Path -LiteralPath $old) { Move-Item -LiteralPath $old -Destination $dst -Force -ErrorAction SilentlyContinue }; \
                               throw \
                             } \
                           } catch { Start-Sleep -Milliseconds 400 } \
                         }; \
                         if ($ok) { \
                           Remove-Item -LiteralPath $old -Force -ErrorAction SilentlyContinue; \
                           Remove-Item -LiteralPath $env:VICEVI_UPD_SRC -Force -ErrorAction SilentlyContinue; \
                           Remove-Item -LiteralPath $env:VICEVI_UPD_META -Force -ErrorAction SilentlyContinue; \
                           Start-Process -FilePath $dst \
                         }",
                    ),
                };

                std::process::Command::new("powershell.exe")
                    .creation_flags(CREATE_NO_WINDOW)
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-WindowStyle",
                        "Hidden",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-Command",
                        script,
                    ])
                    .env("VICEVI_UPD_PID", std::process::id().to_string())
                    .env("VICEVI_UPD_SRC", &contained)
                    .env("VICEVI_UPD_DST", &current_exe)
                    .env("VICEVI_UPD_META", &meta_path)
                    .spawn()
                    .map_err(|e| format!("Failed to spawn Windows update helper: {e}"))?;

                let exit_handle = app.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                    exit_handle.exit(0);
                });

                Ok(ApplyUpdateResult {
                    restarting: true,
                    action: action.into(),
                    message: message.into(),
                })
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = std::fs::remove_file(&meta_path);
                spawn_open_package(&contained)?;
                Ok(ApplyUpdateResult {
                    restarting: false,
                    action: "opened_package".into(),
                    message: "Verified update package opened.".into(),
                })
            }
        }
        ApplyStrategy::UnixSelfSwap => {
            #[cfg(unix)]
            {
                let target_path = if mode == InstallMode::LinuxAppImage {
                    let raw = std::env::var("APPIMAGE").map_err(|_| {
                        "APPIMAGE path environment variable is not set.".to_string()
                    })?;
                    if raw.trim().is_empty() {
                        return Err("APPIMAGE path environment variable is empty.".into());
                    }
                    PathBuf::from(raw)
                } else {
                    std::env::current_exe()
                        .map_err(|e| format!("Failed to resolve current executable path: {e}"))?
                };

                if let Err(e) = atomic_unix_replace_binary(&contained, &target_path) {
                    if e.kind() == std::io::ErrorKind::PermissionDenied {
                        return Err(format!(
                            "Permission denied replacing '{}'. The verified update is saved at '{}'.",
                            target_path.display(),
                            contained.display()
                        ));
                    }
                    return Err(format!(
                        "Failed to replace executable '{}': {e}",
                        target_path.display()
                    ));
                }

                let _ = std::fs::remove_file(&contained);
                let _ = std::fs::remove_file(&meta_path);

                let mut cmd = std::process::Command::new(&target_path);
                if mode == InstallMode::LinuxAppImage {
                    let old_appdir = std::env::var("APPDIR").ok();
                    cmd.env_remove("APPIMAGE")
                        .env_remove("APPDIR")
                        .env_remove("OWD")
                        .env_remove("ARGV0");
                    if let (Some(appdir), Ok(ld_path)) =
                        (old_appdir, std::env::var("LD_LIBRARY_PATH"))
                    {
                        if !appdir.is_empty() {
                            let filtered: Vec<&str> = ld_path
                                .split(':')
                                .filter(|seg| !seg.is_empty() && !seg.starts_with(&appdir))
                                .collect();
                            if filtered.is_empty() {
                                cmd.env_remove("LD_LIBRARY_PATH");
                            } else {
                                cmd.env("LD_LIBRARY_PATH", filtered.join(":"));
                            }
                        }
                    }
                }
                cmd.spawn()
                    .map_err(|e| format!("Failed to relaunch updated ViceVI: {e}"))?;

                let exit_handle = app.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                    exit_handle.exit(0);
                });

                Ok(ApplyUpdateResult {
                    restarting: true,
                    action: "unix_swap".into(),
                    message: "Update applied — restarting ViceVI…".into(),
                })
            }
            #[cfg(not(unix))]
            {
                let _ = std::fs::remove_file(&meta_path);
                spawn_open_package(&contained)?;
                Ok(ApplyUpdateResult {
                    restarting: false,
                    action: "opened_package".into(),
                    message: "Verified update package opened.".into(),
                })
            }
        }
        ApplyStrategy::OpenPackageFallback => {
            spawn_open_package(&contained)?;
            let _ = std::fs::remove_file(&meta_path);
            Ok(ApplyUpdateResult {
                restarting: false,
                action: "opened_package".into(),
                message: "Verified update package opened in your OS installer.".into(),
            })
        }
    }
}

#[tauri::command]
pub fn launch_verified_installer(
    app: AppHandle,
    file_path: String,
    expected_sha256: String,
) -> Result<(), String> {
    let _official_repo = official_update_repo().ok_or_else(|| {
        "Installer launch is restricted to official release builds (VICEVI_UPDATE_REPO unset)."
            .to_string()
    })?;
    let cache_dir = updates_cache_dir(&app)?;
    let contained = ensure_within_dir(&cache_dir, &PathBuf::from(file_path.trim()))?;

    // Re-hash right before launch to prevent TOCTOU tampering.
    let bytes = read_bounded_file(&contained, MAX_UPDATE_DOWNLOAD_BYTES)?;
    let actual = hex::encode(Sha256::digest(&bytes));
    if actual != expected_sha256.trim().to_ascii_lowercase() {
        let _ = std::fs::remove_file(&contained);
        return Err("Installer integrity check failed prior to launch; file deleted.".into());
    }

    spawn_open_package(&contained)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ArchiveColumnInfo {
    pub hash_hex: String,
    pub name: String,
    pub value_count: u32,
    pub stride: u16,
    pub is_trailer: bool,
    pub known: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ArchiveHeaderInfo {
    pub archive_virtual_path: String,
    pub archive_id_hex: String,
    pub platform_tag_hex: String,
    pub front_size: u32,
    pub toc_end: u32,
    pub trailing_block_len: u32,
    pub entry_count: u32,
    pub nested_count: usize,
    pub resource_count: usize,
    pub encrypted_entry_count: usize,
    pub column_count: u16,
    pub trailer_column_count: u16,
    pub index_width: u8,
    pub flags: u8,
    pub toc_cipher: u8,
    pub toc_encrypted: bool,
    pub type_set_hash_hex: String,
    pub types_present: Vec<u8>,
    pub columns: Vec<ArchiveColumnInfo>,
    pub unknown_columns_hex: Vec<String>,
    pub unknown_columns_detail: Vec<RawColumnSample>,
    pub section_b_chunk_ids: Vec<u16>,
    pub section_b_chunks: Vec<SectionBChunkSummary>,
    pub unpreserved_section_b_chunks: Vec<u16>,
    pub signature_status: String,
    pub can_rebuild_safely: bool,
    pub rebuild_refusals: Vec<String>,
}

fn column_human_name(hash: u64) -> &'static str {
    use vicevi_rpf9::toc;
    match hash {
        toc::COL_NAME64 => "name64",
        toc::COL_JOAAT => "joaat",
        toc::COL_LOC_24 => "loc_24",
        toc::COL_LOC_RESOURCE => "loc_resource",
        toc::COL_LOC_16 => "loc_16",
        toc::COL_CIPHER => "cipher",
        toc::COL_CHUNKS => "chunks",
        toc::COL_GROUP_TAG => "group_tag",
        toc::COL_DIGEST => "digest",
        h if toc::KNOWN_ARRAY_COLS.contains(&h) => "array_meta",
        h if toc::KNOWN_EXTRA_INLINE_COLS.contains(&h) => "extra_inline",
        _ => "unknown",
    }
}

fn build_archive_header_info(
    archive: &Archive,
    keys: &dyn vicevi_crypto::KeyProvider,
    archive_virtual_path: &str,
) -> ArchiveHeaderInfo {
    let hdr = archive.header();
    let entries = archive.entries();
    let nested_count = entries.iter().filter(|e| e.is_nested_rpf()).count();
    let resource_count = entries.iter().filter(|e| e.is_resource).count();
    let encrypted_entry_count = entries.iter().filter(|e| e.cipher.is_some()).count();

    let columns = archive
        .toc
        .columns
        .iter()
        .map(|c| {
            let name = column_human_name(c.hash);
            ArchiveColumnInfo {
                hash_hex: format!("0x{:016x}", c.hash),
                name: name.to_string(),
                value_count: c.value_count,
                stride: c.stride,
                is_trailer: c.is_trailer,
                known: vicevi_rpf9::toc::is_known_column(c.hash),
            }
        })
        .collect();

    let unknown_columns_hex = archive
        .toc
        .unknown_columns
        .iter()
        .map(|h| format!("0x{h:016x}"))
        .collect();

    let report = verify_archive(archive, keys, false);
    let plan = check_edits(archive, &[]);

    ArchiveHeaderInfo {
        archive_virtual_path: archive_virtual_path.to_string(),
        archive_id_hex: format!("0x{:016x}", hdr.archive_id),
        platform_tag_hex: format!("0x{:04x}", hdr.platform_tag),
        front_size: hdr.front_size,
        toc_end: hdr.toc_end,
        trailing_block_len: hdr.trailing_block_len,
        entry_count: hdr.entry_count,
        nested_count,
        resource_count,
        encrypted_entry_count,
        column_count: hdr.column_count,
        trailer_column_count: hdr.trailer_column_count,
        index_width: hdr.index_width,
        flags: hdr.flags,
        toc_cipher: hdr.toc_cipher,
        toc_encrypted: hdr.toc_cipher != 0,
        type_set_hash_hex: format!("0x{:08x}", hdr.type_set_hash),
        types_present: archive.toc.types_present.clone(),
        columns,
        unknown_columns_hex,
        unknown_columns_detail: archive.toc.unknown_column_samples.clone(),
        section_b_chunk_ids: archive.toc.section_b_chunk_ids.clone(),
        section_b_chunks: archive.toc.section_b_summaries.clone(),
        unpreserved_section_b_chunks: archive.toc.unpreserved_section_b_chunks.clone(),
        signature_status: report.signature_status,
        can_rebuild_safely: plan.can_rebuild,
        rebuild_refusals: plan.refusals,
    }
}

#[tauri::command]
pub async fn verify_archive_integrity(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    deep: bool,
) -> Result<VerifyReport, String> {
    let (prof, _, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let vpath = archive_virtual_path.trim().to_string();
    tokio::task::spawn_blocking(move || {
        let archive = open_nested_chain(&prof.game_dir, &vpath, keys.as_ref())?;
        Ok(verify_archive(&archive, keys.as_ref(), deep))
    })
    .await
    .map_err(|e| format!("verify archive task panicked: {e}"))?
}

#[tauri::command]
pub fn get_archive_info(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
) -> Result<ArchiveHeaderInfo, String> {
    let (prof, _, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let vpath = archive_virtual_path.trim();
    let archive = open_nested_chain(&prof.game_dir, vpath, keys.as_ref())?;
    Ok(build_archive_header_info(&archive, keys.as_ref(), vpath))
}

#[tauri::command]
pub fn remove_profile(
    state: State<'_, AppState>,
    profile_id: String,
    delete_data: bool,
) -> Result<bool, String> {
    let resolved_id = {
        let store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
        store.find(&profile_id).map(|p| p.id.clone())
    };
    if let Some(ref id) = resolved_id {
        if let Ok(mut handles) = state.index_handles.lock() {
            if let Some(handle) = handles.remove(id) {
                handle.cancel();
            }
        }
        if let Ok(mut kc) = state.key_cache.lock() {
            kc.remove(id);
        }
        if let Ok(mut nc) = state.names_cache.lock() {
            nc.remove(id);
        }
        if let Ok(mut pc) = state.psin_auto_harvested.lock() {
            pc.remove(id);
        }
    }
    let mut store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
    store
        .remove_profile_with_data(&profile_id, delete_data)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_profile_settings(
    state: State<'_, AppState>,
    profile_id: String,
    external_tables_path: Option<Option<String>>,
    external_keys_path: Option<Option<String>>,
    bcpack_tables_path: Option<Option<String>>,
    max_nested_depth: Option<usize>,
) -> Result<vicevi_index::GameProfile, String> {
    let normalize_path =
        |opt: Option<Option<String>>, label: &str| -> Result<Option<Option<PathBuf>>, String> {
            match opt {
                None => Ok(None),
                Some(None) => Ok(Some(None)),
                Some(Some(raw)) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        Ok(Some(None))
                    } else {
                        let p = PathBuf::from(trimmed);
                        if !p.is_file() {
                            return Err(format!("{label} file not found: {}", p.display()));
                        }
                        Ok(Some(Some(p)))
                    }
                }
            }
        };

    let norm_tables = normalize_path(external_tables_path, "tables.bin")?;
    let norm_keys = normalize_path(external_keys_path, "keys.bin")?;
    let norm_bcpack = normalize_path(bcpack_tables_path, "bcpack-tables.bin")?;
    if let Some(Some(ref bp)) = norm_bcpack {
        vicevi_assets::texture::load_bcpack_tables(bp)
            .map_err(|e| format!("Invalid bcpack-tables.bin: {e}"))?;
    }
    let clamped_depth = max_nested_depth.map(|d| d.clamp(1, MAX_INDEX_NESTED_DEPTH));

    let mut store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
    let updated = store
        .update_profile_settings(
            &profile_id,
            norm_tables,
            norm_keys,
            norm_bcpack,
            clamped_depth,
        )
        .map_err(|e| e.to_string())?;
    if let Ok(mut kc) = state.key_cache.lock() {
        kc.remove(&updated.id);
    }
    state.invalidate_bcpack_cache(&updated.id);
    Ok(updated)
}

#[tauri::command]
pub fn set_bcpack_tables_path(
    state: State<'_, AppState>,
    profile_id: String,
    path: Option<String>,
) -> Result<KeySourceStatus, String> {
    let normalized = match path {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                let p = PathBuf::from(trimmed);
                if !p.is_file() {
                    return Err(format!("bcpack-tables.bin file not found: {}", p.display()));
                }
                vicevi_assets::texture::load_bcpack_tables(&p)
                    .map_err(|e| format!("Invalid bcpack-tables.bin: {e}"))?;
                Some(p)
            }
        }
    };
    let updated = {
        let mut store = state.profiles.lock().map_err(|_| "profile lock poisoned")?;
        store
            .update_profile_settings(&profile_id, None, None, Some(normalized), None)
            .map_err(|e| e.to_string())?
    };
    state.invalidate_bcpack_cache(&updated.id);
    Ok(state.key_source_status(&updated))
}

#[tauri::command]
pub async fn diagnose_retail_install(
    state: State<'_, AppState>,
    profile_id: String,
    max_archives: Option<usize>,
) -> Result<vicevi_index::RetailDiagnosticReport, String> {
    let (prof, _, _) = state.profile(&profile_id)?;
    let limit = max_archives.unwrap_or(200).clamp(1, 2000);
    tokio::task::spawn_blocking(move || {
        vicevi_index::run_retail_diagnostic(
            &prof.game_dir,
            prof.exe_path.as_deref(),
            prof.bcpack_tables_path.as_deref(),
            limit,
        )
    })
    .await
    .map_err(|e| format!("diagnostic task failed: {e}"))
}

#[tauri::command]
pub fn get_key_source_status(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<KeySourceStatus, String> {
    let (prof, _, _) = state.profile(&profile_id)?;
    Ok(state.key_source_status(&prof))
}

#[tauri::command]
pub fn uninstall_mod(
    state: State<'_, AppState>,
    profile_id: String,
    mod_id: String,
) -> Result<bool, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    mgr.uninstall_mod(&mod_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_release_url(url: String) -> Result<(), String> {
    validate_release_url(&url)?;
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &url])
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
    }
    Ok(())
}

const MAX_PATCH_PREVIEW_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, serde::Serialize)]
pub struct PatchPreviewResult {
    pub ok: bool,
    pub error: Option<String>,
    pub base_sha256: String,
    pub patched_sha256: Option<String>,
    pub before_text: String,
    pub after_text: String,
    pub byte_delta: i64,
}

struct TauriHarvestSink {
    app: AppHandle,
    profile_id: String,
}

impl HarvestProgressSink for TauriHarvestSink {
    fn on_progress(&self, progress: &HarvestProgress) {
        let _ = self.app.emit(
            "harvest-progress",
            serde_json::json!({
                "profile_id": self.profile_id,
                "progress": progress,
            }),
        );
    }
}

fn open_archive_any_sep(
    game_dir: &std::path::Path,
    archive_virtual_path: &str,
    keys: &dyn vicevi_crypto::KeyProvider,
    max_nested_depth: usize,
) -> Result<Archive, String> {
    let trimmed = archive_virtual_path.trim();
    if trimmed.contains("::") {
        let chain = parse_archive_chain(trimmed, max_nested_depth).map_err(|e| e.to_string())?;
        let root_segs = safe_virtual_rel_path(&chain[0])?;
        let mut root_path = game_dir.to_path_buf();
        for seg in root_segs {
            root_path.push(seg);
        }
        let contained = ensure_within_dir(game_dir, &root_path)?;
        let mut arch = Archive::open_file(&contained, keys).map_err(|e| e.to_string())?;
        for seg in &chain[1..] {
            let h_full = if let Some(hx) = seg.strip_prefix("0x").or_else(|| seg.strip_prefix("0X"))
            {
                u64::from_str_radix(hx, 16).unwrap_or_else(|_| name64(seg))
            } else {
                name64(seg)
            };
            let stem = seg
                .strip_suffix(".rpf")
                .or_else(|| seg.strip_suffix(".RPF"))
                .unwrap_or(seg);
            let h_stem = name64(stem);
            let base = seg.rsplit_once('/').map(|(_, b)| b).unwrap_or(seg);
            let h_base = name64(base);
            let h_base_stem = name64(
                base.strip_suffix(".rpf")
                    .or_else(|| base.strip_suffix(".RPF"))
                    .unwrap_or(base),
            );
            let entry = arch
                .entries()
                .iter()
                .find(|e| {
                    e.is_nested_rpf()
                        && (e.name64 == h_full
                            || e.name64 == h_stem
                            || e.name64 == h_base
                            || e.name64 == h_base_stem)
                })
                .cloned()
                .ok_or_else(|| format!("nested segment '{seg}' not found"))?;
            arch = arch.open_nested(&entry, keys).map_err(|e| e.to_string())?;
        }
        Ok(arch)
    } else {
        open_nested_chain(game_dir, trimmed, keys)
    }
}

fn preview_text_snippet(bytes: &[u8]) -> String {
    let slice = &bytes[..bytes.len().min(MAX_PATCH_PREVIEW_BYTES)];
    match std::str::from_utf8(slice) {
        Ok(s) => s.to_string(),
        Err(_) => format!(
            "[binary payload: {} bytes]\n{}",
            bytes.len(),
            slice
                .iter()
                .take(128)
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ")
        ),
    }
}

fn preview_mod_patch_helper(
    archive: &Archive,
    patch: &ModPatch,
    package_root: Option<&std::path::Path>,
    keys: &dyn vicevi_crypto::KeyProvider,
) -> Result<PatchPreviewResult, String> {
    let trimmed = patch.path.trim();
    let h64 = if let Some(hx) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u64::from_str_radix(hx, 16).unwrap_or_else(|_| name64(trimmed))
    } else {
        name64(trimmed)
    };
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == h64 && patch.type_id.is_none_or(|t| e.location.type_id == t))
        .ok_or_else(|| {
            format!(
                "entry '{}' (0x{h64:016x}) not found in '{}'",
                patch.path, archive.path_label
            )
        })?;
    let original = archive.read_entry(entry, keys).map_err(|e| e.to_string())?;
    let base_sha256 = sha256_hex(&original);
    let before_text = preview_text_snippet(&original);
    match apply_patch(&original, patch, package_root) {
        Ok(patched) => {
            let patched_sha256 = sha256_hex(&patched);
            let after_text = preview_text_snippet(&patched);
            let byte_delta = patched.len() as i64 - original.len() as i64;
            Ok(PatchPreviewResult {
                ok: true,
                error: None,
                base_sha256,
                patched_sha256: Some(patched_sha256),
                before_text,
                after_text,
                byte_delta,
            })
        }
        Err(e) => Ok(PatchPreviewResult {
            ok: false,
            error: Some(e.to_string()),
            base_sha256,
            patched_sha256: None,
            before_text,
            after_text: String::new(),
            byte_delta: 0,
        }),
    }
}

fn inspect_entry_research_helper(
    archive: &Archive,
    entry_name64_hex: &str,
    type_id: u8,
    asset_kind: &str,
    keys: &dyn vicevi_crypto::KeyProvider,
) -> Result<ResearchReport, String> {
    let hash64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == hash64 && e.location.type_id == type_id)
        .ok_or_else(|| format!("entry {entry_name64_hex} (type {type_id}) not found"))?;
    let data = archive.read_entry(entry, keys).map_err(|e| e.to_string())?;
    let virtual_size = if entry.is_resource {
        entry
            .location
            .virtual_word
            .map(|w| (w & 0x7FFF_FFF0) as usize)
            .unwrap_or(0)
    } else {
        0
    };
    Ok(inspect_research(asset_kind, &data, virtual_size))
}

#[tauri::command]
pub fn start_harvest(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    scan_exe: bool,
    scan_archives: bool,
) -> Result<HarvestProgress, String> {
    let (prof, pdir, db_path) = state.profile(&profile_id)?;
    if let Ok(mut pc) = state.psin_auto_harvested.lock() {
        pc.remove(&prof.id);
    }
    let keys = state.keys_for(&prof);
    let names_path = pdir.join("names.json");
    let names_arc = state.names_for(&prof, &names_path);

    let handle = HarvestHandle::new();
    let initial = HarvestProgress {
        phase: "starting".into(),
        ..Default::default()
    };
    handle.update(initial.clone());
    if let Ok(mut guard) = state.harvest_handles.lock() {
        if let Some(prev) = guard.get(&prof.id) {
            prev.cancel();
        }
        guard.insert(prof.id.clone(), handle.clone());
    }

    let pid = prof.id.clone();
    let sink = TauriHarvestSink {
        app,
        profile_id: pid,
    };
    let config = HarvestConfig {
        scan_exe,
        scan_archives,
        ..Default::default()
    };
    std::thread::spawn(move || {
        let res = (|| -> Result<(), String> {
            let mut db = IndexDb::open(&db_path).map_err(|e| e.to_string())?;
            let mut names = names_arc
                .lock()
                .map_err(|_| "names lock poisoned".to_string())?;
            run_harvest(
                &prof,
                &mut db,
                &mut names,
                keys.as_ref(),
                &config,
                &handle,
                &sink,
            )
            .map_err(|e| e.to_string())?;
            names.save_json(&names_path).map_err(|e| e.to_string())?;
            Ok(())
        })();
        if let Err(err) = res {
            let mut snap = handle.snapshot();
            snap.phase = "error".into();
            snap.finished = true;
            snap.error = Some(err);
            handle.update(snap.clone());
            sink.on_progress(&snap);
        }
    });
    Ok(initial)
}

#[tauri::command]
pub fn cancel_harvest(state: State<'_, AppState>, profile_id: String) -> Result<bool, String> {
    let guard = state
        .harvest_handles
        .lock()
        .map_err(|_| "harvest lock poisoned")?;
    if let Some(h) = guard.get(&profile_id) {
        h.cancel();
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub fn export_harvested_dictionary(
    state: State<'_, AppState>,
    profile_id: String,
    dest_path: String,
    as_tsv: bool,
) -> Result<usize, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let names_path = pdir.join("names.json");
    let names_arc = state.names_for(&prof, &names_path);
    let names = names_arc.lock().map_err(|_| "names lock poisoned")?;
    names
        .export_harvested_dictionary(&PathBuf::from(dest_path), as_tsv)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_mod_presets(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<Vec<ModPreset>, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let store = PresetStore::open(&pdir).map_err(|e| e.to_string())?;
    Ok(store.list().to_vec())
}

#[tauri::command]
pub fn save_mod_preset(
    state: State<'_, AppState>,
    profile_id: String,
    preset_id: Option<String>,
    name: String,
    description: String,
) -> Result<ModPreset, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    let mut store = PresetStore::open(&pdir).map_err(|e| e.to_string())?;
    store
        .save_preset(preset_id.as_deref(), &name, &description, mgr.list_mods())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn apply_mod_preset(
    state: State<'_, AppState>,
    profile_id: String,
    preset_id: String,
) -> Result<ApplyPresetResult, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let store = PresetStore::open(&pdir).map_err(|e| e.to_string())?;
    let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    store
        .apply_preset(&preset_id, &mut mgr)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_mod_preset(
    state: State<'_, AppState>,
    profile_id: String,
    preset_id: String,
) -> Result<bool, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut store = PresetStore::open(&pdir).map_err(|e| e.to_string())?;
    store.delete_preset(&preset_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn export_mod_preset(
    state: State<'_, AppState>,
    profile_id: String,
    preset_id: String,
) -> Result<String, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let store = PresetStore::open(&pdir).map_err(|e| e.to_string())?;
    store
        .export_preset_json(&preset_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn import_mod_preset(
    state: State<'_, AppState>,
    profile_id: String,
    json_content: String,
) -> Result<ModPreset, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut store = PresetStore::open(&pdir).map_err(|e| e.to_string())?;
    store
        .import_preset_json(&json_content)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn read_mod_manifest(
    state: State<'_, AppState>,
    profile_id: String,
    mod_id: String,
) -> Result<ModManifest, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    mgr.read_manifest(&mod_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_mod_manifest(
    state: State<'_, AppState>,
    profile_id: String,
    mod_id: Option<String>,
    manifest: ModManifest,
) -> Result<InstalledMod, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    mgr.save_manifest(mod_id.as_deref(), &manifest)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn preview_mod_patch(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    patch: ModPatch,
    mod_id: Option<String>,
) -> Result<PatchPreviewResult, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let package_root = if let Some(mid) = mod_id.filter(|s| !s.trim().is_empty()) {
        let mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
        mgr.list_mods()
            .iter()
            .find(|m| m.id == mid)
            .map(|m| m.package_dir.clone())
    } else {
        None
    };
    let archive = open_archive_any_sep(
        &prof.game_dir,
        &archive_virtual_path,
        keys.as_ref(),
        prof.max_nested_depth,
    )?;
    preview_mod_patch_helper(&archive, &patch, package_root.as_deref(), keys.as_ref())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn inspect_entry_research(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
    asset_kind: String,
) -> Result<ResearchReport, String> {
    let (prof, _, db_path) = state.profile(&profile_id)?;
    if archive_virtual_path == LOOSE_FILES_ARCHIVE {
        let (_, disk_path) =
            resolve_loose_disk_path(&db_path, &prof.game_dir, &entry_name64_hex, None)?;
        let (head, _) = read_bounded_slice_at(&disk_path, 0, 4 * 1024 * 1024)?;
        return Ok(inspect_research(&asset_kind, &head, 0));
    }
    let keys = state.keys_for(&prof);
    let archive = open_archive_any_sep(
        &prof.game_dir,
        &archive_virtual_path,
        keys.as_ref(),
        prof.max_nested_depth,
    )?;
    inspect_entry_research_helper(
        &archive,
        &entry_name64_hex,
        type_id,
        &asset_kind,
        keys.as_ref(),
    )
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct EntryThumbnail {
    pub png_base64: Option<String>,
    pub texture_count: usize,
    pub mosaic: bool,
    pub width: u32,
    pub height: u32,
    pub cached: bool,
    pub skipped_reason: Option<String>,
}

fn compose_thumbnail_png(
    images: &[(Vec<u8>, u32, u32)],
    thumb_dim: u32,
) -> Result<(Vec<u8>, bool), String> {
    if images.is_empty() {
        return Err("no decodable textures for thumbnail".into());
    }
    let dim = thumb_dim.max(16);
    if images.len() == 1 {
        let (ref rgba, w, h) = images[0];
        let resized = resize_rgba_bilinear(rgba, w, h, dim, dim);
        let png = encode_png_rgba(&resized, dim, dim).map_err(|e| e.to_string())?;
        return Ok((png, false));
    }

    // 2x2 mosaic with dark carbon background (#1A1A1C) and 1px hairline divider (#323236).
    let half = dim / 2;
    let mut canvas = vec![0u8; (dim as usize) * (dim as usize) * 4];
    for px in canvas.as_chunks_mut::<4>().0 {
        *px = [0x1A, 0x1A, 0x1C, 0xFF];
    }
    let positions = [(0u32, 0u32), (half, 0u32), (0u32, half), (half, half)];
    for (idx, (ox, oy)) in positions.iter().enumerate() {
        let Some((ref rgba, w, h)) = images.get(idx) else {
            break;
        };
        let tile = resize_rgba_bilinear(rgba, *w, *h, half, half);
        for y in 0..half {
            let src_start = (y as usize) * (half as usize) * 4;
            let dst_start = (((oy + y) as usize) * (dim as usize) + (*ox as usize)) * 4;
            let row_len = (half as usize) * 4;
            canvas[dst_start..dst_start + row_len]
                .copy_from_slice(&tile[src_start..src_start + row_len]);
        }
    }
    // 1px hairline cross separating mosaic quadrants.
    let divider = [0x32u8, 0x32, 0x36, 0xFF];
    for x in 0..dim as usize {
        let off = ((half as usize) * (dim as usize) + x) * 4;
        canvas[off..off + 4].copy_from_slice(&divider);
    }
    for y in 0..dim as usize {
        let off = (y * (dim as usize) + (half as usize)) * 4;
        canvas[off..off + 4].copy_from_slice(&divider);
    }

    let png = encode_png_rgba(&canvas, dim, dim).map_err(|e| e.to_string())?;
    Ok((png, true))
}

fn thumbnail_cache_key(
    archive_virtual_path: &str,
    entry_name64_hex: &str,
    type_id: u8,
    version_tag: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(archive_virtual_path.as_bytes());
    hasher.update([0]);
    hasher.update(entry_name64_hex.to_ascii_lowercase().as_bytes());
    hasher.update([type_id]);
    hasher.update(version_tag.as_bytes());
    let digest = hex::encode(hasher.finalize());
    digest[..32].to_string()
}

fn read_cached_thumbnail(cache_dir: &std::path::Path, key: &str) -> Option<EntryThumbnail> {
    let png_path = cache_dir.join(format!("{key}.png"));
    let meta_path = cache_dir.join(format!("{key}.meta"));
    let png = std::fs::read(&png_path).ok()?;
    let meta = std::fs::read_to_string(&meta_path).ok()?;
    let mut parts = meta.trim().split(':');
    let texture_count: usize = parts.next()?.parse().ok()?;
    let mosaic: bool = parts.next()? == "1";
    Some(EntryThumbnail {
        png_base64: Some(base64_encode(&png)),
        texture_count,
        mosaic,
        width: THUMB_DIM,
        height: THUMB_DIM,
        cached: true,
        skipped_reason: None,
    })
}

fn write_cached_thumbnail(
    cache_dir: &std::path::Path,
    key: &str,
    png: &[u8],
    texture_count: usize,
    mosaic: bool,
) {
    if std::fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    let png_path = cache_dir.join(format!("{key}.png"));
    let meta_path = cache_dir.join(format!("{key}.meta"));
    let _ = std::fs::write(&png_path, png);
    let _ = std::fs::write(
        &meta_path,
        format!("{texture_count}:{}", if mosaic { 1 } else { 0 }),
    );
    prune_thumbnail_cache(cache_dir, MAX_THUMB_CACHE_BYTES, THUMB_CACHE_EVICT_TARGET);
}

fn prune_thumbnail_cache(cache_dir: &std::path::Path, max_bytes: u64, target_bytes: u64) {
    let Ok(rd) = std::fs::read_dir(cache_dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("png") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let sz = meta.len();
        let mt = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        total = total.saturating_add(sz);
        files.push((p, sz, mt));
    }
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(_, _, mt)| *mt);
    for (p, sz, _) in files {
        if total <= target_bytes {
            break;
        }
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(p.with_extension("meta"));
        total = total.saturating_sub(sz);
    }
}

fn file_version_tag(path: &std::path::Path) -> String {
    match std::fs::metadata(path) {
        Ok(m) => {
            let mtime = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            format!("{}:{mtime}", m.len())
        }
        Err(_) => "0:0".into(),
    }
}

#[tauri::command]
pub async fn get_entry_thumbnail(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
) -> Result<EntryThumbnail, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let bcpack = state.bcpack_tables_for(&prof);
    let cache_dir = pdir.join("cache").join("thumbs");

    tokio::task::spawn_blocking(move || {
        let skipped = |reason: &str| EntryThumbnail {
            png_base64: None,
            texture_count: 0,
            mosaic: false,
            width: THUMB_DIM,
            height: THUMB_DIM,
            cached: false,
            skipped_reason: Some(reason.into()),
        };

        let bcpack_ref = bcpack.as_ref().map(|(_, t)| t.as_ref());

        // Case 1: Loose `.ttpf` texture store.
        if archive_virtual_path.to_ascii_lowercase().ends_with(".ttpf") {
            let staged_bytes = load_staged_ttpf_payload(&pdir, &archive_virtual_path);
            let (version_tag, store_size) = if let Some(ref sb) = staged_bytes {
                (format!("staged:{}", sha256_hex(sb)), sb.len() as u64)
            } else {
                let segs = safe_virtual_rel_path(&archive_virtual_path)?;
                let mut ttpf_path = prof.game_dir.clone();
                for seg in segs {
                    ttpf_path.push(seg);
                }
                let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
                let sz = std::fs::metadata(&contained)
                    .map_err(|e| e.to_string())?
                    .len();
                (file_version_tag(&contained), sz)
            };
            if store_size > MAX_TTPF_AUTO_THUMB_BYTES {
                return Ok(skipped("large_ttpf"));
            }
            let key = thumbnail_cache_key(
                &archive_virtual_path,
                &entry_name64_hex,
                type_id,
                &version_tag,
            );
            if let Some(hit) = read_cached_thumbnail(&cache_dir, &key) {
                return Ok(hit);
            }
            let store = if let Some(sb) = staged_bytes {
                TtpfStore::from_bytes(sb).map_err(|e| e.to_string())?
            } else {
                let segs = safe_virtual_rel_path(&archive_virtual_path)?;
                let mut ttpf_path = prof.game_dir.clone();
                for seg in segs {
                    ttpf_path.push(seg);
                }
                let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
                TtpfStore::open(&contained).map_err(|e| e.to_string())?
            };
            if store.has_bcpack_chunks() && bcpack_ref.is_none() {
                return Ok(skipped("bcpack_tables_required"));
            }
            let texs = store.textures().map_err(|e| e.to_string())?;
            let total_tex = texs.len();
            let mut decoded = Vec::new();
            for t in texs.iter().take(4) {
                if let Ok(rgba) = store.decode_texture_rgba(t, bcpack_ref) {
                    decoded.push((rgba, t.width, t.height));
                }
            }
            if decoded.is_empty() {
                return Ok(skipped("decode_unavailable"));
            }
            let (png, mosaic) = compose_thumbnail_png(&decoded, THUMB_DIM)?;
            write_cached_thumbnail(&cache_dir, &key, &png, total_tex, mosaic);
            return Ok(EntryThumbnail {
                png_base64: Some(base64_encode(&png)),
                texture_count: total_tex,
                mosaic,
                width: THUMB_DIM,
                height: THUMB_DIM,
                cached: false,
                skipped_reason: None,
            });
        }

        // Case 2: `.ztd` texture dictionary inside RPF9 archive (type 5).
        if archive_virtual_path == LOOSE_FILES_ARCHIVE || type_id != 5 {
            return Ok(skipped("not_texture_container"));
        }
        let h64 = u64::from_str_radix(
            entry_name64_hex
                .trim_start_matches("0x")
                .trim_start_matches("0X"),
            16,
        )
        .map_err(|e| format!("invalid hash64: {e}"))?;
        let staged_opt = load_staged_payload_with_meta(&pdir, &archive_virtual_path, h64, type_id);
        let version_tag = if let Some((ref sb, sv)) = staged_opt {
            format!("staged:{}:{}", sha256_hex(sb), sv.unwrap_or(0))
        } else {
            let outer = resolve_outer_archive_rel_path(&archive_virtual_path);
            let outer_path = prof.game_dir.join(outer);
            file_version_tag(&outer_path)
        };
        let key = thumbnail_cache_key(
            &archive_virtual_path,
            &entry_name64_hex,
            type_id,
            &version_tag,
        );
        if let Some(hit) = read_cached_thumbnail(&cache_dir, &key) {
            return Ok(hit);
        }

        let archive = open_nested_chain(&prof.game_dir, &archive_virtual_path, keys.as_ref())?;
        let entry = archive
            .entries()
            .iter()
            .find(|e| e.name64 == h64 && e.location.type_id == type_id)
            .or_else(|| archive.find_entry_by_name64(h64))
            .ok_or_else(|| format!("entry {entry_name64_hex} not found"))?;
        let (data, staged_v_sz) = if let Some((sb, sv)) = staged_opt {
            (sb, sv)
        } else {
            (
                archive
                    .read_entry(entry, keys.as_ref())
                    .map_err(|e| e.to_string())?,
                None,
            )
        };
        let v_sz = staged_v_sz
            .map(|v| (v & 0x7FFF_FFF0) as usize)
            .unwrap_or_else(|| {
                entry
                    .location
                    .virtual_word
                    .map(|w| (w & 0x7FFF_FFF0) as usize)
                    .unwrap_or(0)
            });
        let dict = match ZtdDictionary::parse(&data, v_sz) {
            Ok(d) => d,
            Err(_) => return Ok(skipped("invalid_ztd")),
        };
        let total_tex = dict.textures.len();
        let mut decoded = Vec::new();
        for (i, t) in dict.textures.iter().enumerate().take(4) {
            if let Ok(rgba) = dict.decode_rgba(&data, i) {
                decoded.push((rgba, t.width as u32, t.height as u32));
            }
        }
        if decoded.is_empty() {
            return Ok(skipped("decode_unavailable"));
        }
        let (png, mosaic) = compose_thumbnail_png(&decoded, THUMB_DIM)?;
        write_cached_thumbnail(&cache_dir, &key, &png, total_tex, mosaic);
        Ok(EntryThumbnail {
            png_base64: Some(base64_encode(&png)),
            texture_count: total_tex,
            mosaic,
            width: THUMB_DIM,
            height: THUMB_DIM,
            cached: false,
            skipped_reason: None,
        })
    })
    .await
    .map_err(|e| format!("thumbnail worker panicked: {e}"))?
}

#[cfg(test)]
mod dev_sandbox_tests {
    use super::*;
    use vicevi_crypto::{scan_pe64_key_material, MemoryKeyProvider};

    #[test]
    fn seeded_dev_mods_pass_preflight_and_auto_merge() {
        let tmp = tempfile::tempdir().unwrap();
        let game_dir = tmp.path().join("game");
        let profile_dir = tmp.path().join("profile");

        let fx = generate_synthetic_game_dir(&game_dir).unwrap();
        seed_dev_sandbox_mods(&profile_dir).unwrap();

        let mgr = ModManager::open(&profile_dir).unwrap();
        assert_eq!(mgr.list_mods().len(), 2);

        let keymat = scan_pe64_key_material(&fx.exe_path).unwrap();
        let keys = MemoryKeyProvider::from_discovered("dev-test", keymat).into_arc();

        let pf = mgr.check_deploy(&game_dir, keys.as_ref()).unwrap();
        assert!(pf.ok, "preflight failed: {:?}", pf.errors);
        assert!(
            pf.conflicts
                .iter()
                .any(|c| c.entry_path == "data/handling.meta"
                    && c.resolution == "auto_merge_structural"),
            "expected auto_merge_structural on data/handling.meta, got {:?}",
            pf.conflicts
        );
    }

    #[test]
    fn safe_reset_sandbox_refuses_unmarked_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let user_dir = tmp.path().join("important_user_data");
        let default_sandbox = tmp.path().join("dev-sandbox");
        std::fs::create_dir_all(&user_dir).unwrap();
        std::fs::write(user_dir.join("precious.txt"), b"keep me").unwrap();

        let err = safe_reset_sandbox_dir(&user_dir, &default_sandbox).unwrap_err();
        assert!(err.contains(SANDBOX_MARKER_FILE));
        assert!(user_dir.join("precious.txt").is_file());

        // Marked sandbox directory CAN be reset safely.
        write_sandbox_marker(&user_dir).unwrap();
        safe_reset_sandbox_dir(&user_dir, &default_sandbox).unwrap();
        assert!(!user_dir.exists());
    }

    #[test]
    fn ensure_within_dir_blocks_escape() {
        let tmp = tempfile::tempdir().unwrap();
        let game_dir = tmp.path().join("game");
        let outside = tmp.path().join("secret.txt");
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(&outside, b"top-secret").unwrap();
        let inside = game_dir.join("common.rpf");
        std::fs::write(&inside, b"ok").unwrap();

        assert!(ensure_within_dir(&game_dir, &inside).is_ok());
        assert!(ensure_within_dir(&game_dir, &outside).is_err());
    }

    #[test]
    fn sanitize_batch_rel_path_strips_traversal() {
        let p = sanitize_batch_rel_path("../common.rpf\\..\\data/handling.meta").unwrap();
        assert_eq!(p, PathBuf::from("common.rpf/data/handling.meta"));
        assert!(sanitize_batch_rel_path("../../..").is_err());
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;

    #[test]
    fn validate_github_repo_accepts_clean_and_rejects_bad() {
        assert_eq!(
            validate_github_repo("example-org/ViceVI").unwrap(),
            "example-org/ViceVI"
        );
        assert_eq!(
            validate_github_repo("https://github.com/example-org/ViceVI.git").unwrap(),
            "example-org/ViceVI"
        );
        assert!(validate_github_repo("").is_err());
        assert!(validate_github_repo("only-one-part").is_err());
        assert!(validate_github_repo("a/b/c").is_err());
        assert!(validate_github_repo("../ViceVI").is_err());
        assert!(validate_github_repo("owner/repo name").is_err());
    }

    #[test]
    fn validate_release_url_enforces_strict_github_releases() {
        assert!(validate_release_url(
            "https://github.com/baragouinneur/ViceVI/releases/tag/v0.2.0"
        )
        .is_ok());
        assert!(validate_release_url(
            "https://github.com/baragouinneur/ViceVI/releases/download/v0.2.0/ViceVI.exe"
        )
        .is_ok());
        assert!(validate_release_url("https://github.com/baragouinneur/ViceVI").is_err());
        assert!(validate_release_url(
            "https://github.com/baragouinneur/ViceVI/releases/../../evil"
        )
        .is_err());
        assert!(
            validate_release_url("https://github.com/o/r/releases/tag/v1?x=1&cmd=calc").is_err()
        );
        assert!(validate_release_url("https://github.com/o/r/releases/tag/v1\"calc").is_err());
        assert!(
            validate_release_url("https://evil.example/baragouinneur/ViceVI/releases/tag/v1")
                .is_err()
        );
        assert!(validate_release_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn validate_official_download_url_locks_repository() {
        assert!(validate_official_download_url(
            "https://github.com/baragouinneur/ViceVI/releases/download/v0.2.0/ViceVI-setup.exe",
            "baragouinneur/ViceVI"
        )
        .is_ok());
        assert!(validate_official_download_url(
            "https://github.com/attacker/ViceVI/releases/download/v0.2.0/ViceVI-setup.exe",
            "baragouinneur/ViceVI"
        )
        .is_err());
        assert!(validate_official_download_url(
            "https://github.com/baragouinneur/ViceVI/releases/tag/v0.2.0",
            "baragouinneur/ViceVI"
        )
        .is_err());
    }

    #[test]
    fn parse_sha256sums_matches_standard_and_binary_star_formats() {
        let sums = "\
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  ViceVI_0.2.0_x64-setup.exe
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef *ViceVI-linux-x86_64
not_a_hash  ViceVI_bad.exe
";
        assert_eq!(
            parse_sha256sums(sums, "ViceVI_0.2.0_x64-setup.exe").as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert_eq!(
            parse_sha256sums(sums, "ViceVI-linux-x86_64").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert!(parse_sha256sums(sums, "ViceVI_bad.exe").is_none());
        assert!(parse_sha256sums(sums, "missing.exe").is_none());
    }

    #[test]
    fn is_newer_semver_compares_correctly() {
        assert!(is_newer_semver("0.1.0", "v0.1.1"));
        assert!(is_newer_semver("0.1.0", "0.2.0"));
        assert!(is_newer_semver("0.1.0", "1.0.0"));
        assert!(is_newer_semver("0.2.0-rc.1", "0.2.0"));
        assert!(!is_newer_semver("0.1.0", "v0.1.0"));
        assert!(!is_newer_semver("0.2.0", "v0.1.9"));
        assert!(!is_newer_semver("0.2.0", "0.2.0-beta.1"));
        assert!(!is_newer_semver("0.1.0", "invalid"));
    }

    #[test]
    fn pick_platform_asset_matches_current_os() {
        let assets = vec![
            (
                "ViceVI_0.2.0_x64-setup.exe".into(),
                "https://github.com/o/r/releases/download/v0.2.0/setup.exe".into(),
            ),
            (
                "ViceVI_0.2.0_aarch64.dmg".into(),
                "https://github.com/o/r/releases/download/v0.2.0/app.dmg".into(),
            ),
            (
                "ViceVI_0.2.0_amd64.AppImage".into(),
                "https://github.com/o/r/releases/download/v0.2.0/app.AppImage".into(),
            ),
        ];
        let picked = pick_platform_asset(&assets).expect("should match current OS");
        assert!(picked.1.starts_with("https://github.com/"));
    }

    #[test]
    fn detect_windows_install_mode_distinguishes_nsis_msi_and_portable() {
        let tmp = tempfile::tempdir().unwrap();
        let nsis_dir = tmp.path().join("custom_nsis");
        std::fs::create_dir_all(&nsis_dir).unwrap();
        std::fs::write(nsis_dir.join("uninstall.exe"), b"stub").unwrap();
        assert_eq!(
            detect_windows_install_mode(&nsis_dir.join("ViceVI.exe")),
            InstallMode::WindowsNsis
        );
        assert_eq!(
            detect_windows_install_mode(std::path::Path::new(
                r"C:\Users\Alex\AppData\Local\ViceVI\ViceVI.exe"
            )),
            InstallMode::WindowsNsis
        );
        assert_eq!(
            detect_windows_install_mode(std::path::Path::new(
                r"C:\Program Files\ViceVI\ViceVI.exe"
            )),
            InstallMode::WindowsMsi
        );
        assert_eq!(
            detect_windows_install_mode(std::path::Path::new(
                r"D:\Tools\ViceVI-windows-x86_64.exe"
            )),
            InstallMode::WindowsPortable
        );
    }

    #[test]
    fn detect_linux_install_mode_distinguishes_appimage_deb_and_portable() {
        assert_eq!(
            detect_linux_install_mode(
                std::path::Path::new("/tmp/.mount_ViceVI/usr/bin/vicevi-desktop"),
                Some("/home/user/Apps/ViceVI.AppImage")
            ),
            InstallMode::LinuxAppImage
        );
        assert_eq!(
            detect_linux_install_mode(std::path::Path::new("/usr/bin/vicevi-desktop"), None),
            InstallMode::LinuxDeb
        );
        assert_eq!(
            detect_linux_install_mode(std::path::Path::new("/opt/vicevi/vicevi-desktop"), None),
            InstallMode::LinuxDeb
        );
        assert_eq!(
            detect_linux_install_mode(
                std::path::Path::new("/home/user/bin/ViceVI-linux-x86_64"),
                Some("")
            ),
            InstallMode::LinuxPortable
        );
    }

    #[test]
    fn detect_macos_install_mode_distinguishes_bundle_and_portable() {
        assert_eq!(
            detect_macos_install_mode(std::path::Path::new(
                "/Applications/ViceVI.app/Contents/MacOS/vicevi-desktop"
            )),
            InstallMode::MacosApp
        );
        assert_eq!(
            detect_macos_install_mode(std::path::Path::new("/Users/alex/bin/ViceVI-macos")),
            InstallMode::MacosPortable
        );
    }

    #[test]
    fn pick_platform_asset_for_mode_selects_exact_distribution() {
        let base = "https://github.com/baragouinneur/ViceVI/releases/download/v0.2.0";
        let assets = vec![
            ("SHA256SUMS.txt".into(), format!("{base}/SHA256SUMS.txt")),
            (
                "ViceVI-linux-x86_64".into(),
                format!("{base}/ViceVI-linux-x86_64"),
            ),
            ("ViceVI-macos".into(), format!("{base}/ViceVI-macos")),
            (
                "ViceVI-windows-x86_64.exe".into(),
                format!("{base}/ViceVI-windows-x86_64.exe"),
            ),
            (
                "ViceVI_0.2.0_aarch64.dmg".into(),
                format!("{base}/ViceVI_0.2.0_aarch64.dmg"),
            ),
            (
                "ViceVI_0.2.0_amd64.AppImage".into(),
                format!("{base}/ViceVI_0.2.0_amd64.AppImage"),
            ),
            (
                "ViceVI_0.2.0_amd64.deb".into(),
                format!("{base}/ViceVI_0.2.0_amd64.deb"),
            ),
            (
                "ViceVI_0.2.0_x64-setup.exe".into(),
                format!("{base}/ViceVI_0.2.0_x64-setup.exe"),
            ),
            (
                "ViceVI_0.2.0_x64_en-US.msi".into(),
                format!("{base}/ViceVI_0.2.0_x64_en-US.msi"),
            ),
        ];

        assert_eq!(
            pick_platform_asset_for_mode(&assets, InstallMode::WindowsNsis)
                .unwrap()
                .0,
            "ViceVI_0.2.0_x64-setup.exe"
        );
        assert_eq!(
            pick_platform_asset_for_mode(&assets, InstallMode::WindowsMsi)
                .unwrap()
                .0,
            "ViceVI_0.2.0_x64_en-US.msi"
        );
        assert_eq!(
            pick_platform_asset_for_mode(&assets, InstallMode::WindowsPortable)
                .unwrap()
                .0,
            "ViceVI-windows-x86_64.exe"
        );
        assert_eq!(
            pick_platform_asset_for_mode(&assets, InstallMode::LinuxAppImage)
                .unwrap()
                .0,
            "ViceVI_0.2.0_amd64.AppImage"
        );
        assert_eq!(
            pick_platform_asset_for_mode(&assets, InstallMode::LinuxDeb)
                .unwrap()
                .0,
            "ViceVI_0.2.0_amd64.deb"
        );
        assert_eq!(
            pick_platform_asset_for_mode(&assets, InstallMode::LinuxPortable)
                .unwrap()
                .0,
            "ViceVI-linux-x86_64"
        );
        assert_eq!(
            pick_platform_asset_for_mode(&assets, InstallMode::MacosApp)
                .unwrap()
                .0,
            "ViceVI_0.2.0_aarch64.dmg"
        );
        assert_eq!(
            pick_platform_asset_for_mode(&assets, InstallMode::MacosPortable)
                .unwrap()
                .0,
            "ViceVI-macos"
        );
    }

    #[test]
    fn determine_apply_strategy_matches_mode_and_asset() {
        assert_eq!(
            determine_apply_strategy(InstallMode::WindowsNsis, "ViceVI_0.3.1_x64-setup.exe"),
            ApplyStrategy::WindowsNsisSilent
        );
        assert_eq!(
            determine_apply_strategy(InstallMode::WindowsPortable, "ViceVI_0.3.1_x64-setup.exe"),
            ApplyStrategy::WindowsNsisSilent
        );
        assert_eq!(
            determine_apply_strategy(InstallMode::WindowsMsi, "ViceVI_0.3.1_x64_en-US.msi"),
            ApplyStrategy::WindowsMsiPassive
        );
        assert_eq!(
            determine_apply_strategy(InstallMode::WindowsPortable, "ViceVI-windows-x86_64.exe"),
            ApplyStrategy::WindowsPortableSwap
        );
        assert_eq!(
            determine_apply_strategy(InstallMode::LinuxAppImage, "ViceVI_0.3.1_amd64.AppImage"),
            ApplyStrategy::UnixSelfSwap
        );
        assert_eq!(
            determine_apply_strategy(InstallMode::LinuxAppImage, "ViceVI_0.3.1_amd64.deb"),
            ApplyStrategy::OpenPackageFallback
        );
        assert_eq!(
            determine_apply_strategy(InstallMode::LinuxPortable, "ViceVI-linux-x86_64"),
            ApplyStrategy::UnixSelfSwap
        );
        assert_eq!(
            determine_apply_strategy(InstallMode::LinuxDeb, "ViceVI_0.3.1_amd64.deb"),
            ApplyStrategy::OpenPackageFallback
        );
        assert_eq!(
            determine_apply_strategy(InstallMode::MacosApp, "ViceVI_0.3.1_aarch64.dmg"),
            ApplyStrategy::OpenPackageFallback
        );
        assert_eq!(
            determine_apply_strategy(InstallMode::MacosPortable, "ViceVI-macos"),
            ApplyStrategy::UnixSelfSwap
        );
        assert_eq!(
            determine_apply_strategy(InstallMode::MacosPortable, "ViceVI_0.3.1_aarch64.dmg"),
            ApplyStrategy::OpenPackageFallback
        );
    }

    #[test]
    fn pending_update_persistence_verifies_sha256_and_cleans_stale_versions() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path();
        let payload_bytes = b"vicevi-verified-binary-v0.3.1";
        let payload_path = cache.join("ViceVI_0.3.1_x64-setup.exe");
        std::fs::write(&payload_path, payload_bytes).unwrap();
        let sha = hex::encode(Sha256::digest(payload_bytes));

        let pending = PendingUpdate {
            version: "0.3.1".into(),
            current_version: "0.3.0".into(),
            file_path: payload_path.display().to_string(),
            file_name: "ViceVI_0.3.1_x64-setup.exe".into(),
            sha256: sha,
            bytes_written: payload_bytes.len() as u64,
            install_mode: InstallMode::WindowsNsis,
            auto_apply_supported: true,
            release_notes: Some("Release notes".into()),
            release_url: Some("https://github.com/baragouinneur/ViceVI/releases/tag/v0.3.1".into()),
            downloaded_at: "2026-12-27T12:00:00Z".into(),
        };
        save_pending_update(cache, &pending).unwrap();

        // Valid pending update loads cleanly for older current version.
        let loaded = load_valid_pending_update(cache, "0.3.0").expect("should load valid update");
        assert_eq!(loaded, pending);

        // Tampered payload is deleted and rejected.
        std::fs::write(&payload_path, b"corrupted-payload").unwrap();
        assert!(load_valid_pending_update(cache, "0.3.0").is_none());
        assert!(!payload_path.exists());
        assert!(!pending_update_meta_path(cache).exists());

        // Already-upgraded version cleans stale cache and metadata.
        std::fs::write(&payload_path, payload_bytes).unwrap();
        save_pending_update(cache, &pending).unwrap();
        assert!(load_valid_pending_update(cache, "0.3.1").is_none());
        assert!(!payload_path.exists());
        assert!(!pending_update_meta_path(cache).exists());
    }

    #[cfg(unix)]
    #[test]
    fn unix_atomic_replace_binary_swaps_and_sets_exec_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("new_vicevi");
        let dst = tmp.path().join("vicevi");
        std::fs::write(&src, b"new-binary").unwrap();
        std::fs::write(&dst, b"old-binary").unwrap();

        atomic_unix_replace_binary(&src, &dst).unwrap();

        assert_eq!(std::fs::read(&dst).unwrap(), b"new-binary");
        let mode = std::fs::metadata(&dst).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }

    #[test]
    fn encode_staged_text_payload_round_trips_gxt_and_rbf0() {
        // GXT (0DRP) binary round-trip matching TextTableInspector JSON shape
        let tbl = TextTable {
            groups: 1,
            string_pages: 1,
            entries: vec![vicevi_assets::metadata::gxt::TextTableEntry {
                hash: vicevi_rpf9::joaat(b"HELLO_MSG"),
                hash_hex: format!("0x{:08X}", vicevi_rpf9::joaat(b"HELLO_MSG")),
                text: "Hello original".into(),
            }],
        };
        let orig_gxt = tbl.to_bytes().unwrap();
        let json_payload = serde_json::json!({
            "groups": 1,
            "string_pages": 1,
            "entries": [{
                "hash_hex": format!("0x{:08X}", vicevi_rpf9::joaat(b"HELLO_MSG")),
                "text": "Hello ViceVI v0.4.0"
            }]
        })
        .to_string();
        let (kind_tag, encoded_gxt) =
            encode_staged_text_payload(AssetKind::TextTable, &orig_gxt, &json_payload).unwrap();
        assert_eq!(kind_tag, "gxt");
        let reparsed_gxt = TextTable::parse(&encoded_gxt).unwrap();
        assert_eq!(reparsed_gxt.entries.len(), 1);
        assert_eq!(reparsed_gxt.entries[0].text, "Hello ViceVI v0.4.0");

        // RBF0 XML round-trip
        let xml = "<Config>\n  <Value>42</Value>\n</Config>\n";
        let (rbf_tag, encoded_rbf) =
            encode_staged_text_payload(AssetKind::MetadataRbf0, &[], xml).unwrap();
        assert_eq!(rbf_tag, "rbf0");
        assert!(encoded_rbf.starts_with(b"RBF0"));
        let decoded_xml = rbf0_to_xml(&encoded_rbf).unwrap();
        assert!(decoded_xml.contains("<Config>"));
        assert!(decoded_xml.contains("<Value>42</Value>"));
    }

    #[test]
    fn resolve_outer_archive_and_ttpf_key_match_conventions() {
        assert_eq!(
            resolve_outer_archive_rel_path("common.rpf/nested.rpf"),
            "common.rpf"
        );
        assert_eq!(
            resolve_outer_archive_rel_path("update/common.rpf::inner.rpf"),
            "update/common.rpf"
        );
        assert_eq!(resolve_outer_archive_rel_path("common.rpf"), "common.rpf");
        assert_eq!(
            resolve_outer_archive_rel_path("textures/ui.ttpf"),
            "textures/ui.ttpf"
        );
        assert_eq!(
            ttpf_staged_key("textures/ui.ttpf"),
            (name64("textures/ui.ttpf"), 0xFF)
        );
    }

    #[test]
    fn build_archive_header_info_reports_synthetic_archive_metadata() {
        let tmp = tempfile::tempdir().unwrap();
        generate_synthetic_game_dir(tmp.path()).unwrap();
        let mat =
            vicevi_crypto::scan_pe64_key_material(&tmp.path().join("game_scarlett_master.exe"))
                .unwrap();
        let keys = vicevi_crypto::MemoryKeyProvider::from_discovered("synthetic-test", mat);
        let archive = Archive::open_file(&tmp.path().join("common.rpf"), &keys).unwrap();
        let info = build_archive_header_info(&archive, &keys, "common.rpf");
        assert_eq!(info.archive_virtual_path, "common.rpf");
        assert!(info.entry_count > 0);
        assert!(!info.columns.is_empty());
        assert!(info.columns.iter().any(|c| c.name == "name64" && c.known));
        assert!(info.can_rebuild_safely);
        assert!(info.rebuild_refusals.is_empty());
        assert!(!info.section_b_chunks.is_empty());
    }

    #[test]
    fn v045_research_and_patch_preview_helpers_work_on_synthetic_archive() {
        let tmp = tempfile::tempdir().unwrap();
        generate_synthetic_game_dir(tmp.path()).unwrap();
        let mat =
            vicevi_crypto::scan_pe64_key_material(&tmp.path().join("game_scarlett_master.exe"))
                .unwrap();
        let keys = vicevi_crypto::MemoryKeyProvider::from_discovered("synthetic-test", mat);
        let archive = Archive::open_file(&tmp.path().join("common.rpf"), &keys).unwrap();
        let entry = archive
            .find_entry_by_name64(name64("data/version.txt"))
            .unwrap();
        let orig = archive.read_entry(entry, &keys).unwrap();
        let orig_str = String::from_utf8_lossy(&orig).to_string();

        // Read-only Research report
        let report = inspect_entry_research_helper(
            &archive,
            &format!("0x{:016x}", entry.name64),
            entry.location.type_id,
            "xml_text",
            &keys,
        )
        .unwrap();
        assert!(report.read_only);
        assert_eq!(report.byte_len, orig.len());

        // Live patch preview (valid text replace)
        let first_word = orig_str.split_whitespace().next().unwrap_or("1");
        let patch = ModPatch {
            archive: Some("common.rpf".into()),
            path: "data/version.txt".into(),
            display_path: None,
            type_id: Some(entry.location.type_id),
            virtual_size: None,
            base_sha256: Some(sha256_hex(&orig)),
            file: None,
            op: vec![PatchOp::Text {
                find: first_word.to_string(),
                replace: "VICEVI_TEST".into(),
                count: orig_str.matches(first_word).count(),
            }],
        };
        let preview = preview_mod_patch_helper(&archive, &patch, None, &keys).unwrap();
        assert!(preview.ok, "preview failed: {:?}", preview.error);
        assert!(preview.after_text.contains("VICEVI_TEST"));
    }
}

// ---------------------------------------------------------------------------
// Jalon 2 — Vehicle Studio / 3D Assembly Helpers & Tauri IPC Commands
// ---------------------------------------------------------------------------

const MAX_COMPANION_ZTDS: usize = 12;
const MAX_COMPANION_ZTD_BYTES: u64 = 16 * 1024 * 1024;
const MAX_STUDIO_RIMS: usize = 24;

pub(crate) fn discover_ttpf_paths(game_dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut dirs = vec![game_dir.join("data").join("ttdb")];
    if let Ok(rd) = std::fs::read_dir(game_dir.join("pack")) {
        for entry in rd.flatten() {
            let p = entry.path().join("data").join("ttdb");
            if p.is_dir() {
                dirs.push(p);
            }
        }
    }
    for dir in dirs {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("ttpf"))
                {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

fn split_folder_and_base_stem(display_name: &str) -> (String, String, bool) {
    let norm = display_name.replace('\\', "/");
    let (folder, file) = match norm.rsplit_once('/') {
        Some((f, name)) => (f.to_ascii_lowercase(), name),
        None => (String::new(), norm.as_str()),
    };
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let stem_lower = stem.to_ascii_lowercase();
    let is_hi = stem_lower.ends_with("_hi") || stem_lower.ends_with("+hi");
    let base = stem_lower
        .strip_suffix("_hi")
        .or_else(|| stem_lower.strip_suffix("+hi"))
        .or_else(|| stem_lower.strip_suffix("_mid"))
        .unwrap_or(&stem_lower)
        .to_string();
    (folder, base, is_hi)
}

#[allow(clippy::too_many_arguments)]
fn collect_vehicle_texture_catalog(
    archive: &Archive,
    archive_virtual_path: &str,
    pdir: &std::path::Path,
    game_dir: &std::path::Path,
    entry_display_name: &str,
    keys: &dyn vicevi_crypto::KeyProvider,
    names: &std::sync::Mutex<vicevi_names::NameRegistry>,
    plat: &PlatformProfile,
) -> TextureCatalog {
    let mut catalog = TextureCatalog::default();
    let (folder, base_stem, _) = split_folder_and_base_stem(entry_display_name);
    let mut companions_loaded = 0usize;

    let guard = names.lock().unwrap_or_else(|e| e.into_inner());
    let mut candidates: Vec<(&vicevi_rpf9::Entry, String, u8)> = Vec::new();
    for e in archive.entries() {
        if e.location.type_id != 5 {
            continue;
        }
        let disp = guard
            .resolve(e.name64, e.joaat, e.location.type_id, plat)
            .display_name;
        let (efolder, ebase, ehi) = split_folder_and_base_stem(&disp);
        let priority = if ebase == base_stem && !ehi {
            0
        } else if ebase == base_stem && ehi {
            1
        } else if ebase == "vehshare" || ebase == "vehicles_shared" {
            2
        } else if !folder.is_empty() && efolder == folder {
            3
        } else {
            continue;
        };
        if e.location.decoded_size <= MAX_COMPANION_ZTD_BYTES {
            candidates.push((e, disp, priority));
        }
    }
    drop(guard);

    candidates.sort_by_key(|(_, name, p)| (*p, name.clone()));
    for (e, disp, _) in candidates {
        if companions_loaded >= MAX_COMPANION_ZTDS {
            break;
        }
        let staged_opt =
            load_staged_payload_with_meta(pdir, archive_virtual_path, e.name64, e.location.type_id);
        let (raw_opt, v_sz) = if let Some((staged, sv)) = staged_opt {
            let v = sv
                .map(|w| (w & 0x7FFF_FFF0) as usize)
                .or_else(|| e.location.virtual_word.map(|w| (w & 0x7FFF_FFF0) as usize))
                .unwrap_or(0);
            (Some(staged), v)
        } else {
            let v = e
                .location
                .virtual_word
                .map(|w| (w & 0x7FFF_FFF0) as usize)
                .unwrap_or(0);
            (archive.read_entry(e, keys).ok(), v)
        };
        if v_sz < 0x40 {
            continue;
        }
        if let Some(raw) = raw_opt {
            if let Ok(dict) = ZtdDictionary::parse(&raw, v_sz) {
                catalog.add_companion_ztd_with_source(
                    disp,
                    dict,
                    raw,
                    archive_virtual_path.to_string(),
                    format!("0x{:016x}", e.name64),
                    e.location.type_id,
                );
                companions_loaded += 1;
            }
        }
    }

    for disk_path in discover_ttpf_paths(game_dir) {
        let rel_vpath = disk_path
            .strip_prefix(game_dir)
            .unwrap_or(&disk_path)
            .to_string_lossy()
            .replace('\\', "/");
        let staged_bytes = load_staged_ttpf_payload(pdir, &rel_vpath);
        let entry_name64_hex = format!("0x{:016x}", name64(&rel_vpath));
        catalog.add_ttpf_source(TtpfCatalogSource {
            disk_path,
            archive_path: rel_vpath,
            entry_name64_hex,
            staged_bytes,
        });
    }
    catalog
}

#[allow(clippy::too_many_arguments)]
fn find_companion_collision(
    archive: &Archive,
    archive_virtual_path: &str,
    pdir: &std::path::Path,
    game_dir: &std::path::Path,
    db_path: &std::path::Path,
    entry_display_name: &str,
    keys: &dyn vicevi_crypto::KeyProvider,
    names: &std::sync::Mutex<vicevi_names::NameRegistry>,
    plat: &PlatformProfile,
) -> Option<CollisionOverlayData> {
    let (_folder, base_stem, _) = split_folder_and_base_stem(entry_display_name);
    let col_stem_match = |disp: &str| -> Option<u8> {
        let (_ef, ebase, _) = split_folder_and_base_stem(disp);
        if ebase == base_stem {
            Some(0)
        } else if ebase == format!("{base_stem}_col") {
            Some(1)
        } else if ebase == format!("hi@{base_stem}") {
            Some(2)
        } else {
            None
        }
    };

    // 1. Check current archive first (preferring staged payload if edited).
    let mut local_candidates: Vec<(u8, String, &vicevi_rpf9::Entry)> = Vec::new();
    {
        let guard = names.lock().unwrap_or_else(|e| e.into_inner());
        for e in archive.entries() {
            if !matches!(e.location.type_id, 6 | 7) {
                continue;
            }
            if e.location.decoded_size > MAX_BINARY_REPLACE_BYTES {
                continue;
            }
            let disp = guard
                .resolve(e.name64, e.joaat, e.location.type_id, plat)
                .display_name;
            if let Some(prio) = col_stem_match(&disp) {
                local_candidates.push((prio, disp, e));
            }
        }
    }
    local_candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for (_, disp, e) in local_candidates {
        let staged_opt =
            load_staged_payload_with_meta(pdir, archive_virtual_path, e.name64, e.location.type_id);
        let (raw_opt, v_sz) = if let Some((staged, sv)) = staged_opt {
            let v = sv
                .map(|w| (w & 0x7FFF_FFF0) as usize)
                .or_else(|| e.location.virtual_word.map(|w| (w & 0x7FFF_FFF0) as usize))
                .unwrap_or(0);
            (Some(staged), v)
        } else {
            let v = e
                .location
                .virtual_word
                .map(|w| (w & 0x7FFF_FFF0) as usize)
                .unwrap_or(0);
            (archive.read_entry(e, keys).ok(), v)
        };
        if let Some(raw) = raw_opt {
            if let Ok(decoded) = decode_collision(&raw, v_sz, e.location.type_id == 7, &disp) {
                return Some(decoded.overlay);
            }
        }
    }

    // 2. Optional SQLite fallback across sibling archives.
    if db_path.exists() {
        if let Ok(db) = IndexDb::open(db_path) {
            if let Ok(page) = run_search(
                &db,
                &SearchQuery {
                    text: base_stem.clone(),
                    limit: 32,
                    ..Default::default()
                },
            ) {
                let mut db_hits: Vec<(u8, String, EntryRow)> = page
                    .items
                    .into_iter()
                    .filter(|r| {
                        matches!(r.type_id, 6 | 7)
                            && r.archive_path != archive_virtual_path
                            && (r.decoded_size as u64) <= MAX_BINARY_REPLACE_BYTES
                    })
                    .filter_map(|r| {
                        col_stem_match(&r.display_name).map(|p| (p, r.display_name.clone(), r))
                    })
                    .collect();
                db_hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                for (_, disp, row) in db_hits {
                    let Ok(sib_arch) = open_nested_chain(game_dir, &row.archive_path, keys) else {
                        continue;
                    };
                    let Ok(h64) = u64::from_str_radix(
                        row.name64_hex
                            .trim_start_matches("0x")
                            .trim_start_matches("0X"),
                        16,
                    ) else {
                        continue;
                    };
                    let tid = row.type_id as u8;
                    let Some(e) = sib_arch
                        .entries()
                        .iter()
                        .find(|e| e.name64 == h64 && e.location.type_id == tid)
                    else {
                        continue;
                    };
                    let staged_opt =
                        load_staged_payload_with_meta(pdir, &row.archive_path, e.name64, tid);
                    let (raw_opt, v_sz) = if let Some((staged, sv)) = staged_opt {
                        let v = sv
                            .map(|w| (w & 0x7FFF_FFF0) as usize)
                            .or_else(|| e.location.virtual_word.map(|w| (w & 0x7FFF_FFF0) as usize))
                            .unwrap_or(0);
                        (Some(staged), v)
                    } else {
                        let v = e
                            .location
                            .virtual_word
                            .map(|w| (w & 0x7FFF_FFF0) as usize)
                            .unwrap_or(0);
                        (sib_arch.read_entry(e, keys).ok(), v)
                    };
                    if let Some(raw) = raw_opt {
                        if let Ok(decoded) = decode_collision(&raw, v_sz, tid == 7, &disp) {
                            return Some(decoded.overlay);
                        }
                    }
                }
            }
        }
    }
    None
}

fn find_hi_variant_entry<'a>(
    archive: &'a Archive,
    entry: &'a vicevi_rpf9::Entry,
    display_name: &str,
    names: &std::sync::Mutex<vicevi_names::NameRegistry>,
    plat: &PlatformProfile,
) -> (bool, Option<&'a vicevi_rpf9::Entry>) {
    let (folder, base, viewing_hi) = split_folder_and_base_stem(display_name);
    let guard = names.lock().unwrap_or_else(|e| e.into_inner());
    let mut sibling: Option<&'a vicevi_rpf9::Entry> = None;
    for e in archive.entries() {
        if e.location.type_id != entry.location.type_id || e.name64 == entry.name64 {
            continue;
        }
        let disp = guard
            .resolve(e.name64, e.joaat, e.location.type_id, plat)
            .display_name;
        let (efolder, ebase, ehi) = split_folder_and_base_stem(&disp);
        if efolder == folder && ebase == base && ehi != viewing_hi {
            sibling = Some(e);
            break;
        }
    }
    let has_hi = viewing_hi || sibling.is_some();
    (has_hi, sibling)
}

fn list_available_rims(
    archive: &Archive,
    archive_virtual_path: &str,
    db_path: &std::path::Path,
    names: &std::sync::Mutex<vicevi_names::NameRegistry>,
    plat: &PlatformProfile,
) -> Vec<StudioRimInfo> {
    let mut rims = Vec::new();
    let mut seen = std::collections::HashSet::new();

    {
        let guard = names.lock().unwrap_or_else(|e| e.into_inner());
        for e in archive.entries() {
            if !matches!(e.location.type_id, 2 | 4) {
                continue;
            }
            let disp = guard
                .resolve(e.name64, e.joaat, e.location.type_id, plat)
                .display_name;
            let lower = disp.to_ascii_lowercase();
            if !(lower.contains("wheel") || lower.contains("rim")) {
                continue;
            }
            let hhex = format!("0x{:016x}", e.name64);
            let key = (
                archive_virtual_path.to_string(),
                hhex.clone(),
                e.location.type_id,
            );
            if seen.insert(key) {
                let short = disp
                    .rsplit('/')
                    .next()
                    .unwrap_or(&disp)
                    .rsplit_once('.')
                    .map_or(disp.as_str(), |(s, _)| s)
                    .to_string();
                rims.push(StudioRimInfo {
                    id: short.clone(),
                    name: short,
                    archive_path: archive_virtual_path.to_string(),
                    entry_name64_hex: hhex,
                    type_id: e.location.type_id,
                });
            }
            if rims.len() >= MAX_STUDIO_RIMS {
                return rims;
            }
        }
    }

    if db_path.exists() {
        if let Ok(db) = IndexDb::open(db_path) {
            for kw in ["wheel", "rim"] {
                if rims.len() >= MAX_STUDIO_RIMS {
                    break;
                }
                if let Ok(page) = run_search(
                    &db,
                    &SearchQuery {
                        text: kw.into(),
                        limit: MAX_STUDIO_RIMS,
                        ..Default::default()
                    },
                ) {
                    for item in page.items {
                        if !matches!(item.type_id, 2 | 4) {
                            continue;
                        }
                        let tid = u8::try_from(item.type_id).unwrap_or(2);
                        let key = (item.archive_path.clone(), item.name64_hex.clone(), tid);
                        if seen.insert(key) {
                            let short = item
                                .display_name
                                .rsplit('/')
                                .next()
                                .unwrap_or(&item.display_name)
                                .rsplit_once('.')
                                .map_or(item.display_name.as_str(), |(s, _)| s)
                                .to_string();
                            rims.push(StudioRimInfo {
                                id: short.clone(),
                                name: short,
                                archive_path: item.archive_path,
                                entry_name64_hex: item.name64_hex,
                                type_id: tid,
                            });
                        }
                        if rims.len() >= MAX_STUDIO_RIMS {
                            break;
                        }
                    }
                }
            }
        }
    }

    rims
}

#[allow(clippy::too_many_arguments)]
fn build_vehicle_studio_for_entry(
    archive: &Archive,
    archive_virtual_path: &str,
    pdir: &std::path::Path,
    game_dir: &std::path::Path,
    db_path: &std::path::Path,
    entry: &vicevi_rpf9::Entry,
    data: &[u8],
    v_sz: usize,
    kind: AssetKind,
    lod_index: u8,
    use_hi_variant: bool,
    rim_override_ref: Option<(&str, &str, u8)>,
    export_options: Option<&VehicleExportOptions>,
    keys: &dyn vicevi_crypto::KeyProvider,
    names: &std::sync::Mutex<vicevi_names::NameRegistry>,
    plat: &PlatformProfile,
    bcpack_tables: Option<&BcPackTables>,
) -> Result<(Vec<u8>, VehicleStudioPayload), String> {
    let base_display = {
        let guard = names.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .resolve(entry.name64, entry.joaat, entry.location.type_id, plat)
            .display_name
    };
    let (_, _, initially_hi) = split_folder_and_base_stem(&base_display);
    let (has_hi_variant, sibling_opt) =
        find_hi_variant_entry(archive, entry, &base_display, names, plat);

    let (active_display, owned_data, active_v_sz, using_hi_variant) =
        if use_hi_variant && !initially_hi {
            if let Some(hi_entry) = sibling_opt {
                let hi_raw = archive
                    .read_entry(hi_entry, keys)
                    .map_err(|e| format!("failed to read _hi variant: {e}"))?;
                let hi_v = hi_entry
                    .location
                    .virtual_word
                    .map(|w| (w & 0x7FFF_FFF0) as usize)
                    .unwrap_or(0);
                let hi_disp = {
                    let guard = names.lock().unwrap_or_else(|e| e.into_inner());
                    guard
                        .resolve(
                            hi_entry.name64,
                            hi_entry.joaat,
                            hi_entry.location.type_id,
                            plat,
                        )
                        .display_name
                };
                (hi_disp, Some(hi_raw), hi_v, true)
            } else {
                (base_display.clone(), None, v_sz, initially_hi)
            }
        } else if !use_hi_variant && initially_hi {
            if let Some(base_entry) = sibling_opt {
                let b_raw = archive
                    .read_entry(base_entry, keys)
                    .map_err(|e| format!("failed to read base variant: {e}"))?;
                let b_v = base_entry
                    .location
                    .virtual_word
                    .map(|w| (w & 0x7FFF_FFF0) as usize)
                    .unwrap_or(0);
                let b_disp = {
                    let guard = names.lock().unwrap_or_else(|e| e.into_inner());
                    guard
                        .resolve(
                            base_entry.name64,
                            base_entry.joaat,
                            base_entry.location.type_id,
                            plat,
                        )
                        .display_name
                };
                (b_disp, Some(b_raw), b_v, false)
            } else {
                (base_display.clone(), None, v_sz, initially_hi)
            }
        } else {
            (base_display.clone(), None, v_sz, initially_hi)
        };

    let active_bytes = owned_data.as_deref().unwrap_or(data);

    let drawables: Vec<DecodedDrawable> = match kind {
        AssetKind::Fragment => decode_fragment(active_bytes, active_v_sz)
            .map(|f| f.drawables)
            .map_err(|e| e.to_string())?,
        AssetKind::Drawable => decode_drawable_or_dict(active_bytes, active_v_sz, false)
            .map(|m| m.drawables)
            .map_err(|e| e.to_string())?,
        AssetKind::DrawableDict => decode_drawable_or_dict(active_bytes, active_v_sz, true)
            .map(|m| m.drawables)
            .map_err(|e| e.to_string())?,
        _ => return Err("entry is not a supported 3D model or fragment".into()),
    };

    let mut catalog = collect_vehicle_texture_catalog(
        archive,
        archive_virtual_path,
        pdir,
        game_dir,
        &active_display,
        keys,
        names,
        plat,
    );
    for d in &drawables {
        catalog.add_embedded(&d.embedded_textures);
    }

    let collision = find_companion_collision(
        archive,
        archive_virtual_path,
        pdir,
        game_dir,
        db_path,
        &active_display,
        keys,
        names,
        plat,
    );

    let available_rims = list_available_rims(archive, archive_virtual_path, db_path, names, plat);

    let mut loaded_rim: Option<(StudioRimInfo, DecodedDrawable)> = None;
    if let Some((rim_arch_path, rim_hex, rim_tid)) = rim_override_ref {
        if let Ok(rim_h64) = u64::from_str_radix(
            rim_hex.trim_start_matches("0x").trim_start_matches("0X"),
            16,
        ) {
            let same_archive = rim_arch_path == archive_virtual_path;
            let rim_arch_owned = if same_archive {
                None
            } else {
                open_nested_chain(game_dir, rim_arch_path, keys).ok()
            };
            let target_arch = rim_arch_owned.as_ref().unwrap_or(archive);
            if let Some(re) = target_arch
                .entries()
                .iter()
                .find(|e| e.name64 == rim_h64 && e.location.type_id == rim_tid)
                .or_else(|| target_arch.find_entry_by_name64(rim_h64))
            {
                if let Ok(rraw) = target_arch.read_entry(re, keys) {
                    let rv = re
                        .location
                        .virtual_word
                        .map(|w| (w & 0x7FFF_FFF0) as usize)
                        .unwrap_or(0);
                    let is_dict = re.location.type_id == 4;
                    if let Ok(rmesh) = decode_drawable_or_dict(&rraw, rv, is_dict) {
                        if let Some(first_d) = rmesh.drawables.into_iter().next() {
                            catalog.add_embedded(&first_d.embedded_textures);
                            let rim_info = available_rims
                                .iter()
                                .find(|r| {
                                    r.archive_path == rim_arch_path
                                        && r.entry_name64_hex.eq_ignore_ascii_case(rim_hex)
                                })
                                .cloned()
                                .unwrap_or_else(|| StudioRimInfo {
                                    id: first_d.info.name.clone(),
                                    name: first_d.info.name.clone(),
                                    archive_path: rim_arch_path.to_string(),
                                    entry_name64_hex: rim_hex.to_string(),
                                    type_id: rim_tid,
                                });
                            loaded_rim = Some((rim_info, first_d));
                        }
                    }
                }
            }
        }
    }

    build_vehicle_studio_glb(StudioBuildParams {
        drawables: &drawables,
        catalog: &catalog,
        bcpack_tables,
        lod_index,
        has_hi_variant,
        using_hi_variant,
        available_rims,
        rim_override: loaded_rim.as_ref().map(|(i, d)| (i, d)),
        export_options,
        collision,
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn load_vehicle_studio(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
    lod_index: Option<u8>,
    use_hi_variant: Option<bool>,
    rim_archive_path: Option<String>,
    rim_name64_hex: Option<String>,
    rim_type_id: Option<u8>,
) -> Result<VehicleStudioPayload, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let names = state.names_for(&prof, &pdir.join("names.json"));
    let plat = PlatformProfile::for_kind(prof.platform);
    let bcpack_arc = state.bcpack_tables_for(&prof).map(|(_, t)| t);

    let hash64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;

    let archive = open_nested_chain(&prof.game_dir, &archive_virtual_path, keys.as_ref())?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == hash64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(hash64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found in {archive_virtual_path}"))?;

    let (data, staged_v_sz) = if let Some((staged, sv)) =
        load_staged_payload_with_meta(&pdir, &archive_virtual_path, hash64, entry.location.type_id)
    {
        (staged, sv)
    } else {
        (
            archive
                .read_entry(entry, keys.as_ref())
                .map_err(|e| e.to_string())?,
            None,
        )
    };
    let v_sz = staged_v_sz
        .map(|v| (v & 0x7FFF_FFF0) as usize)
        .unwrap_or_else(|| {
            entry
                .location
                .virtual_word
                .map(|w| (w & 0x7FFF_FFF0) as usize)
                .unwrap_or(0)
        });
    let ext = plat.extension_for_type(entry.location.type_id);
    let (kind, _) = classify_asset(entry.location.type_id, ext, Some(&data));

    if kind == AssetKind::Collision {
        let disp = {
            let guard = names.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .resolve(entry.name64, entry.joaat, entry.location.type_id, &plat)
                .display_name
        };
        let is_dict = entry.location.type_id == 7;
        let decoded = decode_collision(&data, v_sz, is_dict, &disp).map_err(|e| e.to_string())?;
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

    let rim_ref = match (
        rim_archive_path.as_deref(),
        rim_name64_hex.as_deref(),
        rim_type_id,
    ) {
        (Some(ap), Some(hx), Some(tid)) if !ap.is_empty() && !hx.is_empty() => Some((ap, hx, tid)),
        _ => None,
    };

    let (_, payload) = build_vehicle_studio_for_entry(
        &archive,
        &archive_virtual_path,
        &pdir,
        &prof.game_dir,
        &pdir.join("index.sqlite"),
        entry,
        &data,
        v_sz,
        kind,
        lod_index.unwrap_or(0),
        use_hi_variant.unwrap_or(false),
        rim_ref,
        None,
        keys.as_ref(),
        &names,
        &plat,
        bcpack_arc.as_deref(),
    )?;

    Ok(payload)
}

#[tauri::command]
pub fn export_vehicle_glb(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
    options: VehicleExportOptions,
    dest_path: Option<String>,
) -> Result<ExportedBinary, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let names = state.names_for(&prof, &pdir.join("names.json"));
    let plat = PlatformProfile::for_kind(prof.platform);
    let bcpack_arc = state.bcpack_tables_for(&prof).map(|(_, t)| t);

    let hash64 = u64::from_str_radix(
        entry_name64_hex
            .trim_start_matches("0x")
            .trim_start_matches("0X"),
        16,
    )
    .map_err(|e| format!("invalid hash64: {e}"))?;

    let archive = open_nested_chain(&prof.game_dir, &archive_virtual_path, keys.as_ref())?;
    let entry = archive
        .entries()
        .iter()
        .find(|e| e.name64 == hash64 && e.location.type_id == type_id)
        .or_else(|| archive.find_entry_by_name64(hash64))
        .ok_or_else(|| format!("entry {entry_name64_hex} not found in {archive_virtual_path}"))?;

    let data = archive
        .read_entry(entry, keys.as_ref())
        .map_err(|e| e.to_string())?;
    let v_sz = entry
        .location
        .virtual_word
        .map(|w| (w & 0x7FFF_FFF0) as usize)
        .unwrap_or(0);
    let ext = plat.extension_for_type(entry.location.type_id);
    let (kind, _) = classify_asset(entry.location.type_id, ext, Some(&data));

    if kind == AssetKind::Collision {
        let disp = {
            let guard = names.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .resolve(entry.name64, entry.joaat, entry.location.type_id, &plat)
                .display_name
        };
        let is_dict = entry.location.type_id == 7;
        let decoded = decode_collision(&data, v_sz, is_dict, &disp).map_err(|e| e.to_string())?;
        let (glb, summary) = collision_to_glb(&decoded).map_err(|e| e.to_string())?;
        let base_name = summary
            .names
            .first()
            .cloned()
            .unwrap_or_else(|| "collision".into());
        let filename = format!("{base_name}_collision.glb");
        if let Some(ref out_p) = dest_path {
            let trimmed = out_p.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if let Some(parent) = p.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                }
                std::fs::write(&p, &glb).map_err(|e| e.to_string())?;
            }
        }
        return Ok(ExportedBinary {
            filename,
            ext: "glb".into(),
            mime: "model/gltf-binary".into(),
            data_base64: base64_encode(&glb),
        });
    }

    let rim_ref = options.rim_override.as_ref().map(|r| {
        (
            r.archive_path.as_str(),
            r.entry_name64_hex.as_str(),
            r.type_id,
        )
    });

    let (glb, payload) = build_vehicle_studio_for_entry(
        &archive,
        &archive_virtual_path,
        &pdir,
        &prof.game_dir,
        &pdir.join("index.sqlite"),
        entry,
        &data,
        v_sz,
        kind,
        options.lod_index,
        options.use_hi_variant,
        rim_ref,
        Some(&options),
        keys.as_ref(),
        &names,
        &plat,
        bcpack_arc.as_deref(),
    )?;

    let base_name = payload
        .summary
        .names
        .first()
        .cloned()
        .unwrap_or_else(|| "model".into());
    let suffix = if options.mode.eq_ignore_ascii_case("assembled") {
        "_assembled"
    } else {
        "_raw"
    };
    let filename = format!("{base_name}{suffix}.glb");

    if let Some(ref out_p) = dest_path {
        let trimmed = out_p.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if let Some(parent) = p.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
            }
            std::fs::write(&p, &glb).map_err(|e| e.to_string())?;
        }
    }

    Ok(ExportedBinary {
        filename,
        ext: "glb".into(),
        mime: "model/gltf-binary".into(),
        data_base64: base64_encode(&glb),
    })
}

#[cfg(test)]
mod vehicle_studio_tests {
    use super::*;

    #[test]
    fn build_vehicle_studio_supports_hi_variant_livery_pose_and_rim_swap() {
        let tmp = tempfile::tempdir().unwrap();
        let fx = generate_synthetic_game_dir(tmp.path()).unwrap();
        let mat = vicevi_crypto::scan_pe64_key_material(&fx.exe_path).unwrap();
        let keys = vicevi_crypto::MemoryKeyProvider::from_discovered("synthetic-test", mat);
        let plat = PlatformProfile::xbox_series();

        let mut reg = vicevi_names::NameRegistry::new();
        reg.import_dictionary_file(&fx.dictionary_path).unwrap();
        let names = std::sync::Mutex::new(reg);

        let arch = Archive::open_file(&tmp.path().join("vehicles.rpf"), &keys).unwrap();
        let entry = arch
            .entries()
            .iter()
            .find(|e| e.name64 == name64("vehicles/vice_gt") && e.location.type_id == 3)
            .expect("vice_gt.zft missing");
        let raw = arch.read_entry(entry, &keys).unwrap();
        let v_sz = (entry.location.virtual_word.unwrap() & 0x7FFF_FFF0) as usize;
        let db_path = tmp.path().join("nonexistent.sqlite");

        // Raw base load
        let (_, base_payload) = build_vehicle_studio_for_entry(
            &arch,
            "vehicles.rpf",
            tmp.path(),
            tmp.path(),
            &db_path,
            entry,
            &raw,
            v_sz,
            AssetKind::Fragment,
            0,
            false,
            None,
            None,
            &keys,
            &names,
            &plat,
            None,
        )
        .unwrap();
        assert!(base_payload.is_vehicle);
        assert!(base_payload.has_hi_variant);
        assert!(!base_payload.using_hi_variant);
        assert_eq!(base_payload.bones.len(), 11);
        assert_eq!(base_payload.liveries.len(), 2);
        assert_eq!(base_payload.available_rims.len(), 2);
        assert!(base_payload.texture_sources.companion_ztd >= 3);
        let col = base_payload
            .collision
            .as_ref()
            .expect("companion vice_gt.zbn overlay missing");
        assert!(!col.shapes.is_empty());
        assert!(col.edge_count > 0);
        assert!(
            base_payload
                .materials
                .iter()
                .any(|m| m.diffuse_link.is_some()),
            "expected at least one material with a resolved diffuse_link"
        );

        // _hi variant + assembled export + rim swap + hidden extra_1 + door angle
        let rim = &base_payload.available_rims[0];
        let mut angles = std::collections::HashMap::new();
        angles.insert("door_dside_f".to_string(), -55.0);
        let opts = VehicleExportOptions {
            mode: "assembled".into(),
            lod_index: 0,
            use_hi_variant: true,
            bone_angles_deg: angles,
            hidden_parts: vec!["part_extra_1".into()],
            paint_recipe: vicevi_assets::model::PaintRecipe::Livery,
            primary_hex: "#18181b".into(),
            secondary_hex: "#d8e32f".into(),
            pearlescent_hex: "#ff4fd8".into(),
            livery_id: Some(base_payload.liveries[0].id.clone()),
            rim_override: None,
        };
        let (hi_glb, hi_payload) = build_vehicle_studio_for_entry(
            &arch,
            "vehicles.rpf",
            tmp.path(),
            tmp.path(),
            &db_path,
            entry,
            &raw,
            v_sz,
            AssetKind::Fragment,
            0,
            true,
            Some((
                rim.archive_path.as_str(),
                rim.entry_name64_hex.as_str(),
                rim.type_id,
            )),
            Some(&opts),
            &keys,
            &names,
            &plat,
            None,
        )
        .unwrap();
        assert!(hi_glb.starts_with(b"glTF"));
        assert!(hi_payload.using_hi_variant);
        assert!(hi_payload.summary.triangle_count > base_payload.summary.triangle_count);
    }

    #[test]
    fn v08_collision_dict_audio_export_all_and_psin_auto_harvest() {
        let tmp = tempfile::tempdir().unwrap();
        let fx = generate_synthetic_game_dir(tmp.path()).unwrap();
        let mat = vicevi_crypto::scan_pe64_key_material(&fx.exe_path).unwrap();
        let keys = vicevi_crypto::MemoryKeyProvider::from_discovered("synthetic-test", mat);

        // 1. Standalone .zbd dictionary decodes & exports collision GLB.
        let models = Archive::open_file(&tmp.path().join("models.rpf"), &keys).unwrap();
        let zbd_entry = models
            .entries()
            .iter()
            .find(|e| e.name64 == name64("models/demo_bounds") && e.location.type_id == 7)
            .expect("demo_bounds.zbd missing");
        let zbd_raw = models.read_entry(zbd_entry, &keys).unwrap();
        let zbd_v = (zbd_entry.location.virtual_word.unwrap() & 0x7FFF_FFF0) as usize;
        let dec = decode_collision(&zbd_raw, zbd_v, true, "models/demo_bounds.zbd").unwrap();
        assert!(dec.overlay.shapes.len() >= 3);
        let (glb, summary) = collision_to_glb(&dec).unwrap();
        assert!(glb.starts_with(b"glTF"));
        assert!(summary.is_collision);
        assert_eq!(summary.collision_shape_count, dec.overlay.shapes.len());

        // 2. Multi-stream AWC bank exports all 3 streams (2 WAV + 1 Opus).
        let audio = Archive::open_file(&tmp.path().join("audio.rpf"), &keys).unwrap();
        let bank_entry = audio
            .entries()
            .iter()
            .find(|e| e.name64 == name64("audio/demo_bank.awc"))
            .expect("demo_bank.awc missing");
        let bank_raw = audio.read_entry(bank_entry, &keys).unwrap();
        let awc = AwcContainer::parse(bank_raw).unwrap();
        assert_eq!(awc.summaries().len(), 3);
        let out_dir = tmp.path().join("audio_export");
        let res = export_all_awc_streams_to_dir(&awc, &out_dir).unwrap();
        assert_eq!(res.exported, 3);
        assert_eq!(res.failed, 0);
        assert_eq!(res.skipped, 0);
        let files: Vec<_> = std::fs::read_dir(&out_dir)
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(files.len(), 3);

        // 3. PSIN local auto-harvest resolves DemoRoot/enabled/speed/count from config/startup.xml.
        let data_arch = Archive::open_file(&tmp.path().join("data.rpf"), &keys).unwrap();
        let psin_entry = data_arch
            .entries()
            .iter()
            .find(|e| e.name64 == name64("meta/demo_config") && e.location.type_id == 11)
            .expect("demo_config PSIN missing");
        let psin_raw = data_arch.read_entry(psin_entry, &keys).unwrap();
        let psin = PsinContainer::parse(&psin_raw).unwrap();
        let (t64, tj) = psin.collect_hashes();
        let prof = vicevi_index::GameProfile {
            id: "v08-test".into(),
            name: "v08".into(),
            game_dir: tmp.path().to_path_buf(),
            exe_path: Some(fx.exe_path),
            external_tables_path: None,
            external_keys_path: None,
            bcpack_tables_path: None,
            platform: PlatformKind::SyntheticDemo,
            max_nested_depth: 8,
            created_at: jiff::Timestamp::now(),
            last_opened_at: jiff::Timestamp::now(),
            last_indexed_at: None,
        };
        let mut names = vicevi_names::NameRegistry::new();
        let gained = harvest_psin_hashes_local(
            &prof,
            &tmp.path().join("missing.sqlite"),
            &mut names,
            &keys,
            Some("data.rpf"),
            &t64,
            &tj,
        );
        assert!(
            gained >= 4,
            "expected >=4 resolved PSIN hashes, got {gained}"
        );
        let xml = psin.to_xml(Some(&names));
        assert!(xml.contains("<DemoRoot"));
        assert!(xml.contains("enabled=\"true\""));
    }

    #[test]
    fn find_entry_resolves_companion_ztd_from_index() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("idx.sqlite");
        let mut db = IndexDb::open(&db_path).unwrap();
        let h_hex = format!("0x{:016x}", name64("vehicles/vice_gt"));
        db.upsert_archive_and_entries(
            "vehicles.rpf",
            "vehicles.rpf",
            None,
            4096,
            0,
            "fp",
            false,
            "ok",
            None,
            &[vicevi_index::NewEntryRecord {
                entry_index: 0,
                virtual_path: "vehicles.rpf/vehicles/vice_gt.ztd".into(),
                display_name: "vehicles/vice_gt.ztd".into(),
                extension: Some("ztd".into()),
                name64_hex: h_hex.clone(),
                joaat_hex: None,
                type_id: 5,
                asset_kind: "texture_dict".into(),
                spec_coverage: "verified".into(),
                storage_form: "resource".into(),
                stored_size: 1024,
                decoded_size: 4096,
                is_encrypted: false,
                is_nested_rpf: false,
                name_source: "dictionary".into(),
            }],
        )
        .unwrap();
        let row = db
            .find_entry_by_archive_and_hash("vehicles.rpf", &h_hex, Some(5))
            .unwrap()
            .expect("companion ztd entry should be found");
        assert_eq!(row.display_name, "vehicles/vice_gt.ztd");
        assert_eq!(row.type_id, 5);
    }

    #[test]
    fn compose_thumbnail_single_and_mosaic() {
        let red = [255u8, 0, 0, 255].repeat(8 * 8);
        let green = [0u8, 255, 0, 255].repeat(8 * 8);
        let blue = [0u8, 0, 255, 255].repeat(8 * 8);

        let (single_png, single_mosaic) =
            compose_thumbnail_png(&[(red.clone(), 8, 8)], 128).unwrap();
        assert!(!single_mosaic);
        let (dec_s, sw, sh) = decode_png_rgba(&single_png).unwrap();
        assert_eq!((sw, sh), (128, 128));
        assert_eq!(&dec_s[0..4], &[255, 0, 0, 255]);

        let (mosaic_png, is_mosaic) =
            compose_thumbnail_png(&[(red, 8, 8), (green, 8, 8), (blue, 8, 8)], 128).unwrap();
        assert!(is_mosaic);
        let (dec_m, mw, mh) = decode_png_rgba(&mosaic_png).unwrap();
        assert_eq!((mw, mh), (128, 128));
        // Top-left quadrant is red, top-right is green, bottom-left is blue, bottom-right is carbon bg.
        assert_eq!(
            &dec_m[(10 * 128 + 10) * 4..(10 * 128 + 10) * 4 + 4],
            &[255, 0, 0, 255]
        );
        assert_eq!(
            &dec_m[(10 * 128 + 90) * 4..(10 * 128 + 90) * 4 + 4],
            &[0, 255, 0, 255]
        );
        assert_eq!(
            &dec_m[(90 * 128 + 10) * 4..(90 * 128 + 10) * 4 + 4],
            &[0, 0, 255, 255]
        );
        assert_eq!(
            &dec_m[(90 * 128 + 90) * 4..(90 * 128 + 90) * 4 + 4],
            &[0x1A, 0x1A, 0x1C, 0xFF]
        );
    }

    #[test]
    fn thumbnail_cache_roundtrip_and_pruning() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("thumbs");
        std::fs::create_dir_all(&cache).unwrap();

        let payload_a = vec![1u8; 600];
        let payload_b = vec![2u8; 600];
        let payload_c = vec![3u8; 600];
        std::fs::write(cache.join("a.png"), &payload_a).unwrap();
        std::fs::write(cache.join("a.meta"), "1:0").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(cache.join("b.png"), &payload_b).unwrap();
        std::fs::write(cache.join("b.meta"), "2:1").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(cache.join("c.png"), &payload_c).unwrap();
        std::fs::write(cache.join("c.meta"), "4:1").unwrap();

        assert!(read_cached_thumbnail(&cache, "b")
            .is_some_and(|t| t.cached && t.mosaic && t.texture_count == 2));

        // Total is 1800 bytes > max 1500 -> evict oldest until <= 1200 (removes "a.png" + "a.meta").
        prune_thumbnail_cache(&cache, 1500, 1200);
        assert!(!cache.join("a.png").exists());
        assert!(!cache.join("a.meta").exists());
        assert!(cache.join("b.png").exists());
        assert!(cache.join("c.png").exists());
    }

    #[test]
    fn texture_export_all_sanitizes_dedups_and_exports_png_dds() {
        let tmp = tempfile::tempdir().unwrap();
        let red: Vec<u8> = (0..(8 * 8)).flat_map(|_| [255u8, 0, 0, 255]).collect();
        let blue: Vec<u8> = (0..(8 * 8)).flat_map(|_| [0u8, 0, 255, 255]).collect();
        let (virt, phys) = ZtdDictionary::build_multi_synthetic(&[
            ("bad/name:1", 8, 8, 28, &red),
            ("bad_name_1", 8, 8, 28, &blue),
        ])
        .unwrap();
        let mut data = Vec::with_capacity(virt.len() + phys.len());
        data.extend_from_slice(&virt);
        data.extend_from_slice(&phys);
        let dict = ZtdDictionary::parse(&data, virt.len()).unwrap();

        let png_dir = tmp.path().join("ztd_png");
        let res_png = export_all_ztd_textures_to_dir(&dict, &data, &png_dir, "png").unwrap();
        assert_eq!(res_png.exported, 2);
        assert_eq!(res_png.failed, 0);
        assert!(png_dir.join("bad_name_1.png").exists());
        assert!(png_dir.join("bad_name_1_1.png").exists());

        let dds_dir = tmp.path().join("ztd_dds");
        let res_dds = export_all_ztd_textures_to_dir(&dict, &data, &dds_dir, "dds").unwrap();
        assert_eq!(res_dds.exported, 2);
        assert_eq!(res_dds.failed, 0);
        let dds_bytes = std::fs::read(dds_dir.join("bad_name_1.dds")).unwrap();
        assert_eq!(&dds_bytes[0..4], b"DDS ");

        // Also test .ttpf export all (PNG + DDS).
        let (places, total) =
            vicevi_assets::texture::codec::gfx10_mip_chain(28, 8, 8, 1, false, 0).unwrap();
        let mut tiled = vec![0u8; total as usize];
        vicevi_assets::texture::codec::retile_level(&red, &mut tiled, &places[0], 28, false)
            .unwrap();
        let ttpf_bytes =
            TtpfStore::build_stored_store(&[(0xAABB_CCDD, 8, 8, 1, 28, tiled)]).unwrap();
        let store = TtpfStore::from_bytes(ttpf_bytes).unwrap();
        let ttpf_dir = tmp.path().join("ttpf_out");
        let res_ttpf = export_all_ttpf_textures_to_dir(&store, None, &ttpf_dir, "png").unwrap();
        assert_eq!(res_ttpf.exported, 1);
        assert_eq!(res_ttpf.failed, 0);
        assert!(ttpf_dir.join("0x00000000aabbccdd.png").exists());
    }

    #[test]
    fn ztd_staged_virtual_size_roundtrip_resize_add_remove_and_mips() {
        let pdir = tempfile::tempdir().unwrap();
        let red: Vec<u8> = (0..(8 * 8)).flat_map(|_| [220u8, 10, 10, 255]).collect();
        let green16: Vec<u8> = (0..(16 * 16)).flat_map(|_| [10u8, 220, 10, 255]).collect();
        let (virt, phys) = ZtdDictionary::build_synthetic("base", 8, 8, 28, &red).unwrap();
        let mut orig = Vec::with_capacity(virt.len() + phys.len());
        orig.extend_from_slice(&virt);
        orig.extend_from_slice(&phys);
        let dict = ZtdDictionary::parse(&orig, virt.len()).unwrap();

        let resized = dict
            .rebuild_replace_texture(
                &orig,
                0,
                ZtdTextureReplacement::Rgba {
                    rgba: &green16,
                    w: 16,
                    h: 16,
                    target_dxgi: None,
                    generate_mips: true,
                },
            )
            .unwrap();

        let mut ws = EditWorkspace::open(pdir.path()).unwrap();
        ws.stage_replacement_with_virtual_size(
            "x64a.rpf",
            "test.ztd",
            0x1234,
            5,
            "texture",
            &orig,
            &resized.data,
            Some(resized.virtual_size),
        )
        .unwrap();

        let (loaded, sv) =
            load_staged_payload_with_meta(pdir.path(), "x64a.rpf", 0x1234, 5).unwrap();
        assert_eq!(sv, Some(resized.virtual_size));
        let dict_r = ZtdDictionary::parse(&loaded, sv.unwrap() as usize).unwrap();
        assert_eq!(dict_r.textures[0].width, 16);
        assert_eq!(dict_r.textures[0].levels, 5);
        let (_, mw, mh) = dict_r.decode_rgba_mip(&loaded, 0, 1).unwrap();
        assert_eq!((mw, mh), (8, 8));
        assert_eq!(&dict_r.export_dds(&loaded, 0).unwrap()[0..4], b"DDS ");

        // Add & remove chained on staged payload.
        let added = dict_r
            .rebuild_add_texture(
                &loaded,
                "second",
                ZtdTextureReplacement::Rgba {
                    rgba: &red,
                    w: 8,
                    h: 8,
                    target_dxgi: Some(28),
                    generate_mips: false,
                },
            )
            .unwrap();
        let dict_a = ZtdDictionary::parse(&added.data, added.virtual_size as usize).unwrap();
        assert_eq!(dict_a.textures.len(), 2);
        let removed = dict_a.rebuild_remove_texture(&added.data, 0).unwrap();
        let dict_rm = ZtdDictionary::parse(&removed.data, removed.virtual_size as usize).unwrap();
        assert_eq!(dict_rm.textures.len(), 1);
        assert_eq!(dict_rm.textures[0].name, "second");
    }
}
