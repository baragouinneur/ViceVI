//! Asynchronous incremental recursive RPF9 indexer with pause, resume, cancel,
//! configurable depth/resource limits, graceful corruption isolation, and progress streaming.

use crate::db::{IndexDb, NewEntryRecord};
use crate::IndexResult;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, UNIX_EPOCH};
use vicevi_assets::classify_asset;
use vicevi_crypto::{KeyProvider, PlatformProfile};
use vicevi_names::{NameRegistry, NameSource};
use vicevi_rpf9::{Archive, StorageForm};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexConfig {
    pub max_nested_depth: usize,
    pub max_archives_per_scan: usize,
    pub full_reindex: bool,
    pub sniff_entry_magic: bool,
}

impl Default for IndexConfig {
    fn default() -> Self {
        Self {
            max_nested_depth: 8,
            max_archives_per_scan: 20_000,
            full_reindex: false,
            sniff_entry_magic: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndexState {
    Idle,
    Running,
    Paused,
    Cancelled,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexProgress {
    pub profile_id: String,
    pub state: IndexState,
    pub phase: String,
    pub current_archive: Option<String>,
    pub archives_done: usize,
    pub archives_total: usize,
    pub archives_skipped_unchanged: usize,
    pub archives_failed: usize,
    pub entries_indexed: usize,
    pub bytes_scanned: u64,
    pub bytes_total: u64,
    pub eta_seconds: Option<f64>,
    pub warnings: Vec<String>,
}

/// Callback sink for streaming progress updates (used by Tauri event emitter and CLI).
pub trait ProgressSink: Send + Sync {
    fn on_progress(&self, progress: &IndexProgress);
}

#[derive(Default)]
pub struct NoopProgressSink;

impl ProgressSink for NoopProgressSink {
    fn on_progress(&self, _progress: &IndexProgress) {}
}

/// Thread-safe handle allowing UI/CLI to pause, resume, cancel, and inspect a running scan.
#[derive(Clone)]
pub struct IndexHandle {
    paused: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    latest: Arc<Mutex<IndexProgress>>,
}

impl IndexHandle {
    pub fn new(profile_id: String) -> Self {
        Self {
            paused: Arc::new(AtomicBool::new(false)),
            cancelled: Arc::new(AtomicBool::new(false)),
            latest: Arc::new(Mutex::new(IndexProgress {
                profile_id,
                state: IndexState::Idle,
                phase: "idle".into(),
                current_archive: None,
                archives_done: 0,
                archives_total: 0,
                archives_skipped_unchanged: 0,
                archives_failed: 0,
                entries_indexed: 0,
                bytes_scanned: 0,
                bytes_total: 0,
                eta_seconds: None,
                warnings: Vec::new(),
            })),
        }
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
        if let Ok(mut p) = self.latest.lock() {
            if p.state == IndexState::Running {
                p.state = IndexState::Paused;
            }
        }
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
        if let Ok(mut p) = self.latest.lock() {
            if p.state == IndexState::Paused {
                p.state = IndexState::Running;
            }
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        if let Ok(mut p) = self.latest.lock() {
            p.state = IndexState::Cancelled;
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn status(&self) -> IndexProgress {
        self.latest
            .lock()
            .map(|p| p.clone())
            .unwrap_or_else(|_| IndexProgress {
                profile_id: String::new(),
                state: IndexState::Failed,
                phase: "lock_error".into(),
                current_archive: None,
                archives_done: 0,
                archives_total: 0,
                archives_skipped_unchanged: 0,
                archives_failed: 0,
                entries_indexed: 0,
                bytes_scanned: 0,
                bytes_total: 0,
                eta_seconds: None,
                warnings: vec!["progress lock poisoned".into()],
            })
    }

    fn update(&self, sink: &dyn ProgressSink, f: impl FnOnce(&mut IndexProgress)) {
        let snapshot = {
            let Ok(mut p) = self.latest.lock() else {
                return;
            };
            f(&mut p);
            p.clone()
        };
        sink.on_progress(&snapshot);
    }

    async fn wait_if_paused(&self, sink: &dyn ProgressSink) {
        while self.is_paused() && !self.is_cancelled() {
            self.update(sink, |p| p.state = IndexState::Paused);
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        if !self.is_cancelled() {
            self.update(sink, |p| p.state = IndexState::Running);
        }
    }
}

/// Run an incremental or full background index of `game_dir` into `db_path`.
#[allow(clippy::too_many_arguments)]
pub async fn run_index(
    game_dir: PathBuf,
    db_path: PathBuf,
    platform: PlatformProfile,
    keys: Arc<dyn KeyProvider>,
    names: Arc<Mutex<NameRegistry>>,
    config: IndexConfig,
    handle: IndexHandle,
    sink: Arc<dyn ProgressSink>,
) -> IndexResult<IndexProgress> {
    let start_time = Instant::now();

    handle.update(sink.as_ref(), |p| {
        p.state = IndexState::Running;
        p.phase = "discovering".into();
        p.warnings.clear();
    });

    // Discover disk `.rpf` and loose `.ttpf` files without loading payloads.
    let mut disk_rpfs: Vec<(PathBuf, String, u64, i64)> = Vec::new();
    let mut loose_ttpfs: Vec<(PathBuf, String, u64, i64)> = Vec::new();
    let mut valid_disk_paths = HashSet::new();

    for entry in WalkDir::new(&game_dir).into_iter().filter_map(Result::ok) {
        if handle.is_cancelled() {
            handle.update(sink.as_ref(), |p| {
                p.state = IndexState::Cancelled;
                p.phase = "cancelled".into();
            });
            return Ok(handle.status());
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path().to_path_buf();
        let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
            continue;
        };
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let size = meta.len();
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64)
            .unwrap_or(0);
        let rel = path
            .strip_prefix(&game_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        if ext.eq_ignore_ascii_case("rpf") {
            valid_disk_paths.insert(path.display().to_string());
            disk_rpfs.push((path, rel, size, mtime_ns));
        } else if ext.eq_ignore_ascii_case("ttpf") {
            valid_disk_paths.insert(path.display().to_string());
            loose_ttpfs.push((path, rel, size, mtime_ns));
        }
    }

    disk_rpfs.sort_by(|a, b| a.1.cmp(&b.1));
    loose_ttpfs.sort_by(|a, b| a.1.cmp(&b.1));

    let total_bytes: u64 =
        disk_rpfs.iter().map(|x| x.2).sum::<u64>() + loose_ttpfs.iter().map(|x| x.2).sum::<u64>();
    let total_count = disk_rpfs.len() + loose_ttpfs.len();

    handle.update(sink.as_ref(), |p| {
        p.phase = "indexing".into();
        p.archives_total = total_count;
        p.bytes_total = total_bytes;
    });

    let mut db = IndexDb::open(&db_path)?;
    if config.full_reindex {
        db.clear_all()?;
    } else {
        let _ = db.prune_missing_disk_archives(&valid_disk_paths)?;
    }

    let mut total_entries_indexed = 0usize;
    let mut archives_done = 0usize;
    let mut archives_skipped = 0usize;
    let mut archives_failed = 0usize;
    let mut bytes_scanned = 0u64;

    for (path, rel_path, size, mtime_ns) in disk_rpfs {
        if handle.is_cancelled() {
            break;
        }
        handle.wait_if_paused(sink.as_ref()).await;
        if handle.is_cancelled() {
            break;
        }
        if archives_done >= config.max_archives_per_scan {
            handle.update(sink.as_ref(), |p| {
                p.warnings.push(format!(
                    "archive limit ({}) reached; stopping scan cleanly",
                    config.max_archives_per_scan
                ));
            });
            break;
        }

        handle.update(sink.as_ref(), |p| {
            p.current_archive = Some(rel_path.clone());
        });

        let fingerprint = header_fingerprint(&path);
        // Incremental check: skip unchanged top-level archives unless full_reindex is requested.
        if !config.full_reindex {
            if let Ok(Some(prev)) = db.lookup_archive(&rel_path) {
                if prev.file_size == size as i64
                    && prev.mtime_ns == mtime_ns
                    && prev.header_fingerprint == fingerprint
                    && prev.status == "ok"
                {
                    archives_skipped += 1;
                    archives_done += 1;
                    bytes_scanned += size;
                    total_entries_indexed += prev.entry_count as usize;
                    let eta = estimate_eta(start_time, bytes_scanned, total_bytes);
                    handle.update(sink.as_ref(), |p| {
                        p.archives_done = archives_done;
                        p.archives_skipped_unchanged = archives_skipped;
                        p.entries_indexed = total_entries_indexed;
                        p.bytes_scanned = bytes_scanned;
                        p.eta_seconds = eta;
                    });
                    continue;
                }
            }
        }

        // Open and recursively index archive on a blocking worker to keep Tokio responsive.
        let path_cl = path.clone();
        let rel_cl = rel_path.clone();
        let keys_cl = Arc::clone(&keys);
        let names_cl = Arc::clone(&names);
        let plat_cl = platform.clone();
        let max_depth = config.max_nested_depth;
        let sniff = config.sniff_entry_magic;

        let index_res = tokio::task::spawn_blocking(move || {
            match Archive::open_file(&path_cl, keys_cl.as_ref()) {
                Ok(archive) => {
                    let mut out = Vec::new();
                    collect_archive_tree(
                        &archive,
                        &rel_cl,
                        &path_cl.display().to_string(),
                        None,
                        0,
                        max_depth,
                        sniff,
                        keys_cl.as_ref(),
                        &names_cl,
                        &plat_cl,
                        &mut out,
                    );
                    Ok(out)
                }
                Err(e) => Err(e.to_string()),
            }
        })
        .await;

        match index_res {
            Ok(Ok(collected)) => {
                // Insert parent-first so parent_archive_id foreign keys resolve cleanly.
                let mut id_map = std::collections::HashMap::<String, i64>::new();
                for item in collected {
                    let parent_id = item
                        .parent_virtual_path
                        .as_deref()
                        .and_then(|pv| id_map.get(pv).copied());
                    let aid = db.upsert_archive_and_entries(
                        &item.virtual_path,
                        &item.disk_path,
                        parent_id,
                        size as i64,
                        mtime_ns,
                        &fingerprint,
                        item.toc_encrypted,
                        &item.status,
                        item.error_message.as_deref(),
                        &item.entries,
                    )?;
                    id_map.insert(item.virtual_path, aid);
                    total_entries_indexed += item.entries.len();
                    if item.status != "ok" {
                        archives_failed += 1;
                        if let Some(msg) = item.error_message {
                            handle.update(sink.as_ref(), |p| p.warnings.push(msg));
                        }
                    }
                }
            }
            Ok(Err(err_msg)) => {
                archives_failed += 1;
                let _ = db.upsert_archive_and_entries(
                    &rel_path,
                    &path.display().to_string(),
                    None,
                    size as i64,
                    mtime_ns,
                    &fingerprint,
                    false,
                    "corrupt",
                    Some(&err_msg),
                    &[],
                );
                handle.update(sink.as_ref(), |p| {
                    p.warnings.push(format!("{rel_path}: {err_msg}"));
                });
            }
            Err(join_err) => {
                archives_failed += 1;
                handle.update(sink.as_ref(), |p| {
                    p.warnings
                        .push(format!("{rel_path}: worker panic {join_err}"));
                });
            }
        }

        archives_done += 1;
        bytes_scanned += size;
        let eta = estimate_eta(start_time, bytes_scanned, total_bytes);
        handle.update(sink.as_ref(), |p| {
            p.archives_done = archives_done;
            p.archives_failed = archives_failed;
            p.entries_indexed = total_entries_indexed;
            p.bytes_scanned = bytes_scanned;
            p.eta_seconds = eta;
        });
    }

    // Index loose `.ttpf` texture stores as single-entry records for global searchability.
    for (path, rel_path, size, mtime_ns) in loose_ttpfs {
        if handle.is_cancelled() {
            break;
        }
        let fp = header_fingerprint(&path);
        let entry_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&rel_path)
            .to_string();
        let rec = NewEntryRecord {
            entry_index: 0,
            virtual_path: rel_path.clone(),
            display_name: entry_name,
            extension: Some("ttpf".into()),
            name64_hex: format!("0x{:016x}", vicevi_rpf9::name64(&rel_path)),
            joaat_hex: Some(format!("0x{:08x}", vicevi_rpf9::joaat(rel_path.as_bytes()))),
            type_id: 0xFF,
            asset_kind: "texture_store".into(),
            spec_coverage: "verified".into(),
            storage_form: "raw_file".into(),
            stored_size: size as i64,
            decoded_size: size as i64,
            is_encrypted: false,
            is_nested_rpf: false,
            name_source: "harvested".into(),
        };
        let _ = db.upsert_archive_and_entries(
            &rel_path,
            &path.display().to_string(),
            None,
            size as i64,
            mtime_ns,
            &fp,
            false,
            "ok",
            None,
            &[rec],
        );
        archives_done += 1;
        bytes_scanned += size;
        total_entries_indexed += 1;
        handle.update(sink.as_ref(), |p| {
            p.archives_done = archives_done;
            p.entries_indexed = total_entries_indexed;
            p.bytes_scanned = bytes_scanned;
        });
    }

    let final_state = if handle.is_cancelled() {
        IndexState::Cancelled
    } else {
        IndexState::Completed
    };
    handle.update(sink.as_ref(), |p| {
        p.state = final_state;
        p.phase = if final_state == IndexState::Cancelled {
            "cancelled".into()
        } else {
            "done".into()
        };
        p.current_archive = None;
        p.eta_seconds = Some(0.0);
    });

    Ok(handle.status())
}

struct CollectedArchive {
    virtual_path: String,
    disk_path: String,
    parent_virtual_path: Option<String>,
    toc_encrypted: bool,
    status: String,
    error_message: Option<String>,
    entries: Vec<NewEntryRecord>,
}

#[allow(clippy::too_many_arguments)]
fn collect_archive_tree(
    archive: &Archive,
    virtual_path: &str,
    disk_path: &str,
    parent_virtual_path: Option<&str>,
    depth: usize,
    max_depth: usize,
    sniff_magic: bool,
    keys: &dyn KeyProvider,
    names: &Arc<Mutex<NameRegistry>>,
    platform: &PlatformProfile,
    out: &mut Vec<CollectedArchive>,
) {
    let mut records = Vec::with_capacity(archive.entries().len());
    let mut nested_queue: Vec<(vicevi_rpf9::Entry, String)> = Vec::new();

    for entry in archive.entries() {
        let resolved = {
            let guard = names.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve(entry.name64, entry.joaat, entry.location.type_id, platform)
        };
        let head = if sniff_magic
            && !entry.is_nested_rpf()
            && entry.cipher.is_none()
            && entry.storage_form() == StorageForm::RawFile
        {
            archive.read_raw_slice(entry, 0, 32).ok()
        } else {
            None
        };
        let effective_ext = resolved.extension.clone().or_else(|| {
            std::path::Path::new(&resolved.display_name)
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
        });
        let (kind, cov) = classify_asset(
            entry.location.type_id,
            effective_ext.as_deref(),
            head.as_deref(),
        );
        let entry_vpath = format!("{virtual_path}/{}", resolved.display_name);
        let storage_form = match entry.storage_form() {
            StorageForm::Resource => "resource",
            StorageForm::ChunkedFile => "chunked_file",
            StorageForm::RawFile => "raw_file",
            StorageForm::RawDeflate => "raw_deflate",
        };
        let name_source = match resolved.source {
            NameSource::CustomLabel => "custom_label",
            NameSource::Harvested => "harvested",
            NameSource::Dictionary => "dictionary",
            NameSource::Unresolved => "unresolved",
        };

        records.push(NewEntryRecord {
            entry_index: entry.index as i64,
            virtual_path: entry_vpath.clone(),
            display_name: resolved.display_name.clone(),
            extension: effective_ext,
            name64_hex: format!("0x{:016x}", entry.name64),
            joaat_hex: entry.joaat.map(|j| format!("0x{j:08x}")),
            type_id: entry.location.type_id as i64,
            asset_kind: kind.as_str().into(),
            spec_coverage: cov.as_str().into(),
            storage_form: storage_form.into(),
            stored_size: entry.location.stored_size as i64,
            decoded_size: entry.location.decoded_size as i64,
            is_encrypted: entry.cipher.is_some(),
            is_nested_rpf: entry.is_nested_rpf(),
            name_source: name_source.into(),
        });

        if entry.is_nested_rpf() && depth < max_depth {
            nested_queue.push((entry.clone(), entry_vpath));
        }
    }

    out.push(CollectedArchive {
        virtual_path: virtual_path.to_string(),
        disk_path: disk_path.to_string(),
        parent_virtual_path: parent_virtual_path.map(str::to_string),
        toc_encrypted: archive.header().is_toc_encrypted(),
        status: "ok".into(),
        error_message: None,
        entries: records,
    });

    for (ne, nvpath) in nested_queue {
        match archive.open_nested(&ne, keys) {
            Ok(sub) => {
                collect_archive_tree(
                    &sub,
                    &nvpath,
                    disk_path,
                    Some(virtual_path),
                    depth + 1,
                    max_depth,
                    sniff_magic,
                    keys,
                    names,
                    platform,
                    out,
                );
            }
            Err(e) => {
                out.push(CollectedArchive {
                    virtual_path: nvpath,
                    disk_path: disk_path.to_string(),
                    parent_virtual_path: Some(virtual_path.to_string()),
                    toc_encrypted: false,
                    status: "corrupt".into(),
                    error_message: Some(e.to_string()),
                    entries: Vec::new(),
                });
            }
        }
    }
}

fn header_fingerprint(path: &Path) -> String {
    let mut buf = [0u8; 64];
    let n = File::open(path)
        .and_then(|mut f| f.read(&mut buf))
        .unwrap_or(0);
    let mut h = Sha256::new();
    h.update(&buf[..n]);
    hex::encode(&h.finalize()[..8])
}

fn estimate_eta(start: Instant, done: u64, total: u64) -> Option<f64> {
    if done == 0 || done >= total {
        return None;
    }
    let elapsed = start.elapsed().as_secs_f64();
    if elapsed < 0.05 {
        return None;
    }
    let rate = done as f64 / elapsed;
    if rate <= 0.0 {
        return None;
    }
    Some((total - done) as f64 / rate)
}
