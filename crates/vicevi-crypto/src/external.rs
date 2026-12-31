//! Loader for `forge9`-compatible external `tables.bin` / `keys.bin` files
//! and local app-data caching keyed by executable SHA-256.

use crate::exe_scanner::DiscoveredKeyMaterial;
use crate::table_aes::{KeyBlob, TableSet, KEY_BLOB_SIZE, TABLE_SET_SIZE};
use crate::{CryptoError, CryptoResult, MemoryKeyProvider, TOC_KEY_DEFAULT};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Expected size of `forge9`-compatible `tables.bin` (16x256 S-boxes + 16x1024 T-tables).
pub const TABLES_BIN_SIZE: usize = TABLE_SET_SIZE; // 20,480 bytes
/// Expected size of `forge9`-compatible `keys.bin` (22 expanded key schedules x 4,340 bytes).
pub const KEYS_BIN_SIZE: usize = 22 * KEY_BLOB_SIZE; // 95,480 bytes
/// Cache schema version; bumped whenever table/cipher decoding format changes.
pub const CACHE_SCHEMA_VERSION: u32 = 2;

/// OS user app-data cache directory for extracted key material (never stored in repo).
pub fn default_cache_dir() -> Option<PathBuf> {
    ProjectDirs::from("io", "vicevi", "ViceVI").map(|p| p.cache_dir().join("keys"))
}

/// Load external `tables.bin` (20,480 B) and `keys.bin` (95,480 B, or multiple of 4,340 B).
/// Optional `key_ids` maps schedule index -> key_id; otherwise index 0 maps to `TOC_KEY_DEFAULT`
/// and subsequent entries map to `index as u32`.
/// If sibling `enc_tables.bin` or `toc_ivs.json` exist beside `tables_path`, they are loaded too.
pub fn load_external_tables_and_keys(
    tables_path: &Path,
    keys_path: &Path,
    key_ids: Option<&[u32]>,
) -> CryptoResult<MemoryKeyProvider> {
    let tables_bytes = fs::read(tables_path)?;
    if tables_bytes.len() != TABLES_BIN_SIZE {
        return Err(CryptoError::ExternalFile(format!(
            "tables.bin must be {TABLES_BIN_SIZE} bytes, got {}",
            tables_bytes.len()
        )));
    }
    let tables = TableSet::from_bytes(&tables_bytes)?;

    let keys_bytes = fs::read(keys_path)?;
    if keys_bytes.is_empty() || !keys_bytes.len().is_multiple_of(KEY_BLOB_SIZE) {
        return Err(CryptoError::ExternalFile(format!(
            "keys.bin size ({}) must be a non-zero multiple of {KEY_BLOB_SIZE} (expected {KEYS_BIN_SIZE} for 22 schedules)",
            keys_bytes.len()
        )));
    }

    let count = keys_bytes.len() / KEY_BLOB_SIZE;
    let mut provider = MemoryKeyProvider::new("external-tables-keys").with_decrypt_tables(tables);
    if let Some(parent) = tables_path.parent() {
        let enc_path = parent.join("enc_tables.bin");
        if enc_path.is_file() {
            if let Ok(enc_bytes) = fs::read(&enc_path) {
                if enc_bytes.len() == TABLES_BIN_SIZE {
                    if let Ok(enc_tables) = TableSet::from_bytes(&enc_bytes) {
                        provider = provider.with_encrypt_tables(enc_tables);
                    }
                }
            }
        }
        let ivs_path = parent.join("toc_ivs.json");
        if ivs_path.is_file() {
            if let Ok(raw) = fs::read(&ivs_path) {
                if let Ok(map) = serde_json::from_slice::<HashMap<String, String>>(&raw) {
                    for (k, v) in map {
                        if let (Ok(desc), Ok(bytes)) = (k.parse::<u8>(), hex::decode(v)) {
                            if bytes.len() == 16 {
                                let mut iv = [0u8; 16];
                                iv.copy_from_slice(&bytes);
                                provider.insert_toc_iv(desc, iv);
                            }
                        }
                    }
                }
            }
        }
    }
    for i in 0..count {
        let off = i * KEY_BLOB_SIZE;
        let blob = KeyBlob::from_bytes(&keys_bytes[off..off + KEY_BLOB_SIZE])?;
        let id = key_ids
            .and_then(|ids| ids.get(i).copied())
            .unwrap_or(if i == 0 { TOC_KEY_DEFAULT } else { i as u32 });
        if blob.is_decrypt() {
            provider.insert_decrypt_key(id, blob);
        } else {
            provider.insert_encrypt_key(id, blob);
        }
    }
    Ok(provider)
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedKeyManifest {
    #[serde(default)]
    schema_version: u32,
    exe_sha256: String,
    has_decrypt_tables: bool,
    has_encrypt_tables: bool,
    toc_ivs: HashMap<String, String>,
    decrypt_key_ids: Vec<u32>,
    encrypt_key_ids: Vec<u32>,
    rsa_key_ids: Vec<u32>,
}

/// Save discovered key material to a local cache directory keyed by executable SHA-256.
pub fn save_cached_key_material(
    cache_dir: &Path,
    mat: &DiscoveredKeyMaterial,
) -> CryptoResult<PathBuf> {
    let dir = cache_dir.join(&mat.exe_sha256);
    fs::create_dir_all(&dir)?;

    if let Some(ref t) = mat.decrypt_tables {
        fs::write(dir.join("dec_tables.bin"), t.to_bytes())?;
    }
    if let Some(ref t) = mat.encrypt_tables {
        fs::write(dir.join("enc_tables.bin"), t.to_bytes())?;
    }
    let mut dec_ids: Vec<u32> = mat.decrypt_keys.keys().copied().collect();
    dec_ids.sort();
    for id in &dec_ids {
        fs::write(
            dir.join(format!("dec_{id:08x}.bin")),
            mat.decrypt_keys[id].to_bytes(),
        )?;
    }
    let mut enc_ids: Vec<u32> = mat.encrypt_keys.keys().copied().collect();
    enc_ids.sort();
    for id in &enc_ids {
        fs::write(
            dir.join(format!("enc_{id:08x}.bin")),
            mat.encrypt_keys[id].to_bytes(),
        )?;
    }
    let mut rsa_ids: Vec<u32> = mat.rsa_public_keys_der.keys().copied().collect();
    rsa_ids.sort();
    for id in &rsa_ids {
        fs::write(
            dir.join(format!("rsa_{id:08x}.der")),
            &mat.rsa_public_keys_der[id],
        )?;
    }

    let manifest = CachedKeyManifest {
        schema_version: CACHE_SCHEMA_VERSION,
        exe_sha256: mat.exe_sha256.clone(),
        has_decrypt_tables: mat.decrypt_tables.is_some(),
        has_encrypt_tables: mat.encrypt_tables.is_some(),
        toc_ivs: mat
            .toc_ivs
            .iter()
            .map(|(k, v)| (k.to_string(), hex::encode(v)))
            .collect(),
        decrypt_key_ids: dec_ids,
        encrypt_key_ids: enc_ids,
        rsa_key_ids: rsa_ids,
    };
    let manifest_path = dir.join("manifest.json");
    fs::write(&manifest_path, serde_json::to_vec_pretty(&manifest)?)?;
    Ok(dir)
}

/// Load cached key material previously extracted for `exe_sha256`.
/// Returns `Ok(None)` if absent, outdated (`schema_version != CACHE_SCHEMA_VERSION`),
/// or lacking settled decrypt tables.
pub fn load_cached_key_material(
    cache_dir: &Path,
    exe_sha256: &str,
) -> CryptoResult<Option<DiscoveredKeyMaterial>> {
    let dir = cache_dir.join(exe_sha256);
    let manifest_path = dir.join("manifest.json");
    if !manifest_path.exists() {
        return Ok(None);
    }
    let manifest: CachedKeyManifest = serde_json::from_slice(&fs::read(manifest_path)?)?;
    if manifest.schema_version != CACHE_SCHEMA_VERSION || !manifest.has_decrypt_tables {
        return Ok(None);
    }
    let decrypt_tables = Some(TableSet::from_bytes(&fs::read(
        dir.join("dec_tables.bin"),
    )?)?);
    let encrypt_tables = if manifest.has_encrypt_tables {
        Some(TableSet::from_bytes(&fs::read(
            dir.join("enc_tables.bin"),
        )?)?)
    } else {
        None
    };
    let mut decrypt_keys = HashMap::new();
    for id in manifest.decrypt_key_ids {
        decrypt_keys.insert(
            id,
            KeyBlob::from_bytes(&fs::read(dir.join(format!("dec_{id:08x}.bin")))?)?,
        );
    }
    let mut encrypt_keys = HashMap::new();
    for id in manifest.encrypt_key_ids {
        encrypt_keys.insert(
            id,
            KeyBlob::from_bytes(&fs::read(dir.join(format!("enc_{id:08x}.bin")))?)?,
        );
    }
    let mut rsa_public_keys_der = HashMap::new();
    for id in manifest.rsa_key_ids {
        rsa_public_keys_der.insert(id, fs::read(dir.join(format!("rsa_{id:08x}.der")))?);
    }
    let mut toc_ivs = HashMap::new();
    for (k, v) in manifest.toc_ivs {
        if let (Ok(desc), Ok(bytes)) = (k.parse::<u8>(), hex::decode(v)) {
            if bytes.len() == 16 {
                let mut iv = [0u8; 16];
                iv.copy_from_slice(&bytes);
                toc_ivs.insert(desc, iv);
            }
        }
    }
    Ok(Some(DiscoveredKeyMaterial {
        exe_sha256: manifest.exe_sha256,
        image_base: 0,
        decrypt_tables,
        encrypt_tables,
        decrypt_keys,
        encrypt_keys,
        toc_ivs,
        rsa_public_keys_der,
        candidate_table_sets: Vec::new(),
        rdata_bytes: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table_aes::TableSet;
    use crate::KeyProvider;

    #[test]
    fn cached_key_material_round_trip() {
        let unique = format!(
            "vicevi_crypto_cache_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        fs::create_dir_all(&dir).unwrap();

        let key = [0x5Au8; 32];
        let mut decrypt_keys = HashMap::new();
        decrypt_keys.insert(TOC_KEY_DEFAULT, KeyBlob::from_standard_aes256_decrypt(&key));
        let mut encrypt_keys = HashMap::new();
        encrypt_keys.insert(2, KeyBlob::from_standard_aes256_encrypt(&key));
        let mut toc_ivs = HashMap::new();
        toc_ivs.insert(4u8, [0x11u8; 16]);
        let mut rsa_public_keys_der = HashMap::new();
        rsa_public_keys_der.insert(1u32, vec![0x30, 0x82, 0x01, 0x22]);

        let mat = DiscoveredKeyMaterial {
            exe_sha256: "deadbeef".into(),
            image_base: 0x1400_0000,
            decrypt_tables: Some(TableSet::standard_decrypt()),
            encrypt_tables: Some(TableSet::standard_encrypt()),
            decrypt_keys,
            encrypt_keys,
            toc_ivs,
            rsa_public_keys_der,
            candidate_table_sets: Vec::new(),
            rdata_bytes: None,
        };

        assert!(load_cached_key_material(&dir, "deadbeef")
            .unwrap()
            .is_none());
        save_cached_key_material(&dir, &mat).unwrap();
        let loaded = load_cached_key_material(&dir, "deadbeef").unwrap().unwrap();
        assert_eq!(loaded.exe_sha256, "deadbeef");
        assert!(loaded.decrypt_tables.is_some());
        assert!(loaded.encrypt_tables.is_some());
        assert!(loaded.decrypt_keys.contains_key(&TOC_KEY_DEFAULT));
        assert!(loaded.encrypt_keys.contains_key(&2));
        assert_eq!(loaded.toc_ivs.get(&4), Some(&[0x11u8; 16]));
        assert_eq!(
            loaded.rsa_public_keys_der.get(&1).map(Vec::as_slice),
            Some(&[0x30, 0x82, 0x01, 0x22][..])
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_external_tables_and_keys_round_trip() {
        let unique = format!(
            "vicevi_crypto_ext_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        fs::create_dir_all(&dir).unwrap();

        let tables_path = dir.join("tables.bin");
        let keys_path = dir.join("keys.bin");
        fs::write(&tables_path, TableSet::standard_decrypt().to_bytes()).unwrap();
        let mut keys_buf = Vec::new();
        keys_buf
            .extend_from_slice(&KeyBlob::from_standard_aes256_decrypt(&[0x33u8; 32]).to_bytes());
        keys_buf
            .extend_from_slice(&KeyBlob::from_standard_aes256_encrypt(&[0x44u8; 32]).to_bytes());
        fs::write(&keys_path, &keys_buf).unwrap();

        let provider = load_external_tables_and_keys(&tables_path, &keys_path, None).unwrap();
        assert!(provider.decrypt_tables().is_ok());
        assert!(provider.decrypt_key(TOC_KEY_DEFAULT).is_ok());
        assert!(provider.encrypt_key(1).is_ok());

        // Reject wrong table size
        fs::write(&tables_path, b"too short").unwrap();
        assert!(load_external_tables_and_keys(&tables_path, &keys_path, None).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
