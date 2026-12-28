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
pub use exe_scanner::{scan_pe64_key_material, DiscoveredKeyMaterial};
pub use external::{
    default_cache_dir, load_cached_key_material, load_external_tables_and_keys,
    save_cached_key_material, KEYS_BIN_SIZE, TABLES_BIN_SIZE,
};
pub use platform::{PlatformKind, PlatformProfile, TilingKind, XBOX_SERIES_EXT_LOW};
pub use table_aes::{
    KeyBlob, TableSet, KEY_BLOB_SIZE, KEY_MAGIC_DECRYPT, KEY_MAGIC_ENCRYPT, TABLE_SET_SIZE,
};

use std::collections::HashMap;
use std::sync::Arc;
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
#[derive(Clone, Debug)]
pub struct MemoryKeyProvider {
    name: String,
    decrypt_tables: Option<TableSet>,
    encrypt_tables: Option<TableSet>,
    decrypt_keys: HashMap<u32, KeyBlob>,
    encrypt_keys: HashMap<u32, KeyBlob>,
    toc_ivs: HashMap<u8, [u8; 16]>,
    rsa_pub_keys_der: HashMap<u32, Vec<u8>>,
}

impl MemoryKeyProvider {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            decrypt_tables: None,
            encrypt_tables: None,
            decrypt_keys: HashMap::new(),
            encrypt_keys: HashMap::new(),
            toc_ivs: HashMap::new(),
            rsa_pub_keys_der: HashMap::new(),
        }
    }

    pub fn with_decrypt_tables(mut self, tables: TableSet) -> Self {
        self.decrypt_tables = Some(tables);
        self
    }

    pub fn with_encrypt_tables(mut self, tables: TableSet) -> Self {
        self.encrypt_tables = Some(tables);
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
        if self.decrypt_tables.is_none() {
            self.decrypt_tables = Some(TableSet::standard_decrypt());
        }
        if self.encrypt_tables.is_none() {
            self.encrypt_tables = Some(TableSet::standard_encrypt());
        }
        self.decrypt_keys
            .insert(key_id, KeyBlob::from_standard_aes256_decrypt(key));
        self.encrypt_keys
            .insert(key_id, KeyBlob::from_standard_aes256_encrypt(key));
    }

    pub fn insert_toc_iv(&mut self, descriptor: u8, iv: [u8; 16]) {
        self.toc_ivs.insert(descriptor, iv);
    }

    pub fn insert_rsa_public_key_der(&mut self, key_id: u32, der: Vec<u8>) {
        self.rsa_pub_keys_der.insert(key_id, der);
    }

    pub fn from_discovered(name: impl Into<String>, mat: DiscoveredKeyMaterial) -> Self {
        Self {
            name: name.into(),
            decrypt_tables: mat.decrypt_tables,
            encrypt_tables: mat.encrypt_tables,
            decrypt_keys: mat.decrypt_keys,
            encrypt_keys: mat.encrypt_keys,
            toc_ivs: mat.toc_ivs,
            rsa_pub_keys_der: mat.rsa_public_keys_der,
        }
    }

    pub fn into_arc(self) -> Arc<dyn KeyProvider> {
        Arc::new(self)
    }

    pub fn key_count(&self) -> usize {
        self.decrypt_keys.len() + self.encrypt_keys.len()
    }
}

impl KeyProvider for MemoryKeyProvider {
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn decrypt_tables(&self) -> CryptoResult<&TableSet> {
        self.decrypt_tables
            .as_ref()
            .ok_or_else(|| CryptoError::Unavailable("decrypt table set not loaded".into()))
    }

    fn encrypt_tables(&self) -> CryptoResult<&TableSet> {
        self.encrypt_tables
            .as_ref()
            .ok_or_else(|| CryptoError::Unavailable("encrypt table set not loaded".into()))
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
        self.toc_ivs.get(&descriptor).copied().ok_or_else(|| {
            CryptoError::Unavailable(format!("TOC IV missing for descriptor {descriptor}"))
        })
    }

    fn rsa_public_key_der(&self, key_id: u32) -> CryptoResult<&[u8]> {
        self.rsa_pub_keys_der
            .get(&key_id)
            .map(Vec::as_slice)
            .ok_or(CryptoError::MissingRsaKey(key_id))
    }
}
