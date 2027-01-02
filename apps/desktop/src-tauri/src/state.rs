use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use vicevi_assets::texture::{load_bcpack_tables, BcPackTables};
use vicevi_crypto::{
    default_cache_dir, load_cached_key_material, load_external_tables_and_keys, read_pe64_rdata,
    save_cached_key_material, scan_pe64_key_material, scan_table_sets, KeyProvider,
    MemoryKeyProvider, NoKeyProvider, PlatformProfile,
};
use vicevi_index::{discover_bcpack_tables, GameProfile, IndexHandle, ProfileStore};
use vicevi_names::NameRegistry;

#[derive(Debug, Clone, Serialize)]
pub struct KeySourceStatus {
    pub source: String,
    pub has_decrypt_support: bool,
    pub detail: String,
    pub bcpack_loaded: bool,
    pub bcpack_path: Option<String>,
}

fn sha256_file_hex(path: &Path) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(hex::encode(h.finalize()))
}

type BcpackCacheEntry = Option<(PathBuf, Arc<BcPackTables>)>;
type PsinAttemptedSet = (HashSet<u64>, HashSet<u32>);

pub struct AppState {
    pub profiles: Mutex<ProfileStore>,
    pub index_handles: Mutex<HashMap<String, IndexHandle>>,
    pub harvest_handles: Mutex<HashMap<String, vicevi_index::HarvestHandle>>,
    pub key_cache: Mutex<HashMap<String, Arc<dyn KeyProvider>>>,
    pub names_cache: Mutex<HashMap<String, Arc<Mutex<NameRegistry>>>>,
    pub bcpack_cache: Mutex<HashMap<String, BcpackCacheEntry>>,
    pub psin_auto_harvested: Mutex<HashMap<String, PsinAttemptedSet>>,
}

impl AppState {
    pub fn initialize() -> Self {
        let store = ProfileStore::load_default().expect("failed to load ViceVI profile store");
        Self {
            profiles: Mutex::new(store),
            index_handles: Mutex::new(HashMap::new()),
            harvest_handles: Mutex::new(HashMap::new()),
            key_cache: Mutex::new(HashMap::new()),
            names_cache: Mutex::new(HashMap::new()),
            bcpack_cache: Mutex::new(HashMap::new()),
            psin_auto_harvested: Mutex::new(HashMap::new()),
        }
    }

    pub fn profile(
        &self,
        id_or_name: &str,
    ) -> Result<(GameProfile, std::path::PathBuf, std::path::PathBuf), String> {
        let store = self.profiles.lock().map_err(|_| "profile lock poisoned")?;
        let prof = store
            .find(id_or_name)
            .cloned()
            .ok_or_else(|| format!("profile '{id_or_name}' not found"))?;
        let pdir = store.profile_dir(&prof.id);
        let db_path = store.profile_db_path(&prof.id);
        Ok((prof, pdir, db_path))
    }

    pub fn bcpack_tables_for(&self, profile: &GameProfile) -> Option<(PathBuf, Arc<BcPackTables>)> {
        if let Ok(cache) = self.bcpack_cache.lock() {
            if let Some(entry) = cache.get(&profile.id) {
                return entry.clone();
            }
        }
        let found =
            discover_bcpack_tables(&profile.game_dir, profile.bcpack_tables_path.as_deref())
                .and_then(|path| {
                    load_bcpack_tables(&path)
                        .ok()
                        .map(|tables| (path, Arc::new(tables)))
                });
        if let Ok(mut cache) = self.bcpack_cache.lock() {
            cache.insert(profile.id.clone(), found.clone());
        }
        found
    }

    pub fn invalidate_bcpack_cache(&self, profile_id: &str) {
        if let Ok(mut cache) = self.bcpack_cache.lock() {
            cache.remove(profile_id);
        }
    }

    pub fn keys_for(&self, profile: &GameProfile) -> Arc<dyn KeyProvider> {
        if let Ok(cache) = self.key_cache.lock() {
            if let Some(k) = cache.get(&profile.id) {
                return Arc::clone(k);
            }
        }
        let provider: Arc<dyn KeyProvider> = if let (Some(t), Some(k)) = (
            profile.external_tables_path.as_deref(),
            profile.external_keys_path.as_deref(),
        ) {
            load_external_tables_and_keys(t, k, None)
                .map(|m| m.into_arc())
                .unwrap_or_else(|_| Arc::new(NoKeyProvider))
        } else {
            let exe = profile.exe_path.clone().or_else(|| {
                let name = PlatformProfile::for_kind(profile.platform).executable_name;
                let cand = profile.game_dir.join(name);
                cand.exists().then_some(cand)
            });
            match exe {
                Some(p) => {
                    let cache_dir = default_cache_dir();
                    let exe_sha = sha256_file_hex(&p);
                    if let (Some(ref cdir), Some(ref sha)) = (&cache_dir, &exe_sha) {
                        if let Ok(Some(mat)) = load_cached_key_material(cdir, sha) {
                            let need_candidates = mat.encrypt_tables.is_none();
                            let mut mem = MemoryKeyProvider::from_discovered("cached-exe", mat)
                                .with_cache_persistence(cache_dir.clone(), Some(p.clone()));
                            if need_candidates {
                                if let Ok(rd) = read_pe64_rdata(&p) {
                                    let cands = scan_table_sets(&rd);
                                    if !cands.is_empty() {
                                        mem = mem.with_candidates(cands);
                                    }
                                }
                            }
                            let prov = mem.into_arc();
                            if let Ok(mut cache) = self.key_cache.lock() {
                                cache.insert(profile.id.clone(), Arc::clone(&prov));
                            }
                            return prov;
                        }
                    }
                    match scan_pe64_key_material(&p) {
                        Ok(mat) => {
                            if mat.decrypt_tables.is_some() {
                                if let Some(ref cdir) = cache_dir {
                                    let _ = save_cached_key_material(cdir, &mat);
                                }
                            }
                            MemoryKeyProvider::from_discovered("runtime-exe", mat)
                                .with_cache_persistence(cache_dir.clone(), Some(p.clone()))
                                .into_arc()
                        }
                        Err(_) => Arc::new(NoKeyProvider),
                    }
                }
                None => Arc::new(NoKeyProvider),
            }
        };
        if let Ok(mut cache) = self.key_cache.lock() {
            cache.insert(profile.id.clone(), Arc::clone(&provider));
        }
        provider
    }

    pub fn key_source_status(&self, profile: &GameProfile) -> KeySourceStatus {
        let provider = self.keys_for(profile);
        let source = provider.provider_name().to_string();
        let has_decrypt_support = provider.has_decrypt_support();
        let detail = match source.as_str() {
            "external-tables-keys" => "External tables.bin / keys.bin".to_string(),
            "cached-exe" => "Cached PE64 key material".to_string(),
            "runtime-exe" => "Scanned from executable".to_string(),
            _ => "No decryption keys available".to_string(),
        };
        let bcpack = self.bcpack_tables_for(profile);
        KeySourceStatus {
            source,
            has_decrypt_support,
            detail,
            bcpack_loaded: bcpack.is_some(),
            bcpack_path: bcpack.map(|(p, _)| p.display().to_string()),
        }
    }

    pub fn names_for(&self, profile: &GameProfile, names_path: &Path) -> Arc<Mutex<NameRegistry>> {
        if let Ok(cache) = self.names_cache.lock() {
            if let Some(n) = cache.get(&profile.id) {
                return Arc::clone(n);
            }
        }
        let mut reg = if names_path.exists() {
            NameRegistry::load_json(names_path).unwrap_or_default()
        } else {
            NameRegistry::new()
        };
        let demo = profile.game_dir.join("vicevi_demo_names.txt");
        if demo.exists() {
            let _ = reg.import_dictionary_file(&demo);
        }
        let arc = Arc::new(Mutex::new(reg));
        if let Ok(mut cache) = self.names_cache.lock() {
            cache.insert(profile.id.clone(), Arc::clone(&arc));
        }
        arc
    }
}
