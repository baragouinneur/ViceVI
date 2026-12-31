//! Multi-profile game installation discovery, persistence, validation, and relinking.

use crate::{IndexError, IndexResult};
use directories::ProjectDirs;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use vicevi_crypto::{PlatformKind, PlatformProfile};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedInstallation {
    pub path: PathBuf,
    pub platform: PlatformKind,
    pub executable: Option<PathBuf>,
    pub rpf_count: usize,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileStatus {
    Valid,
    MissingExecutable,
    MovedOrMissing,
    NoArchives,
}

fn default_max_nested_depth() -> usize {
    8
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameProfile {
    pub id: String,
    pub name: String,
    pub game_dir: PathBuf,
    pub platform: PlatformKind,
    pub exe_path: Option<PathBuf>,
    pub external_tables_path: Option<PathBuf>,
    pub external_keys_path: Option<PathBuf>,
    #[serde(default)]
    pub bcpack_tables_path: Option<PathBuf>,
    #[serde(default = "default_max_nested_depth")]
    pub max_nested_depth: usize,
    pub created_at: Timestamp,
    pub last_opened_at: Timestamp,
    pub last_indexed_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileValidation {
    pub profile_id: String,
    pub status: ProfileStatus,
    pub message: String,
    pub rpf_count: usize,
    pub exe_found: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProfileStoreData {
    pub last_active_profile_id: Option<String>,
    pub profiles: Vec<GameProfile>,
}

/// Manages local profile persistence in OS app-data (or a custom directory for tests/CLI).
#[derive(Debug, Clone)]
pub struct ProfileStore {
    root_dir: PathBuf,
    pub data: ProfileStoreData,
}

impl ProfileStore {
    pub fn default_root() -> IndexResult<PathBuf> {
        if let Ok(custom) = std::env::var("VICEVI_DATA_DIR") {
            return Ok(PathBuf::from(custom));
        }
        ProjectDirs::from("io", "vicevi", "ViceVI")
            .map(|p| p.data_local_dir().to_path_buf())
            .ok_or_else(|| IndexError::Profile("could not determine OS app-data directory".into()))
    }

    pub fn load_default() -> IndexResult<Self> {
        Self::load_from(Self::default_root()?)
    }

    pub fn load_from(root_dir: PathBuf) -> IndexResult<Self> {
        fs::create_dir_all(&root_dir)?;
        let file = root_dir.join("profiles.json");
        let data = if file.exists() {
            serde_json::from_slice(&fs::read(&file)?)?
        } else {
            ProfileStoreData::default()
        };
        Ok(Self { root_dir, data })
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn profile_dir(&self, id: &str) -> PathBuf {
        self.root_dir.join("profiles").join(id)
    }

    pub fn profile_db_path(&self, id: &str) -> PathBuf {
        self.profile_dir(id).join("index.db")
    }

    pub fn profile_names_path(&self, id: &str) -> PathBuf {
        self.profile_dir(id).join("names.json")
    }

    pub fn save(&self) -> IndexResult<()> {
        use std::io::Write;
        fs::create_dir_all(&self.root_dir)?;
        let file = self.root_dir.join("profiles.json");
        let mut tmp = tempfile::NamedTempFile::new_in(&self.root_dir)?;
        tmp.write_all(&serde_json::to_vec_pretty(&self.data)?)?;
        tmp.flush()?;
        tmp.persist(&file).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn add_profile(
        &mut self,
        name: String,
        game_dir: PathBuf,
        platform: Option<PlatformKind>,
    ) -> IndexResult<GameProfile> {
        let detected_platform = platform.unwrap_or_else(|| infer_platform(&game_dir));
        let prof_spec = PlatformProfile::for_kind(detected_platform);
        let exe_candidate = game_dir.join(&prof_spec.executable_name);
        let exe_path = exe_candidate.exists().then_some(exe_candidate);
        let bcpack_tables_path = discover_bcpack_tables(&game_dir, None);
        let now = Timestamp::now();

        let id = Uuid::new_v4().to_string();
        let profile = GameProfile {
            id: id.clone(),
            name,
            game_dir,
            platform: detected_platform,
            exe_path,
            external_tables_path: None,
            external_keys_path: None,
            bcpack_tables_path,
            max_nested_depth: default_max_nested_depth(),
            created_at: now,
            last_opened_at: now,
            last_indexed_at: None,
        };
        fs::create_dir_all(self.profile_dir(&id))?;
        self.data.profiles.push(profile.clone());
        self.data.last_active_profile_id = Some(id);
        self.save()?;
        Ok(profile)
    }

    pub fn update_profile_settings(
        &mut self,
        id_or_name: &str,
        external_tables_path: Option<Option<PathBuf>>,
        external_keys_path: Option<Option<PathBuf>>,
        bcpack_tables_path: Option<Option<PathBuf>>,
        max_nested_depth: Option<usize>,
    ) -> IndexResult<GameProfile> {
        let p = self
            .find_mut(id_or_name)
            .ok_or_else(|| IndexError::Profile(format!("profile '{id_or_name}' not found")))?;
        if let Some(t) = external_tables_path {
            p.external_tables_path = t;
        }
        if let Some(k) = external_keys_path {
            p.external_keys_path = k;
        }
        if let Some(b) = bcpack_tables_path {
            p.bcpack_tables_path = b;
        }
        if let Some(d) = max_nested_depth {
            p.max_nested_depth = d.clamp(1, 16);
        }
        let cloned = p.clone();
        self.save()?;
        Ok(cloned)
    }

    pub fn find(&self, id_or_name: &str) -> Option<&GameProfile> {
        self.data
            .profiles
            .iter()
            .find(|p| p.id == id_or_name || p.name.eq_ignore_ascii_case(id_or_name))
    }

    pub fn find_mut(&mut self, id_or_name: &str) -> Option<&mut GameProfile> {
        self.data
            .profiles
            .iter_mut()
            .find(|p| p.id == id_or_name || p.name.eq_ignore_ascii_case(id_or_name))
    }

    pub fn active_profile(&self) -> Option<&GameProfile> {
        self.data
            .last_active_profile_id
            .as_deref()
            .and_then(|id| self.find(id))
            .or_else(|| self.data.profiles.first())
    }

    pub fn set_active(&mut self, id_or_name: &str) -> IndexResult<GameProfile> {
        let now = Timestamp::now();
        let p = self
            .find_mut(id_or_name)
            .ok_or_else(|| IndexError::Profile(format!("profile '{id_or_name}' not found")))?;
        p.last_opened_at = now;
        let cloned = p.clone();
        self.data.last_active_profile_id = Some(cloned.id.clone());
        self.save()?;
        Ok(cloned)
    }

    pub fn relink_profile(
        &mut self,
        id_or_name: &str,
        new_dir: PathBuf,
    ) -> IndexResult<GameProfile> {
        let platform = infer_platform(&new_dir);
        let spec = PlatformProfile::for_kind(platform);
        let exe_candidate = new_dir.join(&spec.executable_name);
        let p = self
            .find_mut(id_or_name)
            .ok_or_else(|| IndexError::Profile(format!("profile '{id_or_name}' not found")))?;
        p.game_dir = new_dir;
        p.platform = platform;
        p.exe_path = exe_candidate.exists().then_some(exe_candidate);
        if p.bcpack_tables_path.is_none() {
            p.bcpack_tables_path = discover_bcpack_tables(&p.game_dir, None);
        }
        p.last_opened_at = Timestamp::now();
        let cloned = p.clone();
        self.save()?;
        Ok(cloned)
    }

    pub fn remove_profile(&mut self, id_or_name: &str) -> IndexResult<bool> {
        self.remove_profile_with_data(id_or_name, false)
    }

    /// Remove a profile from the store and optionally delete its local app-data folder
    /// (`<root_dir>/profiles/<id>`). Never touches `game_dir`.
    pub fn remove_profile_with_data(
        &mut self,
        id_or_name: &str,
        delete_data: bool,
    ) -> IndexResult<bool> {
        let Some(pos) = self
            .data
            .profiles
            .iter()
            .position(|p| p.id == id_or_name || p.name.eq_ignore_ascii_case(id_or_name))
        else {
            return Ok(false);
        };
        let removed = self.data.profiles.remove(pos);
        if self.data.last_active_profile_id.as_deref() == Some(&removed.id) {
            self.data.last_active_profile_id = self.data.profiles.first().map(|p| p.id.clone());
        }
        self.save()?;
        if delete_data {
            let profiles_root = self.root_dir.join("profiles");
            let target = self.profile_dir(&removed.id);
            if target.exists() {
                if let (Ok(root_canon), Ok(target_canon)) =
                    (profiles_root.canonicalize(), target.canonicalize())
                {
                    if target_canon.starts_with(&root_canon) && target_canon != root_canon {
                        let _ = fs::remove_dir_all(&target_canon);
                    }
                }
            }
        }
        Ok(true)
    }

    /// Validate a profile's directory, executable, and top-level `.rpf` archives on launch.
    pub fn validate(&self, profile: &GameProfile) -> ProfileValidation {
        if !profile.game_dir.exists() || !profile.game_dir.is_dir() {
            return ProfileValidation {
                profile_id: profile.id.clone(),
                status: ProfileStatus::MovedOrMissing,
                message: format!(
                    "Game directory not found (possibly moved or unmounted): {}",
                    profile.game_dir.display()
                ),
                rpf_count: 0,
                exe_found: false,
            };
        }

        let rpf_count = count_top_level_rpfs(&profile.game_dir);
        let exe_ok = profile
            .exe_path
            .as_ref()
            .is_some_and(|p| p.exists() && p.is_file())
            || profile
                .game_dir
                .join(&PlatformProfile::for_kind(profile.platform).executable_name)
                .exists();

        if rpf_count == 0 {
            return ProfileValidation {
                profile_id: profile.id.clone(),
                status: ProfileStatus::NoArchives,
                message: "Directory exists but contains no .rpf archives.".into(),
                rpf_count: 0,
                exe_found: exe_ok,
            };
        }
        if !exe_ok && profile.external_tables_path.is_none() {
            return ProfileValidation {
                profile_id: profile.id.clone(),
                status: ProfileStatus::MissingExecutable,
                message: "Archives found, but executable for runtime key scanning is missing (encrypted TOCs will be unreadable without external tables.bin/keys.bin).".into(),
                rpf_count,
                exe_found: false,
            };
        }
        ProfileValidation {
            profile_id: profile.id.clone(),
            status: ProfileStatus::Valid,
            message: format!("Valid installation ({rpf_count} top-level .rpf archive(s))"),
            rpf_count,
            exe_found: exe_ok,
        }
    }
}

/// Automatically scan standard paths & environment variable for GTA VI installations.
pub fn auto_detect_installations() -> Vec<DetectedInstallation> {
    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Ok(env_dir) = std::env::var("VICEVI_GAME_DIR") {
        candidates.push((PathBuf::from(env_dir), "env:VICEVI_GAME_DIR"));
    }

    if let Some(home) = directories::UserDirs::new().map(|u| u.home_dir().to_path_buf()) {
        candidates.push((home.join("Games/GTA6"), "home/Games"));
        candidates.push((home.join("Games/Grand Theft Auto VI"), "home/Games"));
        candidates.push((home.join(".local/share/victory/game"), "victory-compat"));
    }

    #[cfg(windows)]
    {
        for drive in ["C", "D", "E", "F", "G", "H"] {
            candidates.push((PathBuf::from(format!("{drive}:\\GTA6")), "drive-root"));
            candidates.push((
                PathBuf::from(format!("{drive}:\\Games\\Grand Theft Auto VI")),
                "drive-games",
            ));
            candidates.push((
                PathBuf::from(format!(
                    "{drive}:\\Program Files (x86)\\Steam\\steamapps\\common\\Grand Theft Auto VI"
                )),
                "steam",
            ));
        }
    }

    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (dir, source) in candidates {
        if !dir.is_dir() {
            continue;
        }
        let canon = dir.canonicalize().unwrap_or(dir);
        if !seen.insert(canon.clone()) {
            continue;
        }
        let rpf_count = count_top_level_rpfs(&canon);
        if rpf_count == 0 {
            continue;
        }
        let platform = infer_platform(&canon);
        let exe_name = PlatformProfile::for_kind(platform).executable_name;
        let exe = canon.join(&exe_name);
        found.push(DetectedInstallation {
            path: canon,
            platform,
            executable: exe.exists().then_some(exe),
            rpf_count,
            source: source.to_string(),
        });
    }
    found
}

/// Locate a user-supplied `bcpack-tables.bin` without bundling copyrighted tables.
/// Search order: explicit path -> `<game_dir>/bcpack-tables.bin` -> `<game_dir>/data/ttdb/bcpack-tables.bin`
/// -> OS app cache dir -> OS app-data root.
pub fn discover_bcpack_tables(game_dir: &Path, explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    let candidates = [
        Some(game_dir.join("bcpack-tables.bin")),
        Some(game_dir.join("data/ttdb/bcpack-tables.bin")),
        vicevi_crypto::default_cache_dir()
            .and_then(|d| d.parent().map(|p| p.join("bcpack-tables.bin"))),
        ProfileStore::default_root()
            .ok()
            .map(|r| r.join("bcpack-tables.bin")),
    ];
    candidates.into_iter().flatten().find(|p| p.is_file())
}

pub(crate) fn infer_platform(dir: &Path) -> PlatformKind {
    if dir.join("eboot.bin").exists() {
        PlatformKind::Ps5
    } else if dir.join("GTA6.exe").exists() {
        PlatformKind::PcFuture
    } else {
        PlatformKind::XboxSeries
    }
}

fn count_top_level_rpfs(dir: &Path) -> usize {
    walkdir::WalkDir::new(dir)
        .max_depth(3)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_type().is_file()
                && e.path()
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("rpf"))
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn profile_settings_persist_and_remove_with_data_preserves_game_dir() {
        let root = tempdir().unwrap();
        let game = tempdir().unwrap();
        let mut store = ProfileStore::load_from(root.path().to_path_buf()).unwrap();
        let prof = store
            .add_profile(
                "Retail".into(),
                game.path().to_path_buf(),
                Some(PlatformKind::XboxSeries),
            )
            .unwrap();
        assert_eq!(prof.max_nested_depth, 8);

        let tbl = game.path().join("tables.bin");
        let keys = game.path().join("keys.bin");
        let bcpack = game.path().join("bcpack-tables.bin");
        let updated = store
            .update_profile_settings(
                &prof.id,
                Some(Some(tbl.clone())),
                Some(Some(keys.clone())),
                Some(Some(bcpack.clone())),
                Some(99),
            )
            .unwrap();
        assert_eq!(updated.max_nested_depth, 16);
        assert_eq!(updated.external_tables_path, Some(tbl));
        assert_eq!(updated.external_keys_path, Some(keys));
        assert_eq!(updated.bcpack_tables_path, Some(bcpack));

        // Auto-discovery finds game_dir/data/ttdb/bcpack-tables.bin.
        let ttdb = game.path().join("data/ttdb");
        fs::create_dir_all(&ttdb).unwrap();
        let auto_bcpack = ttdb.join("bcpack-tables.bin");
        fs::write(&auto_bcpack, b"placeholder").unwrap();
        assert_eq!(discover_bcpack_tables(game.path(), None), Some(auto_bcpack));

        // Reload from disk to confirm atomic persistence.
        let mut reloaded = ProfileStore::load_from(root.path().to_path_buf()).unwrap();
        let p2 = reloaded.find(&prof.id).unwrap();
        assert_eq!(p2.max_nested_depth, 16);

        let pdir = reloaded.profile_dir(&prof.id);
        fs::write(pdir.join("marker.txt"), b"cache").unwrap();
        assert!(reloaded.remove_profile_with_data(&prof.id, true).unwrap());
        assert!(!pdir.exists());
        assert!(game.path().exists(), "game_dir must never be deleted");
    }
}
