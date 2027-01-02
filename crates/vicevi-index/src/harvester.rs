//! Local multi-source string harvester (user PE64 executable + indexed archive text/XML/PSIN/RBF0/GXT).
//! Zero copyrighted wordlists — only extracts strings present inside the user's own local game files
//! that match currently unresolved MurmurHash3-64 / JOAAT-32 hashes in SQLite.

use crate::{GameProfile, HarvestableEntry, IndexDb, IndexResult, LOOSE_FILES_ARCHIVE};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use vicevi_assets::metadata::gxt::TextTable;
use vicevi_assets::metadata::psin::PsinContainer;
use vicevi_assets::metadata::rbf0::rbf0_to_xml;
use vicevi_crypto::{KeyProvider, PlatformProfile};
use vicevi_names::NameRegistry;
use vicevi_rpf9::{name64, Archive};

const EXE_CHUNK_BYTES: usize = 4 * 1024 * 1024;
const EXE_OVERLAP_BYTES: usize = 1024;

const LOCAL_PSIN_MAX_ARCHIVE_ENTRY_BYTES: u64 = 4 * 1024 * 1024;
const LOCAL_PSIN_MAX_ARCHIVE_TOTAL_BYTES: u64 = 32 * 1024 * 1024;
const LOCAL_PSIN_MAX_LOOSE_FILE_BYTES: u64 = 2 * 1024 * 1024;
const LOCAL_PSIN_MAX_LOOSE_FILES: usize = 64;
const LOCAL_PSIN_MAX_EXE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarvestConfig {
    pub scan_exe: bool,
    pub scan_archives: bool,
    #[serde(default = "default_true")]
    pub scan_psin_hashes: bool,
    pub max_exe_bytes: u64,
    pub max_archive_bytes: u64,
    pub max_entry_bytes: u64,
}

fn default_true() -> bool {
    true
}

impl Default for HarvestConfig {
    fn default() -> Self {
        Self {
            scan_exe: true,
            scan_archives: true,
            scan_psin_hashes: true,
            max_exe_bytes: 512 * 1024 * 1024,
            max_archive_bytes: 512 * 1024 * 1024,
            max_entry_bytes: 8 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HarvestProgress {
    pub phase: String,
    pub sources_scanned: usize,
    pub sources_total: usize,
    pub bytes_scanned: u64,
    pub names_discovered: usize,
    pub entries_updated: usize,
    #[serde(default)]
    pub psin_hashes_resolved: usize,
    pub current_source: Option<String>,
    pub finished: bool,
    pub cancelled: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HarvestStats {
    pub sources_scanned: usize,
    pub bytes_scanned: u64,
    pub names_discovered: usize,
    pub entries_updated: usize,
    #[serde(default)]
    pub psin_hashes_resolved: usize,
    pub cancelled: bool,
}

#[derive(Clone, Default)]
pub struct HarvestHandle {
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<HarvestProgress>>,
}

impl HarvestHandle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn snapshot(&self) -> HarvestProgress {
        self.progress.lock().map(|p| p.clone()).unwrap_or_default()
    }

    pub fn update(&self, p: HarvestProgress) {
        if let Ok(mut guard) = self.progress.lock() {
            *guard = p;
        }
    }
}

pub trait HarvestProgressSink: Send + Sync {
    fn on_progress(&self, progress: &HarvestProgress);
}

pub struct NoopHarvestSink;

impl HarvestProgressSink for NoopHarvestSink {
    fn on_progress(&self, _progress: &HarvestProgress) {}
}

fn emit(handle: &HarvestHandle, sink: &dyn HarvestProgressSink, progress: HarvestProgress) {
    handle.update(progress.clone());
    sink.on_progress(&progress);
}

fn open_archive_by_virtual_path(
    game_dir: &Path,
    virtual_path: &str,
    disk_path: &str,
    keys: &dyn KeyProvider,
) -> Option<Archive> {
    let parts: Vec<&str> = virtual_path.split("::").collect();
    if parts.is_empty() {
        return None;
    }
    let root_path = {
        let p = Path::new(disk_path);
        if p.exists() {
            p.to_path_buf()
        } else {
            game_dir.join(parts[0])
        }
    };
    let mut current = Archive::open_file(&root_path, keys).ok()?;
    for seg in &parts[1..] {
        let trimmed = seg.trim();
        let h_full = name64(trimmed);
        let h_stem = trimmed
            .strip_suffix(".rpf")
            .or_else(|| trimmed.strip_suffix(".RPF"))
            .map(name64);
        let base = trimmed.rsplit_once('/').map(|(_, b)| b).unwrap_or(trimmed);
        let h_base = name64(base);
        let h_base_stem = base
            .strip_suffix(".rpf")
            .or_else(|| base.strip_suffix(".RPF"))
            .map(name64);
        let nested_entry = current.entries().iter().find(|e| {
            e.is_nested_rpf()
                && (e.name64 == h_full
                    || h_stem.is_some_and(|h| e.name64 == h)
                    || e.name64 == h_base
                    || h_base_stem.is_some_and(|h| e.name64 == h))
        })?;
        let child_bytes = current.read_entry(nested_entry, keys).ok()?;
        drop(current);
        current = Archive::open_bytes(child_bytes, *seg, keys).ok()?;
    }
    Some(current)
}

/// Read a single bounded loose file strictly contained under `game_dir`.
fn read_loose_bounded(game_dir: &Path, rel_path: &str, max_bytes: u64) -> Option<Vec<u8>> {
    use std::path::Component;
    let rel = Path::new(rel_path);
    if rel.is_absolute() {
        return None;
    }
    let mut candidate = game_dir.to_path_buf();
    let mut has_component = false;
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                candidate.push(seg);
                has_component = true;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if !has_component {
        return None;
    }
    let canon_root = fs::canonicalize(game_dir).ok()?;
    let canon_file = fs::canonicalize(&candidate).ok()?;
    if !canon_file.starts_with(&canon_root) {
        return None;
    }
    let meta = fs::metadata(&canon_file).ok()?;
    if !meta.is_file() || meta.len() > max_bytes {
        return None;
    }
    let f = File::open(&canon_file).ok()?;
    let mut buf = Vec::with_capacity(meta.len() as usize);
    f.take(max_bytes + 1).read_to_end(&mut buf).ok()?;
    ((buf.len() as u64) <= max_bytes).then_some(buf)
}

fn harvest_decoded_text(
    names: &mut NameRegistry,
    item_kind: &str,
    data: &[u8],
    target64: &HashSet<u64>,
    target_joaat: &HashSet<u32>,
) -> usize {
    let mut added = names.harvest_from_bytes(data, target64, target_joaat);
    if item_kind == "metadata_rbf0" && data.starts_with(b"RBF0") {
        if let Ok(xml) = rbf0_to_xml(data) {
            added += names.harvest_from_bytes(xml.as_bytes(), target64, target_joaat);
        }
    } else if item_kind == "text_table" && data.starts_with(b"0DRP") {
        if let Ok(tbl) = TextTable::parse(data) {
            for row in tbl.entries {
                added += names.harvest_from_bytes(row.text.as_bytes(), target64, target_joaat);
            }
        }
    }
    added
}

/// Harvest matching filenames for currently unresolved entries and internal PSIN hashes from the
/// profile's executable and indexed text/metadata archive entries, then refresh SQLite names.
pub fn run_harvest(
    profile: &GameProfile,
    db: &mut IndexDb,
    names: &mut NameRegistry,
    keys: &dyn KeyProvider,
    config: &HarvestConfig,
    handle: &HarvestHandle,
    sink: &dyn HarvestProgressSink,
) -> IndexResult<HarvestStats> {
    let (mut target64, mut target_joaat) = db.unresolved_hash_sets()?;
    let mut grouped: BTreeMap<String, (String, Vec<HarvestableEntry>)> = BTreeMap::new();
    if config.scan_archives || config.scan_psin_hashes {
        for item in db.list_harvestable_entries(config.max_entry_bytes)? {
            grouped
                .entry(item.archive_virtual_path.clone())
                .or_insert_with(|| (item.disk_path.clone(), Vec::new()))
                .1
                .push(item);
        }
    }

    let mut psin_t64: HashSet<u64> = HashSet::new();
    let mut psin_tj: HashSet<u32> = HashSet::new();
    let mut bytes_scanned = 0u64;

    // 0. Collect unresolved internal PSIN hashes before deciding whether anything remains to match.
    if config.scan_psin_hashes {
        let psin_archives: Vec<(&str, &str, Vec<&HarvestableEntry>)> = grouped
            .iter()
            .filter_map(|(vpath, (disk_path, entries))| {
                let psin_items: Vec<&HarvestableEntry> = entries
                    .iter()
                    .filter(|e| e.asset_kind == "metadata_psin")
                    .collect();
                if psin_items.is_empty() {
                    None
                } else {
                    Some((vpath.as_str(), disk_path.as_str(), psin_items))
                }
            })
            .collect();
        if !psin_archives.is_empty() {
            emit(
                handle,
                sink,
                HarvestProgress {
                    phase: "psin_targets".into(),
                    sources_scanned: 0,
                    sources_total: psin_archives.len(),
                    bytes_scanned,
                    names_discovered: 0,
                    entries_updated: 0,
                    psin_hashes_resolved: 0,
                    current_source: None,
                    finished: false,
                    cancelled: false,
                    error: None,
                },
            );
            let mut psin_bytes_used = 0u64;
            for (arch_vpath, disk_path, items) in psin_archives {
                if handle.is_cancelled() || psin_bytes_used >= config.max_archive_bytes {
                    break;
                }
                if arch_vpath == LOOSE_FILES_ARCHIVE {
                    for item in items {
                        if handle.is_cancelled() || psin_bytes_used >= config.max_archive_bytes {
                            break;
                        }
                        if let Some(data) = read_loose_bounded(
                            &profile.game_dir,
                            &item.display_name,
                            config.max_entry_bytes,
                        ) {
                            psin_bytes_used = psin_bytes_used.saturating_add(data.len() as u64);
                            if let Ok(psin) = PsinContainer::parse(&data) {
                                let (h64, hj) = psin.collect_hashes();
                                for h in h64 {
                                    if !names.has_resolved_name64(h) {
                                        psin_t64.insert(h);
                                    }
                                }
                                for h in hj {
                                    if !names.has_resolved_joaat(h) {
                                        psin_tj.insert(h);
                                    }
                                }
                            }
                        }
                    }
                    continue;
                }
                if let Some(archive) =
                    open_archive_by_virtual_path(&profile.game_dir, arch_vpath, disk_path, keys)
                {
                    for item in items {
                        if handle.is_cancelled() || psin_bytes_used >= config.max_archive_bytes {
                            break;
                        }
                        let Some(entry) = archive.entries().iter().find(|e| {
                            e.name64 == item.name64 && e.location.type_id == item.type_id
                        }) else {
                            continue;
                        };
                        let Ok(data) = archive.read_entry(entry, keys) else {
                            continue;
                        };
                        psin_bytes_used = psin_bytes_used.saturating_add(data.len() as u64);
                        if let Ok(psin) = PsinContainer::parse(&data) {
                            let (h64, hj) = psin.collect_hashes();
                            for h in h64 {
                                if !names.has_resolved_name64(h) {
                                    psin_t64.insert(h);
                                }
                            }
                            for h in hj {
                                if !names.has_resolved_joaat(h) {
                                    psin_tj.insert(h);
                                }
                            }
                        }
                    }
                }
            }
            target64.extend(psin_t64.iter().copied());
            target_joaat.extend(psin_tj.iter().copied());
        }
    }

    if target64.is_empty() && target_joaat.is_empty() {
        let done = HarvestProgress {
            phase: "done".into(),
            finished: true,
            ..Default::default()
        };
        emit(handle, sink, done);
        return Ok(HarvestStats::default());
    }

    let exe_candidate = if config.scan_exe {
        profile
            .exe_path
            .clone()
            .or_else(|| {
                let name = PlatformProfile::for_kind(profile.platform).executable_name;
                let cand = profile.game_dir.join(name);
                cand.exists().then_some(cand)
            })
            .filter(|p| p.exists())
    } else {
        None
    };

    let sources_total = usize::from(exe_candidate.is_some())
        + if config.scan_archives {
            grouped.len()
        } else {
            0
        };
    let mut sources_scanned = 0usize;
    let mut names_discovered = 0usize;

    // 1. Stream-scan executable in 4 MiB chunks with 1 KiB tail overlap.
    if let Some(exe_path) = exe_candidate {
        let label = exe_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| exe_path.display().to_string());
        emit(
            handle,
            sink,
            HarvestProgress {
                phase: "exe".into(),
                sources_scanned,
                sources_total,
                bytes_scanned,
                names_discovered,
                entries_updated: 0,
                psin_hashes_resolved: 0,
                current_source: Some(label.clone()),
                finished: false,
                cancelled: false,
                error: None,
            },
        );
        if let Ok(mut file) = File::open(&exe_path) {
            let mut chunk = vec![0u8; EXE_CHUNK_BYTES];
            let mut tail: Vec<u8> = Vec::with_capacity(EXE_OVERLAP_BYTES);
            let mut exe_read = 0u64;
            let mut window = Vec::with_capacity(EXE_CHUNK_BYTES + EXE_OVERLAP_BYTES);
            while exe_read < config.max_exe_bytes {
                if handle.is_cancelled() {
                    break;
                }
                let budget = (config.max_exe_bytes - exe_read).min(EXE_CHUNK_BYTES as u64) as usize;
                let n = match file.read(&mut chunk[..budget]) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(_) => break,
                };
                window.clear();
                window.extend_from_slice(&tail);
                window.extend_from_slice(&chunk[..n]);
                names_discovered += names.harvest_from_bytes(&window, &target64, &target_joaat);
                exe_read = exe_read.saturating_add(n as u64);
                bytes_scanned = bytes_scanned.saturating_add(n as u64);
                let keep = window.len().min(EXE_OVERLAP_BYTES);
                tail.clear();
                tail.extend_from_slice(&window[window.len() - keep..]);
                emit(
                    handle,
                    sink,
                    HarvestProgress {
                        phase: "exe".into(),
                        sources_scanned,
                        sources_total,
                        bytes_scanned,
                        names_discovered,
                        entries_updated: 0,
                        psin_hashes_resolved: 0,
                        current_source: Some(label.clone()),
                        finished: false,
                        cancelled: handle.is_cancelled(),
                        error: None,
                    },
                );
            }
        }
        sources_scanned += 1;
    }

    // 2. Scan indexed text/metadata archive entries and loose files within global archive budget.
    if config.scan_archives {
        let mut archive_bytes_used = 0u64;
        for (arch_vpath, (disk_path, entries)) in grouped {
            if handle.is_cancelled() || archive_bytes_used >= config.max_archive_bytes {
                break;
            }
            emit(
                handle,
                sink,
                HarvestProgress {
                    phase: "archives".into(),
                    sources_scanned,
                    sources_total,
                    bytes_scanned,
                    names_discovered,
                    entries_updated: 0,
                    psin_hashes_resolved: 0,
                    current_source: Some(arch_vpath.clone()),
                    finished: false,
                    cancelled: false,
                    error: None,
                },
            );

            if arch_vpath == LOOSE_FILES_ARCHIVE {
                for item in entries {
                    if handle.is_cancelled() || archive_bytes_used >= config.max_archive_bytes {
                        break;
                    }
                    let Some(data) = read_loose_bounded(
                        &profile.game_dir,
                        &item.display_name,
                        config.max_entry_bytes,
                    ) else {
                        continue;
                    };
                    let len = data.len() as u64;
                    archive_bytes_used = archive_bytes_used.saturating_add(len);
                    bytes_scanned = bytes_scanned.saturating_add(len);
                    names_discovered += harvest_decoded_text(
                        names,
                        &item.asset_kind,
                        &data,
                        &target64,
                        &target_joaat,
                    );
                }
                sources_scanned += 1;
                continue;
            }

            if let Some(archive) =
                open_archive_by_virtual_path(&profile.game_dir, &arch_vpath, &disk_path, keys)
            {
                for item in entries {
                    if handle.is_cancelled() || archive_bytes_used >= config.max_archive_bytes {
                        break;
                    }
                    let Some(entry) = archive
                        .entries()
                        .iter()
                        .find(|e| e.name64 == item.name64 && e.location.type_id == item.type_id)
                    else {
                        continue;
                    };
                    let Ok(data) = archive.read_entry(entry, keys) else {
                        continue;
                    };
                    let len = data.len() as u64;
                    archive_bytes_used = archive_bytes_used.saturating_add(len);
                    bytes_scanned = bytes_scanned.saturating_add(len);
                    names_discovered += harvest_decoded_text(
                        names,
                        &item.asset_kind,
                        &data,
                        &target64,
                        &target_joaat,
                    );
                }
                drop(archive);
            }
            sources_scanned += 1;
        }
    }

    let psin_hashes_resolved = psin_t64
        .iter()
        .filter(|h| names.has_resolved_name64(**h))
        .count()
        + psin_tj
            .iter()
            .filter(|h| names.has_resolved_joaat(**h))
            .count();

    let cancelled = handle.is_cancelled();
    let entries_updated = if names_discovered > 0 {
        db.refresh_resolved_names(names, profile.platform)?
    } else {
        0
    };

    emit(
        handle,
        sink,
        HarvestProgress {
            phase: if cancelled { "cancelled" } else { "done" }.into(),
            sources_scanned,
            sources_total,
            bytes_scanned,
            names_discovered,
            entries_updated,
            psin_hashes_resolved,
            current_source: None,
            finished: true,
            cancelled,
            error: None,
        },
    );

    Ok(HarvestStats {
        sources_scanned,
        bytes_scanned,
        names_discovered,
        entries_updated,
        psin_hashes_resolved,
        cancelled,
    })
}

/// Perform a fast, bounded local harvest specifically for unresolved hashes inside a previewed
/// PSIN file (sibling text/XML/RBF0/GXT in the same archive, loose text/XML/JSON files in
/// `game_dir`, and the first 16 MiB of the profile executable).
pub fn harvest_psin_hashes_local(
    profile: &GameProfile,
    db_path: &Path,
    names: &mut NameRegistry,
    keys: &dyn KeyProvider,
    current_archive: Option<&str>,
    target64: &HashSet<u64>,
    target_joaat: &HashSet<u32>,
) -> usize {
    if target64.is_empty() && target_joaat.is_empty() {
        return 0;
    }

    // 1. Sibling text/XML/RBF0/GXT entries in the current archive (bounded 4 MiB/entry, 32 MiB total).
    if let Some(arch_vpath) = current_archive {
        if arch_vpath != LOOSE_FILES_ARCHIVE {
            if let Ok(db) = IndexDb::open(db_path) {
                if let Ok(items) = db.list_harvestable_entries(LOCAL_PSIN_MAX_ARCHIVE_ENTRY_BYTES) {
                    let siblings: Vec<HarvestableEntry> = items
                        .into_iter()
                        .filter(|i| i.archive_virtual_path == arch_vpath)
                        .collect();
                    if let Some(first) = siblings.first() {
                        if let Some(archive) = open_archive_by_virtual_path(
                            &profile.game_dir,
                            arch_vpath,
                            &first.disk_path,
                            keys,
                        ) {
                            let mut used = 0u64;
                            for item in siblings {
                                if used >= LOCAL_PSIN_MAX_ARCHIVE_TOTAL_BYTES {
                                    break;
                                }
                                let Some(entry) = archive.entries().iter().find(|e| {
                                    e.name64 == item.name64 && e.location.type_id == item.type_id
                                }) else {
                                    continue;
                                };
                                let Ok(data) = archive.read_entry(entry, keys) else {
                                    continue;
                                };
                                used = used.saturating_add(data.len() as u64);
                                let _ = harvest_decoded_text(
                                    names,
                                    &item.asset_kind,
                                    &data,
                                    target64,
                                    target_joaat,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Bounded loose text/XML/JSON files in game_dir (depth <= 2, max 64 files, 2 MiB each).
    let mut stack = vec![(profile.game_dir.clone(), 0usize)];
    let mut scanned_loose = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        if scanned_loose >= LOCAL_PSIN_MAX_LOOSE_FILES {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for ent in entries.flatten() {
            if scanned_loose >= LOCAL_PSIN_MAX_LOOSE_FILES {
                break;
            }
            let p = ent.path();
            if p.is_dir() {
                if depth < 2 {
                    stack.push((p, depth + 1));
                }
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());
            let Some(ext) = ext else {
                continue;
            };
            if !matches!(
                ext.as_str(),
                "xml" | "meta" | "json" | "txt" | "cfg" | "ini" | "gxt2" | "dat"
            ) {
                continue;
            }
            let Ok(meta) = ent.metadata() else {
                continue;
            };
            if meta.len() > LOCAL_PSIN_MAX_LOOSE_FILE_BYTES {
                continue;
            }
            if let Ok(f) = File::open(&p) {
                let mut buf = Vec::with_capacity(meta.len() as usize);
                if f.take(LOCAL_PSIN_MAX_LOOSE_FILE_BYTES + 1)
                    .read_to_end(&mut buf)
                    .is_ok()
                    && (buf.len() as u64) <= LOCAL_PSIN_MAX_LOOSE_FILE_BYTES
                {
                    let _ = names.harvest_from_bytes(&buf, target64, target_joaat);
                    scanned_loose += 1;
                }
            }
        }
    }

    // 3. First 16 MiB of the profile executable if present.
    let exe_candidate = profile
        .exe_path
        .clone()
        .or_else(|| {
            let name = PlatformProfile::for_kind(profile.platform).executable_name;
            let cand = profile.game_dir.join(name);
            cand.exists().then_some(cand)
        })
        .filter(|p| p.exists());
    if let Some(exe_path) = exe_candidate {
        if let Ok(mut f) = File::open(&exe_path) {
            let mut chunk = vec![0u8; EXE_CHUNK_BYTES];
            let mut tail: Vec<u8> = Vec::with_capacity(EXE_OVERLAP_BYTES);
            let mut exe_read = 0u64;
            let mut window = Vec::with_capacity(EXE_CHUNK_BYTES + EXE_OVERLAP_BYTES);
            while exe_read < LOCAL_PSIN_MAX_EXE_BYTES {
                let budget =
                    (LOCAL_PSIN_MAX_EXE_BYTES - exe_read).min(EXE_CHUNK_BYTES as u64) as usize;
                let n = match f.read(&mut chunk[..budget]) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(_) => break,
                };
                window.clear();
                window.extend_from_slice(&tail);
                window.extend_from_slice(&chunk[..n]);
                let _ = names.harvest_from_bytes(&window, target64, target_joaat);
                exe_read = exe_read.saturating_add(n as u64);
                let keep = window.len().min(EXE_OVERLAP_BYTES);
                tail.clear();
                tail.extend_from_slice(&window[window.len() - keep..]);
            }
        }
    }

    target64
        .iter()
        .filter(|h| names.has_resolved_name64(**h))
        .count()
        + target_joaat
            .iter()
            .filter(|h| names.has_resolved_joaat(**h))
            .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewEntryRecord;
    use std::fs;
    use tempfile::tempdir;
    use vicevi_crypto::{NoKeyProvider, PlatformKind};
    use vicevi_rpf9::{build_rpf9_bytes, encode_chunks, WriteItem};

    #[test]
    fn harvester_discovers_names_from_exe_and_archive_and_updates_sqlite() {
        let dir = tempdir().unwrap();
        let game_dir = dir.path().join("game");
        fs::create_dir_all(&game_dir).unwrap();

        let target_exe_name = "models/from_exe";
        let target_arch_name = "data/from_xml";
        let h_exe = name64(target_exe_name);
        let h_arch = name64(target_arch_name);
        let h_src = name64("meta/refs.xml");

        let exe_path = game_dir.join("game_scarlett_master.exe");
        fs::write(&exe_path, b"MZ\0\0 padding models\\from_exe.zdr trailing").unwrap();

        let xml_payload = b"<Refs><File>data/from_xml.zmt</File></Refs>".to_vec();
        let (s_xml, c_xml) = encode_chunks(&xml_payload, 3, 0x1_0000).unwrap();
        let (s_a, c_a) = encode_chunks(b"a", 3, 0x1_0000).unwrap();
        let (s_b, c_b) = encode_chunks(b"b", 3, 0x1_0000).unwrap();
        let rpf_bytes = build_rpf9_bytes(
            1,
            0x7A00,
            vec![
                WriteItem {
                    name64: h_src,
                    joaat: None,
                    type_id: 0xFF,
                    deflate_flag: 0,
                    is_resource: false,
                    virtual_word: None,
                    physical_word: None,
                    decoded_size: xml_payload.len() as u64,
                    stored_bytes: s_xml,
                    chunk_format: Some(3),
                    chunks: c_xml,
                },
                WriteItem {
                    name64: h_exe,
                    joaat: None,
                    type_id: 2,
                    deflate_flag: 0,
                    is_resource: false,
                    virtual_word: None,
                    physical_word: None,
                    decoded_size: 1,
                    stored_bytes: s_a,
                    chunk_format: Some(3),
                    chunks: c_a,
                },
                WriteItem {
                    name64: h_arch,
                    joaat: None,
                    type_id: 11,
                    deflate_flag: 0,
                    is_resource: false,
                    virtual_word: None,
                    physical_word: None,
                    decoded_size: 1,
                    stored_bytes: s_b,
                    chunk_format: Some(3),
                    chunks: c_b,
                },
            ],
            &NoKeyProvider,
            None,
        )
        .unwrap();
        let rpf_path = game_dir.join("common.rpf");
        fs::write(&rpf_path, &rpf_bytes).unwrap();

        let db_path = dir.path().join("index.sqlite");
        let mut db = IndexDb::open(&db_path).unwrap();
        db.upsert_archive_and_entries(
            "common.rpf",
            &rpf_path.display().to_string(),
            None,
            rpf_bytes.len() as i64,
            0,
            "fp",
            false,
            "ok",
            None,
            &[
                NewEntryRecord {
                    entry_index: 0,
                    virtual_path: "common.rpf/meta/refs.xml".into(),
                    display_name: "meta/refs.xml".into(),
                    extension: Some("xml".into()),
                    name64_hex: format!("0x{h_src:016x}"),
                    joaat_hex: None,
                    type_id: 0xFF,
                    asset_kind: "xml_text".into(),
                    spec_coverage: "verified".into(),
                    storage_form: "chunked_file".into(),
                    stored_size: 16,
                    decoded_size: xml_payload.len() as i64,
                    is_encrypted: false,
                    is_nested_rpf: false,
                    name_source: "dictionary".into(),
                },
                NewEntryRecord {
                    entry_index: 1,
                    virtual_path: format!("common.rpf/0x{h_exe:016x}.zdr"),
                    display_name: format!("0x{h_exe:016x}.zdr"),
                    extension: Some("zdr".into()),
                    name64_hex: format!("0x{h_exe:016x}"),
                    joaat_hex: None,
                    type_id: 2,
                    asset_kind: "model_drawable".into(),
                    spec_coverage: "partial".into(),
                    storage_form: "chunked_file".into(),
                    stored_size: 16,
                    decoded_size: 1,
                    is_encrypted: false,
                    is_nested_rpf: false,
                    name_source: "unresolved".into(),
                },
                NewEntryRecord {
                    entry_index: 2,
                    virtual_path: format!("common.rpf/0x{h_arch:016x}.zmt"),
                    display_name: format!("0x{h_arch:016x}.zmt"),
                    extension: Some("zmt".into()),
                    name64_hex: format!("0x{h_arch:016x}"),
                    joaat_hex: None,
                    type_id: 11,
                    asset_kind: "metadata_psin".into(),
                    spec_coverage: "partial".into(),
                    storage_form: "chunked_file".into(),
                    stored_size: 16,
                    decoded_size: 1,
                    is_encrypted: false,
                    is_nested_rpf: false,
                    name_source: "unresolved".into(),
                },
            ],
        )
        .unwrap();

        let profile = GameProfile {
            id: "p1".into(),
            name: "Test".into(),
            game_dir,
            exe_path: Some(exe_path),
            external_tables_path: None,
            external_keys_path: None,
            bcpack_tables_path: None,
            platform: PlatformKind::XboxSeries,
            max_nested_depth: 8,
            created_at: jiff::Timestamp::now(),
            last_opened_at: jiff::Timestamp::now(),
            last_indexed_at: None,
        };
        let mut names = NameRegistry::new();
        let handle = HarvestHandle::new();
        let stats = run_harvest(
            &profile,
            &mut db,
            &mut names,
            &NoKeyProvider,
            &HarvestConfig::default(),
            &handle,
            &NoopHarvestSink,
        )
        .unwrap();
        assert_eq!(stats.names_discovered, 2);
        assert_eq!(stats.entries_updated, 2);
        assert!(!stats.cancelled);

        let (rem64, _) = db.unresolved_hash_sets().unwrap();
        assert!(rem64.is_empty());
        let rows = db.list_entries_in_archive("common.rpf", 10, 0).unwrap();
        assert!(rows
            .iter()
            .any(|r| r.display_name == "models/from_exe.zdr" && r.name_source == "harvested"));
        assert!(rows
            .iter()
            .any(|r| r.display_name == "data/from_xml.zmt" && r.name_source == "harvested"));
    }

    #[test]
    fn harvester_resolves_psin_hashes_via_run_and_local() {
        let dir = tempdir().unwrap();
        let game_dir = dir.path().join("game");
        fs::create_dir_all(&game_dir).unwrap();

        let h_root = vicevi_rpf9::joaat(b"DemoRoot");
        let h_speed = vicevi_rpf9::joaat(b"speed");
        let psin_bytes = PsinContainer::build_synthetic_dom(h_root, &[(h_speed, 42, 3)], &[], &[]);
        let xml_bytes = b"<Meta><DemoRoot speed=\"42\"/></Meta>".to_vec();
        let (s_p, c_p) = encode_chunks(&psin_bytes, 3, 0x1_0000).unwrap();
        let (s_x, c_x) = encode_chunks(&xml_bytes, 3, 0x1_0000).unwrap();
        let h_psin = name64("meta/demo");
        let h_xml = name64("config/startup.xml");
        let rpf_bytes = build_rpf9_bytes(
            1,
            0x7A00,
            vec![
                WriteItem {
                    name64: h_psin,
                    joaat: None,
                    type_id: 11,
                    deflate_flag: 0,
                    is_resource: false,
                    virtual_word: None,
                    physical_word: None,
                    decoded_size: psin_bytes.len() as u64,
                    stored_bytes: s_p,
                    chunk_format: Some(3),
                    chunks: c_p,
                },
                WriteItem {
                    name64: h_xml,
                    joaat: None,
                    type_id: 0xFF,
                    deflate_flag: 0,
                    is_resource: false,
                    virtual_word: None,
                    physical_word: None,
                    decoded_size: xml_bytes.len() as u64,
                    stored_bytes: s_x,
                    chunk_format: Some(3),
                    chunks: c_x,
                },
            ],
            &NoKeyProvider,
            None,
        )
        .unwrap();
        let rpf_path = game_dir.join("common.rpf");
        fs::write(&rpf_path, &rpf_bytes).unwrap();

        let db_path = dir.path().join("index.sqlite");
        let mut db = IndexDb::open(&db_path).unwrap();
        db.upsert_archive_and_entries(
            "common.rpf",
            &rpf_path.display().to_string(),
            None,
            rpf_bytes.len() as i64,
            0,
            "fp",
            false,
            "ok",
            None,
            &[
                NewEntryRecord {
                    entry_index: 0,
                    virtual_path: "common.rpf/meta/demo.zmt".into(),
                    display_name: "meta/demo.zmt".into(),
                    extension: Some("zmt".into()),
                    name64_hex: format!("0x{h_psin:016x}"),
                    joaat_hex: None,
                    type_id: 11,
                    asset_kind: "metadata_psin".into(),
                    spec_coverage: "partial".into(),
                    storage_form: "chunked_file".into(),
                    stored_size: 16,
                    decoded_size: psin_bytes.len() as i64,
                    is_encrypted: false,
                    is_nested_rpf: false,
                    name_source: "dictionary".into(),
                },
                NewEntryRecord {
                    entry_index: 1,
                    virtual_path: "common.rpf/config/startup.xml".into(),
                    display_name: "config/startup.xml".into(),
                    extension: Some("xml".into()),
                    name64_hex: format!("0x{h_xml:016x}"),
                    joaat_hex: None,
                    type_id: 0xFF,
                    asset_kind: "xml_text".into(),
                    spec_coverage: "verified".into(),
                    storage_form: "chunked_file".into(),
                    stored_size: 16,
                    decoded_size: xml_bytes.len() as i64,
                    is_encrypted: false,
                    is_nested_rpf: false,
                    name_source: "dictionary".into(),
                },
            ],
        )
        .unwrap();
        drop(db);

        let profile = GameProfile {
            id: "p_psin".into(),
            name: "PSIN Test".into(),
            game_dir,
            exe_path: None,
            external_tables_path: None,
            external_keys_path: None,
            bcpack_tables_path: None,
            platform: PlatformKind::XboxSeries,
            max_nested_depth: 8,
            created_at: jiff::Timestamp::now(),
            last_opened_at: jiff::Timestamp::now(),
            last_indexed_at: None,
        };

        // 1. Local bounded helper resolves DemoRoot + speed without running full harvest.
        let mut names_local = NameRegistry::new();
        let resolved_local = harvest_psin_hashes_local(
            &profile,
            &db_path,
            &mut names_local,
            &NoKeyProvider,
            Some("common.rpf"),
            &HashSet::new(),
            &HashSet::from([h_root, h_speed]),
        );
        assert_eq!(resolved_local, 2);
        assert_eq!(names_local.resolve_hash_only(h_root), Some("DemoRoot"));
        assert_eq!(names_local.resolve_hash_only(h_speed), Some("speed"));

        // 2. Full harvest also resolves PSIN hashes even with zero unresolved filenames.
        let mut db = IndexDb::open(&db_path).unwrap();
        let mut names_full = NameRegistry::new();
        let stats = run_harvest(
            &profile,
            &mut db,
            &mut names_full,
            &NoKeyProvider,
            &HarvestConfig::default(),
            &HarvestHandle::new(),
            &NoopHarvestSink,
        )
        .unwrap();
        assert_eq!(stats.psin_hashes_resolved, 2);
        assert_eq!(names_full.resolve_hash_only(h_root), Some("DemoRoot"));
    }
}
