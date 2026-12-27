use crate::state::AppState;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use vicevi_assets::audio::AwcContainer;
use vicevi_assets::metadata::gxt::TextTable;
use vicevi_assets::metadata::psin::PsinContainer;
use vicevi_assets::metadata::rbf0::rbf0_to_xml;
use vicevi_assets::model::{decode_drawable_or_dict, encode_glb};
use vicevi_assets::raw::inspect_raw;
use vicevi_assets::texture::codec::{dxgi_format_name, encode_png_rgba};
use vicevi_assets::texture::ttpf::TtpfStore;
use vicevi_assets::texture::ztd::ZtdDictionary;
use vicevi_assets::{
    base64_encode, classify_asset, AssetKind, AssetPreview, PreviewPayload, SpecCoverage,
    TexturePreviewItem,
};
use vicevi_crypto::{PlatformKind, PlatformProfile};
use vicevi_fixtures::generate_synthetic_game_dir;
use vicevi_index::{
    auto_detect_installations, run_index, search_entries as run_search, ArchiveRow,
    DetectedInstallation, EntryRow, IndexConfig, IndexDb, IndexHandle, IndexProgress,
    ProfileStoreData, ProfileValidation, ProgressSink, SearchQuery, SearchResultPage,
};
use vicevi_mods::{
    ChangeSetState, DeployPreflight, DeployReceipt, EditWorkspace, InstalledMod, ModManager,
    ModManifest, ModMeta, ModPatch, PatchOp, StagedChange,
};
use vicevi_names::ImportStats;
use vicevi_rpf9::Archive;

const DEV_SANDBOX_PROFILE_NAME: &str = "Dev Sandbox (RPF9)";
const SANDBOX_MARKER_FILE: &str = ".vicevi-sandbox";
const MAX_INDEX_NESTED_DEPTH: usize = 16;
const MAX_LIST_ENTRIES_LIMIT: usize = 5_000;
const MAX_STAGED_TEXT_BYTES: usize = 16 * 1024 * 1024;
const MAX_UPDATE_RESPONSE_BYTES: usize = 256 * 1024;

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
        },
        patch: vec![ModPatch {
            path: "data/handling.meta".into(),
            archive: None,
            type_id: None,
            base_sha256: None,
            file: None,
            op: vec![PatchOp::Xml {
                path: "CHandlingDataMgr/HandlingData/Item/fMass".into(),
                attr: Some("value".into()),
                value: "1180.000000".into(),
                expect: Some("1450.000000".into()),
            }],
        }],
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
        },
        patch: vec![
            ModPatch {
                path: "data/handling.meta".into(),
                archive: Some("common.rpf".into()),
                type_id: None,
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
                archive: Some("data.rpf".into()),
                type_id: Some(111),
                base_sha256: None,
                file: None,
                op: vec![PatchOp::Gxt {
                    key: "HELLO_MSG".into(),
                    value: "Welcome to ViceVI Dev Sandbox!".into(),
                    expect: Some("Welcome to ViceVI!".into()),
                }],
            },
        ],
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
        let resolved_dir = match target_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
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
pub fn search_entries(
    state: State<'_, AppState>,
    profile_id: String,
    query: SearchQuery,
) -> Result<SearchResultPage, String> {
    let (_, _, db_path) = state.profile(&profile_id)?;
    let db = IndexDb::open(&db_path).map_err(|e| e.to_string())?;
    run_search(&db, &query).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn preview_entry(
    state: State<'_, AppState>,
    profile_id: String,
    archive_virtual_path: String,
    entry_name64_hex: String,
    type_id: u8,
    hex_offset: u64,
) -> Result<AssetPreview, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let names = state.names_for(&prof, &pdir.join("names.json"));
    let plat = PlatformProfile::for_kind(prof.platform);

    // Handle loose `.ttpf` stores directly.
    if archive_virtual_path.to_ascii_lowercase().ends_with(".ttpf") {
        let segs = safe_virtual_rel_path(&archive_virtual_path)?;
        let mut ttpf_path = prof.game_dir.clone();
        for seg in segs {
            ttpf_path.push(seg);
        }
        let contained = ensure_within_dir(&prof.game_dir, &ttpf_path)?;
        let store = TtpfStore::open(&contained)
            .map_err(|e| e.to_string())?;
        let texs = store.textures().map_err(|e| e.to_string())?;
        let items: Vec<TexturePreviewItem> = texs
            .iter()
            .take(64)
            .map(|t| {
                let png_b64 = store
                    .decode_texture_rgba(t, None)
                    .and_then(|rgba| encode_png_rgba(&rgba, t.width, t.height))
                    .ok()
                    .map(|p| base64_encode(&p));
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
                    note: None,
                }
            })
            .collect();
        return Ok(AssetPreview {
            kind: AssetKind::TextureStore,
            coverage: SpecCoverage::Verified,
            editable: true,
            summary: format!("RDS5/ETPF store ({} texture(s))", texs.len()),
            warnings: None,
            payload: PreviewPayload::Textures { textures: items },
        });
    }

    let hash64 = u64::from_str_radix(
        entry_name64_hex.trim_start_matches("0x").trim_start_matches("0X"),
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

    let data = archive.read_entry(entry, keys.as_ref()).map_err(|e| e.to_string())?;
    let ext = plat.extension_for_type(entry.location.type_id);
    let (kind, coverage) = classify_asset(entry.location.type_id, ext, Some(&data));

    match kind {
        AssetKind::TextureDict => {
            let v_sz = entry
                .location
                .virtual_word
                .map(|w| (w & 0x7FFF_FFF0) as usize)
                .unwrap_or(0);
            match ZtdDictionary::parse(&data, v_sz) {
                Ok(dict) => {
                    let items = dict
                        .textures
                        .iter()
                        .enumerate()
                        .map(|(i, t)| {
                            let png_b64 = dict
                                .decode_rgba(&data, i)
                                .and_then(|rgba| encode_png_rgba(&rgba, t.width as u32, t.height as u32))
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
                        summary: format!(".ztd dictionary ({} texture(s))", dict.textures.len()),
                        warnings: None,
                        payload: PreviewPayload::Textures { textures: items },
                    })
                }
                Err(e) => Ok(raw_fallback(&data, entry.location.decoded_size, hex_offset, e.to_string())),
            }
        }
        AssetKind::Drawable | AssetKind::DrawableDict => {
            let v_sz = entry
                .location
                .virtual_word
                .map(|w| (w & 0x7FFF_FFF0) as usize)
                .unwrap_or(0);
            match decode_drawable_or_dict(&data, v_sz, kind == AssetKind::DrawableDict)
                .and_then(|m| encode_glb(&m))
            {
                Ok((glb, summary)) => Ok(AssetPreview {
                    kind,
                    coverage: SpecCoverage::Partial,
                    editable: false,
                    summary: format!(
                        "{} drawable(s), {} verts, {} tris",
                        summary.drawable_count, summary.vertex_count, summary.triangle_count
                    ),
                    warnings: Some(vec!["3D drawables are read-only (preview + glTF export) in v1.".into()]),
                    payload: PreviewPayload::Model {
                        summary,
                        glb_base64: base64_encode(&glb),
                    },
                }),
                Err(e) => Ok(raw_fallback(&data, entry.location.decoded_size, hex_offset, e.to_string())),
            }
        }
        AssetKind::MetadataPsin if data.starts_with(b"PSIN") => {
            match PsinContainer::parse(&data) {
                Ok(psin) => {
                    let guard = names.lock().unwrap_or_else(|e| e.into_inner());
                    let xml = psin.to_xml(Some(&guard));
                    let lc = xml.lines().count();
                    let warnings = psin.has_unverified_sections.then(|| {
                        vec!["PSIN contains unverified sections (LSNS/LGID/LRSC/CHKS); read-only view.".into()]
                    });
                    Ok(AssetPreview {
                        kind,
                        coverage: SpecCoverage::Partial,
                        editable: false,
                        summary: format!("PSIN PSO v122 ({} nodes, {} structs)", psin.nodes.len(), psin.structs.len()),
                        warnings,
                        payload: PreviewPayload::Text {
                            language: "xml".into(),
                            content: xml,
                            line_count: lc,
                        },
                    })
                }
                Err(e) => Ok(raw_fallback(&data, entry.location.decoded_size, hex_offset, e.to_string())),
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
                    },
                })
            }
            Err(e) => Ok(raw_fallback(&data, entry.location.decoded_size, hex_offset, e.to_string())),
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
            Err(e) => Ok(raw_fallback(&data, entry.location.decoded_size, hex_offset, e.to_string())),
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
            Err(e) => Ok(raw_fallback(&data, entry.location.decoded_size, hex_offset, e.to_string())),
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
        summary: format!("Raw binary ({total_size} bytes, entropy {:.2} bits/B)", info.entropy_bits_per_byte),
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
            return Err(format!("path traversal or empty segment not allowed in '{rel}'"));
        }
    }
    Ok(segs)
}

fn ensure_within_dir(root: &std::path::Path, candidate: &std::path::Path) -> Result<PathBuf, String> {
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

fn open_nested_chain(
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

#[tauri::command]
pub fn import_name_dictionary(
    state: State<'_, AppState>,
    profile_id: String,
    dictionary_path: String,
) -> Result<ImportStats, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let names_path = pdir.join("names.json");
    let names = state.names_for(&prof, &names_path);
    let mut guard = names.lock().map_err(|_| "names lock poisoned")?;
    let stats = guard
        .import_dictionary_file(&PathBuf::from(dictionary_path))
        .map_err(|e| e.to_string())?;
    guard.save_json(&names_path).map_err(|e| e.to_string())?;
    Ok(stats)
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
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let archive = open_nested_chain(&prof.game_dir, &archive_rel_path, keys.as_ref())?;
    let h64 = u64::from_str_radix(entry_name64_hex.trim_start_matches("0x"), 16)
        .map_err(|e| format!("invalid hash64: {e}"))?;
    let entry = archive
        .find_entry_by_name64(h64)
        .ok_or_else(|| format!("entry {entry_name64_hex} not found"))?;
    let orig = archive.read_entry(entry, keys.as_ref()).map_err(|e| e.to_string())?;
    let mut ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    ws.stage_replacement(
        &archive_rel_path,
        &entry_path,
        h64,
        type_id,
        "text",
        &orig,
        new_text.as_bytes(),
    )
    .map_err(|e| e.to_string())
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
) -> Result<DeployPreflight, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    mgr.check_deploy(&prof.game_dir, keys.as_ref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn deploy_mods(
    state: State<'_, AppState>,
    profile_id: String,
    target_dir: String,
    confirm_original_mutation: bool,
) -> Result<DeployReceipt, String> {
    let (prof, pdir, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
    mgr.deploy(
        &prof.game_dir,
        &PathBuf::from(target_dir),
        keys.as_ref(),
        confirm_original_mutation,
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
pub fn export_staged_as_mod(
    state: State<'_, AppState>,
    profile_id: String,
    mod_name: String,
    version: String,
    description: String,
    out_dir: String,
    install_into_manager: bool,
) -> Result<String, String> {
    let (_, pdir, _) = state.profile(&profile_id)?;
    let ws = EditWorkspace::open(&pdir).map_err(|e| e.to_string())?;
    let exported = ws
        .export_as_mod_package(&mod_name, &version, &description, &PathBuf::from(&out_dir))
        .map_err(|e| e.to_string())?;
    if install_into_manager {
        let mut mgr = ModManager::open(&pdir).map_err(|e| e.to_string())?;
        mgr.install_folder(&exported).map_err(|e| e.to_string())?;
    }
    Ok(exported.display().to_string())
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
    let (prof, _, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let hash64 = u64::from_str_radix(
        entry_name64_hex.trim_start_matches("0x").trim_start_matches("0X"),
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
    let data = archive.read_entry(entry, keys.as_ref()).map_err(|e| e.to_string())?;
    let out = PathBuf::from(&dest_path);
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, &data).map_err(|e| e.to_string())?;
    Ok(ExtractResult {
        path: out.display().to_string(),
        bytes_written: data.len() as u64,
    })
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
    let (prof, _, _) = state.profile(&profile_id)?;
    let keys = state.keys_for(&prof);
    let hash64 = u64::from_str_radix(
        entry_name64_hex.trim_start_matches("0x").trim_start_matches("0X"),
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
    let data = archive.read_entry(entry, keys.as_ref()).map_err(|e| e.to_string())?;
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
    pub checked_repo: Option<String>,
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

fn pick_platform_asset(assets: &[(String, String)]) -> Option<(String, String)> {
    let priorities: &[&str] = if cfg!(target_os = "windows") {
        &["-setup.exe", ".msi", "windows"]
    } else if cfg!(target_os = "macos") {
        &[".dmg", "macos"]
    } else {
        &[".appimage", ".deb", "linux"]
    };
    for token in priorities {
        if let Some((name, url)) = assets.iter().find(|(n, _)| {
            let low = n.to_ascii_lowercase();
            if *token == "windows" {
                low.contains("windows") && low.ends_with(".exe")
            } else {
                low.ends_with(token) || low.contains(token)
            }
        }) {
            return Some((name.clone(), url.clone()));
        }
    }
    None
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

#[tauri::command]
pub async fn check_for_updates(repo: Option<String>) -> Result<UpdateCheckResult, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let raw_repo = repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(option_env!("VICEVI_UPDATE_REPO"));

    let Some(raw) = raw_repo else {
        return Ok(UpdateCheckResult {
            current_version,
            latest_version: None,
            update_available: false,
            status: "not_configured".into(),
            message: "Enter a public GitHub release repository (owner/repo) to check for updates.".into(),
            release_name: None,
            release_notes: None,
            published_at: None,
            release_url: None,
            download_url: None,
            download_name: None,
            checked_repo: None,
        });
    };

    let owner_repo = match validate_github_repo(raw) {
        Ok(r) => r,
        Err(msg) => {
            return Ok(UpdateCheckResult {
                current_version,
                latest_version: None,
                update_available: false,
                status: "error".into(),
                message: msg,
                release_name: None,
                release_notes: None,
                published_at: None,
                release_url: None,
                download_url: None,
                download_name: None,
                checked_repo: None,
            });
        }
    };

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
            return Ok(UpdateCheckResult {
                current_version,
                latest_version: None,
                update_available: false,
                status: "error".into(),
                message: format!("Network error while checking updates: {e}"),
                release_name: None,
                release_notes: None,
                published_at: None,
                release_url: None,
                download_url: None,
                download_name: None,
                checked_repo: Some(owner_repo),
            });
        }
    };

    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(UpdateCheckResult {
            current_version,
            latest_version: None,
            update_available: false,
            status: "not_found".into(),
            message: format!(
                "No public release found for '{owner_repo}' (the repository may be private or have no releases yet)."
            ),
            release_name: None,
            release_notes: None,
            published_at: None,
            release_url: None,
            download_url: None,
            download_name: None,
            checked_repo: Some(owner_repo),
        });
    }
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Ok(UpdateCheckResult {
            current_version,
            latest_version: None,
            update_available: false,
            status: "error".into(),
            message: "GitHub API rate limit reached. Please try again later.".into(),
            release_name: None,
            release_notes: None,
            published_at: None,
            release_url: None,
            download_url: None,
            download_name: None,
            checked_repo: Some(owner_repo),
        });
    }
    if !status.is_success() {
        return Ok(UpdateCheckResult {
            current_version,
            latest_version: None,
            update_available: false,
            status: "error".into(),
            message: format!("GitHub returned HTTP {}.", status.as_u16()),
            release_name: None,
            release_notes: None,
            published_at: None,
            release_url: None,
            download_url: None,
            download_name: None,
            checked_repo: Some(owner_repo),
        });
    }

    if let Some(len) = resp.content_length() {
        if len > MAX_UPDATE_RESPONSE_BYTES as u64 {
            return Ok(UpdateCheckResult {
                current_version,
                latest_version: None,
                update_available: false,
                status: "error".into(),
                message: "Release metadata response exceeded safety size limit.".into(),
                release_name: None,
                release_notes: None,
                published_at: None,
                release_url: None,
                download_url: None,
                download_name: None,
                checked_repo: Some(owner_repo),
            });
        }
    }

    let body_bytes = match resp.bytes().await {
        Ok(b) if b.len() <= MAX_UPDATE_RESPONSE_BYTES => b,
        Ok(_) => {
            return Ok(UpdateCheckResult {
                current_version,
                latest_version: None,
                update_available: false,
                status: "error".into(),
                message: "Release metadata response exceeded safety size limit.".into(),
                release_name: None,
                release_notes: None,
                published_at: None,
                release_url: None,
                download_url: None,
                download_name: None,
                checked_repo: Some(owner_repo),
            });
        }
        Err(e) => {
            return Ok(UpdateCheckResult {
                current_version,
                latest_version: None,
                update_available: false,
                status: "error".into(),
                message: format!("Network error reading GitHub release metadata: {e}"),
                release_name: None,
                release_notes: None,
                published_at: None,
                release_url: None,
                download_url: None,
                download_name: None,
                checked_repo: Some(owner_repo),
            });
        }
    };

    let release: GitHubLatestRelease = match serde_json::from_slice(&body_bytes) {
        Ok(r) => r,
        Err(e) => {
            return Ok(UpdateCheckResult {
                current_version,
                latest_version: None,
                update_available: false,
                status: "error".into(),
                message: format!("Invalid release metadata returned by GitHub: {e}"),
                release_name: None,
                release_notes: None,
                published_at: None,
                release_url: None,
                download_url: None,
                download_name: None,
                checked_repo: Some(owner_repo),
            });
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
    let picked = pick_platform_asset(&asset_pairs);
    let safe_release_url = release
        .html_url
        .filter(|u| validate_release_url(u).is_ok());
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
        checked_repo: Some(owner_repo),
    })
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
                || matches!(c, '"' | '\'' | ',' | '&' | ';' | '`' | '<' | '>' | '|' | '$' | '(' | ')')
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
                .any(|c| c.entry_path == "data/handling.meta" && c.resolution == "auto_merge_structural"),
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
}

#[cfg(test)]
mod update_tests {
    use super::*;

    #[test]
    fn validate_github_repo_accepts_clean_and_rejects_bad() {
        assert_eq!(validate_github_repo("example-org/ViceVI").unwrap(), "example-org/ViceVI");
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
        assert!(validate_release_url("https://github.com/baragouinneur/ViceVI/releases/tag/v0.1.5").is_ok());
        assert!(validate_release_url("https://github.com/baragouinneur/ViceVI/releases/download/v0.1.5/ViceVI.exe").is_ok());
        assert!(validate_release_url("https://github.com/baragouinneur/ViceVI").is_err());
        assert!(validate_release_url("https://github.com/baragouinneur/ViceVI/releases/../../evil").is_err());
        assert!(validate_release_url("https://github.com/o/r/releases/tag/v1?x=1&cmd=calc").is_err());
        assert!(validate_release_url("https://github.com/o/r/releases/tag/v1\"calc").is_err());
        assert!(validate_release_url("https://evil.example/baragouinneur/ViceVI/releases/tag/v1").is_err());
        assert!(validate_release_url("file:///etc/passwd").is_err());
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
            ("ViceVI_0.2.0_x64-setup.exe".into(), "https://github.com/o/r/releases/download/v0.2.0/setup.exe".into()),
            ("ViceVI_0.2.0_aarch64.dmg".into(), "https://github.com/o/r/releases/download/v0.2.0/app.dmg".into()),
            ("ViceVI_0.2.0_amd64.AppImage".into(), "https://github.com/o/r/releases/download/v0.2.0/app.AppImage".into()),
        ];
        let picked = pick_platform_asset(&assets).expect("should match current OS");
        assert!(picked.1.starts_with("https://github.com/"));
    }
}
