use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use vicevi_crypto::{
    load_external_tables_and_keys, scan_pe64_key_material, KeyProvider, MemoryKeyProvider,
    NoKeyProvider, PlatformProfile,
};
use vicevi_index::{GameProfile, IndexHandle, ProfileStore};
use vicevi_names::NameRegistry;

pub struct AppState {
    pub profiles: Mutex<ProfileStore>,
    pub index_handles: Mutex<HashMap<String, IndexHandle>>,
    pub key_cache: Mutex<HashMap<String, Arc<dyn KeyProvider>>>,
    pub names_cache: Mutex<HashMap<String, Arc<Mutex<NameRegistry>>>>,
}

impl AppState {
    pub fn initialize() -> Self {
        let store = ProfileStore::load_default().expect("failed to load ViceVI profile store");
        Self {
            profiles: Mutex::new(store),
            index_handles: Mutex::new(HashMap::new()),
            key_cache: Mutex::new(HashMap::new()),
            names_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn profile(&self, id_or_name: &str) -> Result<(GameProfile, std::path::PathBuf, std::path::PathBuf), String> {
        let store = self.profiles.lock().map_err(|_| "profile lock poisoned")?;
        let prof = store
            .find(id_or_name)
            .cloned()
            .ok_or_else(|| format!("profile '{id_or_name}' not found"))?;
        let pdir = store.profile_dir(&prof.id);
        let db_path = store.profile_db_path(&prof.id);
        Ok((prof, pdir, db_path))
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
                Some(p) => scan_pe64_key_material(&p)
                    .map(|mat| MemoryKeyProvider::from_discovered("runtime-exe", mat).into_arc())
                    .unwrap_or_else(|_| Arc::new(NoKeyProvider)),
                None => Arc::new(NoKeyProvider),
            }
        };
        if let Ok(mut cache) = self.key_cache.lock() {
            cache.insert(profile.id.clone(), Arc::clone(&provider));
        }
        provider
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
