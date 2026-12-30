//! Clean-room cryptographic primitives, runtime key discovery, and platform profiles
//! for RPF9 archives. Zero copyrighted keys, cipher tables, or game data are bundled.

pub mod cipher;
pub mod exe_scanner;
pub mod external;
pub mod platform;
pub mod table_aes;

pub use cipher::{
    cbc_decrypt, cbc_encrypt, ctr_stripes, stripe_ranges, verify_rsa2048_double_sha256, ByteRange,
    FileCipherParams,
};
pub use exe_scanner::{
    read_pe64_rdata, scan_pe64_key_material, scan_table_sets, DiscoveredKeyMaterial,
};
pub use external::{
    default_cache_dir, load_cached_key_material, load_external_tables_and_keys,
    save_cached_key_material, CACHE_SCHEMA_VERSION, KEYS_BIN_SIZE, TABLES_BIN_SIZE,
};
pub use platform::{PlatformKind, PlatformProfile, TilingKind, XBOX_SERIES_EXT_LOW};
pub use table_aes::{
    KeyBlob, TableSet, KEY_BLOB_SIZE, KEY_MAGIC_DECRYPT, KEY_MAGIC_ENCRYPT, TABLE_SET_SIZE,
};

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid key blob: {0}")]
    InvalidKeyBlob(String),
    #[error("invalid table set: {0}")]
    InvalidTableSet(String),
    #[error("missing key id 0x{key_id:08X} (flags 0x{flags:02X}, decrypt={decrypt})")]
    MissingKey {
        key_id: u32,
        flags: u8,
        decrypt: bool,
    },
    #[error("missing RSA-2048 public key id {0}")]
    MissingRsaKey(u32),
    #[error("invalid RSA public key: {0}")]
    InvalidRsaKey(String),
    #[error("invalid ciphertext length {0}: must be a multiple of 16 bytes")]
    UnalignedCiphertext(usize),
    #[error("key material not available: {0}")]
    Unavailable(String),
    #[error("PE64 scan error: {0}")]
    PeScan(String),
    #[error("external key file error: {0}")]
    ExternalFile(String),
}

pub type CryptoResult<T> = Result<T, CryptoError>;

/// Well-known TOC key descriptor (from public RPF9 format spec).
pub const TOC_KEY_DEFAULT: u32 = 0x1000_0001;
pub const TOC_KEY_ALT: u32 = 0x0000_0001;

/// Key lookup key packed as `(key_id << 32) | (flags << 24)`.
#[inline]
pub const fn pack_key_ref(key_id: u32, flags: u8) -> u64 {
    ((key_id as u64) << 32) | ((flags as u64) << 24)
}

/// Abstract provider supplying RPF9 table-form AES-256 keys, IVs, and RSA-2048 public keys.
/// Clean-room implementations discover key material at runtime from the user's own executable
/// or external `tables.bin`/`keys.bin`; synthetic tests provide freshly generated keys.
pub trait KeyProvider: Send + Sync {
    fn provider_name(&self) -> &str;
    fn decrypt_tables(&self) -> CryptoResult<&TableSet>;
    fn encrypt_tables(&self) -> CryptoResult<&TableSet>;
    fn decrypt_key(&self, key_id: u32) -> CryptoResult<&KeyBlob>;
    fn encrypt_key(&self, key_id: u32) -> CryptoResult<&KeyBlob>;
    fn toc_iv(&self, descriptor: u8) -> CryptoResult<[u8; 16]>;
    fn rsa_public_key_der(&self, key_id: u32) -> CryptoResult<&[u8]>;
    fn has_decrypt_support(&self) -> bool {
        self.decrypt_tables().is_ok()
    }

    /// Resolve decrypt `TableSet` and fixed TOC IV for `descriptor` given the first encrypted
    /// Section A block `c0` and `chunk_dir_count`. Retail PE64 providers settle these on demand.
    fn resolve_toc_decrypt(
        &self,
        descriptor: u8,
        _key_id: u32,
        _c0: &[u8; 16],
        _chunk_dir_count: u16,
    ) -> CryptoResult<(&TableSet, [u8; 16])> {
        Ok((self.decrypt_tables()?, self.toc_iv(descriptor)?))
    }

    /// Resolve encrypt `TableSet` (used for striped AES-256-CTR entries) by testing candidates
    /// against `validate`, falling back to offset `+0xA000` heuristic when available.
    fn resolve_encrypt_tables(
        &self,
        _validate: &dyn Fn(&TableSet) -> bool,
    ) -> CryptoResult<&TableSet> {
        self.encrypt_tables()
    }

    // Zero-key-leak diagnostic accessors (counts and key IDs only, never raw key bytes).
    fn decrypt_key_ids(&self) -> Vec<u32> {
        Vec::new()
    }
    fn encrypt_key_ids(&self) -> Vec<u32> {
        Vec::new()
    }
    fn rsa_key_ids(&self) -> Vec<u32> {
        Vec::new()
    }
    fn resolved_toc_descriptors(&self) -> Vec<u8> {
        Vec::new()
    }
    fn candidate_table_set_count(&self) -> usize {
        0
    }
    fn is_decrypt_tables_settled(&self) -> bool {
        self.decrypt_tables().is_ok()
    }
    fn is_encrypt_tables_settled(&self) -> bool {
        self.encrypt_tables().is_ok()
    }
}

/// Provider that refuses all crypto operations (useful for browsing unencrypted archives).
#[derive(Debug, Default)]
pub struct NoKeyProvider;

impl KeyProvider for NoKeyProvider {
    fn provider_name(&self) -> &str {
        "none"
    }
    fn decrypt_tables(&self) -> CryptoResult<&TableSet> {
        Err(CryptoError::Unavailable(
            "no key provider configured; supply game executable or external tables.bin/keys.bin"
                .into(),
        ))
    }
    fn encrypt_tables(&self) -> CryptoResult<&TableSet> {
        self.decrypt_tables()
    }
    fn decrypt_key(&self, key_id: u32) -> CryptoResult<&KeyBlob> {
        Err(CryptoError::MissingKey {
            key_id,
            flags: 0,
            decrypt: true,
        })
    }
    fn encrypt_key(&self, key_id: u32) -> CryptoResult<&KeyBlob> {
        Err(CryptoError::MissingKey {
            key_id,
            flags: 0,
            decrypt: false,
        })
    }
    fn toc_iv(&self, _descriptor: u8) -> CryptoResult<[u8; 16]> {
        Err(CryptoError::Unavailable(
            "no TOC IV without key provider".into(),
        ))
    }
    fn rsa_public_key_der(&self, key_id: u32) -> CryptoResult<&[u8]> {
        Err(CryptoError::MissingRsaKey(key_id))
    }
}

/// In-memory key bundle populated by runtime exe scanning, external files, or synthetic tests.
#[derive(Debug)]
pub struct MemoryKeyProvider {
    name: String,
    decrypt_tables: OnceLock<TableSet>,
    encrypt_tables: OnceLock<TableSet>,
    dec_table_rdata_off: OnceLock<usize>,
    decrypt_keys: HashMap<u32, KeyBlob>,
    encrypt_keys: HashMap<u32, KeyBlob>,
    toc_ivs: RwLock<HashMap<u8, [u8; 16]>>,
    rsa_pub_keys_der: HashMap<u32, Vec<u8>>,
    candidates: Vec<(usize, TableSet)>,
    rdata: RwLock<Option<Vec<u8>>>,
    exe_sha256: String,
    exe_path: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
}

impl Clone for MemoryKeyProvider {
    fn clone(&self) -> Self {
        let dec = OnceLock::new();
        if let Some(t) = self.decrypt_tables.get() {
            let _ = dec.set(t.clone());
        }
        let enc = OnceLock::new();
        if let Some(t) = self.encrypt_tables.get() {
            let _ = enc.set(t.clone());
        }
        let dec_off = OnceLock::new();
        if let Some(&o) = self.dec_table_rdata_off.get() {
            let _ = dec_off.set(o);
        }
        let toc_ivs = self
            .toc_ivs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let rdata = self.rdata.read().unwrap_or_else(|e| e.into_inner()).clone();
        Self {
            name: self.name.clone(),
            decrypt_tables: dec,
            encrypt_tables: enc,
            dec_table_rdata_off: dec_off,
            decrypt_keys: self.decrypt_keys.clone(),
            encrypt_keys: self.encrypt_keys.clone(),
            toc_ivs: RwLock::new(toc_ivs),
            rsa_pub_keys_der: self.rsa_pub_keys_der.clone(),
            candidates: self.candidates.clone(),
            rdata: RwLock::new(rdata),
            exe_sha256: self.exe_sha256.clone(),
            exe_path: self.exe_path.clone(),
            cache_dir: self.cache_dir.clone(),
        }
    }
}

fn is_plausible_sec_a_block0(p: &[u8; 16], chunk_dir_count: u16) -> bool {
    let id0 = u16::from_le_bytes([p[0], p[1]]);
    if !(1..=32).contains(&id0) || p[2..8] != [0; 6] {
        return false;
    }
    if chunk_dir_count >= 2 {
        let id1 = u16::from_le_bytes([p[8], p[9]]);
        let off1 = u32::from_le_bytes([p[12], p[13], p[14], p[15]]);
        (1..=32).contains(&id1)
            && p[10..12] == [0, 0]
            && off1 > 0
            && off1 < 0x1000
            && off1.is_multiple_of(8)
    } else if id0 == 1 {
        u16::from_le_bytes([p[12], p[13]]) == 0x0010
    } else {
        true
    }
}

impl MemoryKeyProvider {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            decrypt_tables: OnceLock::new(),
            encrypt_tables: OnceLock::new(),
            dec_table_rdata_off: OnceLock::new(),
            decrypt_keys: HashMap::new(),
            encrypt_keys: HashMap::new(),
            toc_ivs: RwLock::new(HashMap::new()),
            rsa_pub_keys_der: HashMap::new(),
            candidates: Vec::new(),
            rdata: RwLock::new(None),
            exe_sha256: String::new(),
            exe_path: None,
            cache_dir: None,
        }
    }

    pub fn with_decrypt_tables(self, tables: TableSet) -> Self {
        let _ = self.decrypt_tables.set(tables);
        self
    }

    pub fn with_encrypt_tables(self, tables: TableSet) -> Self {
        let _ = self.encrypt_tables.set(tables);
        self
    }

    pub fn with_cache_persistence(
        mut self,
        cache_dir: Option<PathBuf>,
        exe_path: Option<PathBuf>,
    ) -> Self {
        self.cache_dir = cache_dir;
        self.exe_path = exe_path;
        self
    }

    pub fn with_candidates(mut self, candidates: Vec<(usize, TableSet)>) -> Self {
        self.candidates = candidates;
        self
    }

    pub fn insert_decrypt_key(&mut self, key_id: u32, blob: KeyBlob) {
        self.decrypt_keys.insert(key_id, blob);
    }

    pub fn insert_encrypt_key(&mut self, key_id: u32, blob: KeyBlob) {
        self.encrypt_keys.insert(key_id, blob);
    }

    /// Convenience helper for tests: insert both decrypt and encrypt blobs built from a raw AES-256 key.
    pub fn insert_standard_aes256_key(&mut self, key_id: u32, key: &[u8; 32]) {
        if self.decrypt_tables.get().is_none() {
            let _ = self.decrypt_tables.set(TableSet::standard_decrypt());
        }
        if self.encrypt_tables.get().is_none() {
            let _ = self.encrypt_tables.set(TableSet::standard_encrypt());
        }
        self.decrypt_keys
            .insert(key_id, KeyBlob::from_standard_aes256_decrypt(key));
        self.encrypt_keys
            .insert(key_id, KeyBlob::from_standard_aes256_encrypt(key));
    }

    pub fn insert_toc_iv(&mut self, descriptor: u8, iv: [u8; 16]) {
        if let Ok(mut ivs) = self.toc_ivs.write() {
            ivs.insert(descriptor, iv);
        }
    }

    pub fn insert_rsa_public_key_der(&mut self, key_id: u32, der: Vec<u8>) {
        self.rsa_pub_keys_der.insert(key_id, der);
    }

    pub fn from_discovered(name: impl Into<String>, mat: DiscoveredKeyMaterial) -> Self {
        let dec = OnceLock::new();
        if let Some(t) = mat.decrypt_tables {
            let _ = dec.set(t);
        }
        let enc = OnceLock::new();
        if let Some(t) = mat.encrypt_tables {
            let _ = enc.set(t);
        }
        Self {
            name: name.into(),
            decrypt_tables: dec,
            encrypt_tables: enc,
            dec_table_rdata_off: OnceLock::new(),
            decrypt_keys: mat.decrypt_keys,
            encrypt_keys: mat.encrypt_keys,
            toc_ivs: RwLock::new(mat.toc_ivs),
            rsa_pub_keys_der: mat.rsa_public_keys_der,
            candidates: mat.candidate_table_sets,
            rdata: RwLock::new(mat.rdata_bytes),
            exe_sha256: mat.exe_sha256,
            exe_path: None,
            cache_dir: None,
        }
    }

    pub fn into_arc(self) -> Arc<dyn KeyProvider> {
        Arc::new(self)
    }

    pub fn key_count(&self) -> usize {
        self.decrypt_keys.len() + self.encrypt_keys.len()
    }

    fn persist_cache(&self) {
        let Some(ref cdir) = self.cache_dir else {
            return;
        };
        if self.exe_sha256.is_empty() || self.decrypt_tables.get().is_none() {
            return;
        }
        let ivs = self
            .toc_ivs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mat = DiscoveredKeyMaterial {
            exe_sha256: self.exe_sha256.clone(),
            image_base: 0,
            decrypt_tables: self.decrypt_tables.get().cloned(),
            encrypt_tables: self.encrypt_tables.get().cloned(),
            decrypt_keys: self.decrypt_keys.clone(),
            encrypt_keys: self.encrypt_keys.clone(),
            toc_ivs: ivs,
            rsa_public_keys_der: self.rsa_pub_keys_der.clone(),
            candidate_table_sets: Vec::new(),
            rdata_bytes: None,
        };
        let _ = save_cached_key_material(cdir, &mat);
    }

    fn ensure_rdata(&self) -> CryptoResult<Vec<u8>> {
        if let Some(bytes) = self
            .rdata
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            return Ok(bytes.clone());
        }
        let Some(ref path) = self.exe_path else {
            return Err(CryptoError::Unavailable(
                "executable .rdata not available for TOC IV discovery".into(),
            ));
        };
        let loaded = read_pe64_rdata(path)?;
        if let Ok(mut guard) = self.rdata.write() {
            *guard = Some(loaded.clone());
        }
        Ok(loaded)
    }

    fn fallback_encrypt_table(&self) -> Option<&TableSet> {
        let dec_off = self.dec_table_rdata_off.get().copied();
        if let Some(doff) = dec_off {
            if let Some((_, ts)) = self.candidates.iter().find(|(o, _)| *o == doff + 0xA000) {
                return Some(ts);
            }
            if let Some((_, ts)) = self.candidates.iter().find(|(o, _)| *o != doff) {
                return Some(ts);
            }
        }
        if self.candidates.len() == 2 {
            return Some(&self.candidates[1].1);
        }
        None
    }
}

impl KeyProvider for MemoryKeyProvider {
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn decrypt_tables(&self) -> CryptoResult<&TableSet> {
        self.decrypt_tables
            .get()
            .ok_or_else(|| CryptoError::Unavailable("decrypt table set not loaded".into()))
    }

    fn encrypt_tables(&self) -> CryptoResult<&TableSet> {
        if let Some(t) = self.encrypt_tables.get() {
            return Ok(t);
        }
        if let Some(t) = self.fallback_encrypt_table() {
            return Ok(t);
        }
        Err(CryptoError::Unavailable(
            "encrypt table set not loaded".into(),
        ))
    }

    fn decrypt_key(&self, key_id: u32) -> CryptoResult<&KeyBlob> {
        self.decrypt_keys
            .get(&key_id)
            .ok_or(CryptoError::MissingKey {
                key_id,
                flags: 0,
                decrypt: true,
            })
    }

    fn encrypt_key(&self, key_id: u32) -> CryptoResult<&KeyBlob> {
        self.encrypt_keys
            .get(&key_id)
            .ok_or(CryptoError::MissingKey {
                key_id,
                flags: 0,
                decrypt: false,
            })
    }

    fn toc_iv(&self, descriptor: u8) -> CryptoResult<[u8; 16]> {
        self.toc_ivs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&descriptor)
            .copied()
            .ok_or_else(|| {
                CryptoError::Unavailable(format!("TOC IV missing for descriptor {descriptor}"))
            })
    }

    fn rsa_public_key_der(&self, key_id: u32) -> CryptoResult<&[u8]> {
        self.rsa_pub_keys_der
            .get(&key_id)
            .map(Vec::as_slice)
            .ok_or(CryptoError::MissingRsaKey(key_id))
    }

    fn has_decrypt_support(&self) -> bool {
        self.decrypt_tables.get().is_some()
            || (!self.candidates.is_empty() && !self.decrypt_keys.is_empty())
    }

    fn resolve_toc_decrypt(
        &self,
        descriptor: u8,
        key_id: u32,
        c0: &[u8; 16],
        chunk_dir_count: u16,
    ) -> CryptoResult<(&TableSet, [u8; 16])> {
        // Fast path: decrypt table and IV for this descriptor are already known.
        if let Some(t) = self.decrypt_tables.get() {
            let cached_iv = self
                .toc_ivs
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get(&descriptor)
                .copied();
            if let Some(iv) = cached_iv {
                return Ok((t, iv));
            }
        }

        let key = self.decrypt_key(key_id)?;
        let rdata = self.ensure_rdata()?;
        if rdata.len() < 16 {
            return Err(CryptoError::Unavailable(
                "executable .rdata too small to scan for TOC IV".into(),
            ));
        }

        let settled_only = self.decrypt_tables.get().is_some();
        let scan_len = if settled_only {
            1
        } else {
            self.candidates.len()
        };
        if scan_len == 0 {
            return Err(CryptoError::Unavailable(format!(
                "no decrypt table set or candidates available for TOC descriptor {descriptor}"
            )));
        }

        for idx in 0..scan_len {
            let (cand_off, ts) = if settled_only {
                (None, self.decrypt_tables.get().unwrap())
            } else {
                (Some(self.candidates[idx].0), &self.candidates[idx].1)
            };
            let d = key.decrypt_block(ts, *c0);
            for off in (0..=rdata.len() - 16).step_by(16) {
                let mut iv = [0u8; 16];
                iv.copy_from_slice(&rdata[off..off + 16]);
                let mut p = [0u8; 16];
                for i in 0..16 {
                    p[i] = d[i] ^ iv[i];
                }
                if is_plausible_sec_a_block0(&p, chunk_dir_count) {
                    if let Some(co) = cand_off {
                        let _ = self.decrypt_tables.set(ts.clone());
                        let _ = self.dec_table_rdata_off.set(co);
                    }
                    if let Ok(mut ivs) = self.toc_ivs.write() {
                        ivs.insert(descriptor, iv);
                    }
                    self.persist_cache();
                    return Ok((self.decrypt_tables.get().unwrap(), iv));
                }
            }
        }

        Err(CryptoError::Unavailable(format!(
            "TOC IV not found in executable .rdata for descriptor {descriptor}"
        )))
    }

    fn resolve_encrypt_tables(
        &self,
        validate: &dyn Fn(&TableSet) -> bool,
    ) -> CryptoResult<&TableSet> {
        if let Some(t) = self.encrypt_tables.get() {
            return Ok(t);
        }
        let dec_off = self.dec_table_rdata_off.get().copied();
        let mut order: Vec<usize> = Vec::with_capacity(self.candidates.len());
        if let Some(doff) = dec_off {
            if let Some(pos) = self
                .candidates
                .iter()
                .position(|(o, _)| *o == doff + 0xA000)
            {
                order.push(pos);
            }
            for (i, (o, _)) in self.candidates.iter().enumerate() {
                if *o != doff && !order.contains(&i) {
                    order.push(i);
                }
            }
            for (i, (o, _)) in self.candidates.iter().enumerate() {
                if *o == doff && !order.contains(&i) {
                    order.push(i);
                }
            }
        } else {
            order.extend(0..self.candidates.len());
        }

        for idx in order {
            let ts = &self.candidates[idx].1;
            if validate(ts) {
                let _ = self.encrypt_tables.set(ts.clone());
                self.persist_cache();
                return Ok(self.encrypt_tables.get().unwrap());
            }
        }

        // Unvalidated fallback (e.g., RawFile entry without zlib magic); do not lock OnceLock.
        if let Some(t) = self.fallback_encrypt_table() {
            return Ok(t);
        }
        Err(CryptoError::Unavailable(
            "encrypt table set not settled and no fallback candidate available".into(),
        ))
    }

    fn decrypt_key_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.decrypt_keys.keys().copied().collect();
        ids.sort();
        ids
    }

    fn encrypt_key_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.encrypt_keys.keys().copied().collect();
        ids.sort();
        ids
    }

    fn rsa_key_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.rsa_pub_keys_der.keys().copied().collect();
        ids.sort();
        ids
    }

    fn resolved_toc_descriptors(&self) -> Vec<u8> {
        let mut descs: Vec<u8> = self
            .toc_ivs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .copied()
            .collect();
        descs.sort();
        descs
    }

    fn candidate_table_set_count(&self) -> usize {
        self.candidates.len()
    }

    fn is_decrypt_tables_settled(&self) -> bool {
        self.decrypt_tables.get().is_some()
    }

    fn is_encrypt_tables_settled(&self) -> bool {
        self.encrypt_tables.get().is_some()
    }
}
