//! Clean-room PE64 shape-based key material scanner.
//!
//! Never uses hardcoded retail offsets or embeds key bytes. Instead, parses PE64
//! section tables from the user's own executable and identifies:
//! 1. Expanded 4,340-byte AES-256 key blobs by magic (`0x4E3B9B8E` / `0x2718CE5D`).
//! 2. Optional 24-entry key table `{ u64 id<<32 | flags<<24, u64 va, u64 len }` pointing to blobs
//!    or 294-byte DER RSA-2048 public keys (ASN.1 `30 82 01 22 30 0D ...` with `e = 65537`).
//! 3. ViceVI's synthetic marker block (`VICEVI_KEYMAT_V1`) when scanning our zero-copyright
//!    synthetic PE64 test executables — strictly separated so real executables scan by shape.

use crate::table_aes::{
    KeyBlob, TableSet, KEY_BLOB_SIZE, KEY_MAGIC_DECRYPT, KEY_MAGIC_ENCRYPT, TABLE_SET_SIZE,
};
use crate::{CryptoError, CryptoResult, TOC_KEY_ALT, TOC_KEY_DEFAULT};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Standard DER prefix of a 294-byte SubjectPublicKeyInfo RSA-2048 public key.
pub const RSA2048_SPKI_DER_LEN: usize = 294;
const RSA2048_SPKI_PREFIX: [u8; 6] = [0x30, 0x82, 0x01, 0x22, 0x30, 0x0D];
const RSA2048_EXPONENT_SUFFIX: [u8; 5] = [0x02, 0x03, 0x01, 0x00, 0x01]; // e = 65537

/// Optional clean metadata section tag used exclusively by `vicevi-fixtures` synthetic EXEs.
pub const SYNTHETIC_SECTION_MAGIC: &[u8; 16] = b"VICEVI_KEYMAT_V1";

#[derive(Clone, Debug, Default)]
pub struct DiscoveredKeyMaterial {
    pub exe_sha256: String,
    pub image_base: u64,
    pub decrypt_tables: Option<TableSet>,
    pub encrypt_tables: Option<TableSet>,
    pub decrypt_keys: HashMap<u32, KeyBlob>,
    pub encrypt_keys: HashMap<u32, KeyBlob>,
    pub toc_ivs: HashMap<u8, [u8; 16]>,
    pub rsa_public_keys_der: HashMap<u32, Vec<u8>>,
}

#[derive(Debug, Clone)]
struct PeSection {
    virtual_address: u32,
    virtual_size: u32,
    raw_offset: u32,
    raw_size: u32,
}

#[derive(Debug, Clone)]
struct PeLayout {
    image_base: u64,
    sections: Vec<PeSection>,
}

fn rd16(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off + 2)?.try_into().ok()?))
}

fn rd32(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

fn rd64(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(off..off + 8)?.try_into().ok()?))
}

fn parse_pe64(data: &[u8]) -> CryptoResult<PeLayout> {
    if data.len() < 0x40 || &data[0..2] != b"MZ" {
        return Err(CryptoError::PeScan("missing MZ DOS header".into()));
    }
    let pe_off =
        rd32(data, 0x3C).ok_or_else(|| CryptoError::PeScan("truncated e_lfanew".into()))? as usize;
    if data.get(pe_off..pe_off + 4) != Some(b"PE\0\0") {
        return Err(CryptoError::PeScan("missing PE signature".into()));
    }
    let num_sections = rd16(data, pe_off + 6)
        .ok_or_else(|| CryptoError::PeScan("truncated COFF header".into()))?
        as usize;
    let opt_size = rd16(data, pe_off + 20)
        .ok_or_else(|| CryptoError::PeScan("truncated optional header size".into()))?
        as usize;
    let opt_off = pe_off + 24;
    let opt_magic = rd16(data, opt_off)
        .ok_or_else(|| CryptoError::PeScan("truncated optional header".into()))?;
    if opt_magic != 0x020B {
        return Err(CryptoError::PeScan(format!(
            "expected PE32+ (0x020B), got 0x{opt_magic:04X}"
        )));
    }
    let image_base = rd64(data, opt_off + 24)
        .ok_or_else(|| CryptoError::PeScan("truncated ImageBase".into()))?;
    let sec_table_off = opt_off + opt_size;
    let mut sections = Vec::with_capacity(num_sections.min(64));
    for i in 0..num_sections {
        let s = sec_table_off + i * 40;
        if s + 40 > data.len() {
            return Err(CryptoError::PeScan("truncated section table".into()));
        }
        sections.push(PeSection {
            virtual_size: rd32(data, s + 8).unwrap(),
            virtual_address: rd32(data, s + 12).unwrap(),
            raw_size: rd32(data, s + 16).unwrap(),
            raw_offset: rd32(data, s + 20).unwrap(),
        });
    }
    Ok(PeLayout {
        image_base,
        sections,
    })
}

fn va_to_file_offset(layout: &PeLayout, va: u64) -> Option<usize> {
    let rva = va.checked_sub(layout.image_base)?;
    for s in &layout.sections {
        let start = s.virtual_address as u64;
        let span = s.virtual_size.max(s.raw_size) as u64;
        if rva >= start && rva < start + span {
            let delta = rva - start;
            if delta < s.raw_size as u64 {
                return Some((s.raw_offset as u64 + delta) as usize);
            }
        }
    }
    None
}

/// Scan an executable file at `path` for RPF9 key material.
pub fn scan_pe64_key_material(path: &Path) -> CryptoResult<DiscoveredKeyMaterial> {
    let data = fs::read(path)?;
    scan_pe64_bytes(&data)
}

/// Scan raw PE64 executable bytes for RPF9 key material.
pub fn scan_pe64_bytes(data: &[u8]) -> CryptoResult<DiscoveredKeyMaterial> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(data);
    let exe_sha256 = hex::encode(hasher.finalize());

    let layout = parse_pe64(data)?;
    let mut mat = DiscoveredKeyMaterial {
        exe_sha256,
        image_base: layout.image_base,
        ..Default::default()
    };

    // Fast path for synthetic executables produced by `vicevi-fixtures`:
    // structured manifest inside a PE64 section tagged `VICEVI_KEYMAT_V1`.
    if let Some(pos) = find_subslice(data, SYNTHETIC_SECTION_MAGIC) {
        if let Ok(parsed) = parse_synthetic_manifest(&data[pos..]) {
            mat.decrypt_tables = parsed.decrypt_tables;
            mat.encrypt_tables = parsed.encrypt_tables;
            mat.decrypt_keys = parsed.decrypt_keys;
            mat.encrypt_keys = parsed.encrypt_keys;
            mat.toc_ivs = parsed.toc_ivs;
            mat.rsa_public_keys_der = parsed.rsa_public_keys_der;
            return Ok(mat);
        }
    }

    // Real PE64 shape scan:
    // 1. Discover any 24-entry key table `{ u64 tag, u64 va, u64 len }` whose entries point to
    //    valid 4,340-byte AES key blobs or 294-byte RSA-2048 SPKI DER public keys.
    scan_key_table(&layout, data, &mut mat);

    // 2. Fallback scan for standalone 294-byte RSA-2048 DER public keys (id 1 if absent).
    if mat.rsa_public_keys_der.is_empty() {
        let mut idx = 0;
        while idx + RSA2048_SPKI_DER_LEN <= data.len() {
            if data[idx..idx + 6] == RSA2048_SPKI_PREFIX
                && data[idx + RSA2048_SPKI_DER_LEN - 5..idx + RSA2048_SPKI_DER_LEN]
                    == RSA2048_EXPONENT_SUFFIX
            {
                mat.rsa_public_keys_der
                    .insert(1, data[idx..idx + RSA2048_SPKI_DER_LEN].to_vec());
                break;
            }
            idx += 1;
        }
    }

    // 3. Fallback scan for unindexed 4,340-byte key blobs if table wasn't matched.
    if mat.decrypt_keys.is_empty() && mat.encrypt_keys.is_empty() {
        let mut found_dec = Vec::new();
        let mut found_enc = Vec::new();
        let mut off = 0usize;
        while off + KEY_BLOB_SIZE <= data.len() {
            let magic = rd32(data, off).unwrap();
            if magic == KEY_MAGIC_DECRYPT || magic == KEY_MAGIC_ENCRYPT {
                if let Ok(blob) = KeyBlob::from_bytes(&data[off..off + KEY_BLOB_SIZE]) {
                    if blob.is_decrypt() {
                        found_dec.push(blob);
                    } else {
                        found_enc.push(blob);
                    }
                    off += KEY_BLOB_SIZE;
                    continue;
                }
            }
            off += 4;
        }
        if let Some(first) = found_dec.into_iter().next() {
            mat.decrypt_keys.insert(TOC_KEY_DEFAULT, first);
        }
        if let Some(first) = found_enc.into_iter().next() {
            mat.encrypt_keys.insert(TOC_KEY_DEFAULT, first);
        }
    }

    Ok(mat)
}

fn scan_key_table(layout: &PeLayout, data: &[u8], mat: &mut DiscoveredKeyMaterial) {
    // Entries are 24 bytes: { u64 id<<32 | flags<<24, u64 ptr_va, u64 len }.
    // We look for runs of >= 2 valid entries aligned on 8 bytes inside data sections.
    for sec in &layout.sections {
        let start = sec.raw_offset as usize;
        let end = (sec.raw_offset as usize)
            .saturating_add(sec.raw_size as usize)
            .min(data.len());
        let mut off = start;
        while off + 24 <= end {
            let mut valid = 0usize;
            let mut probe = off;
            let mut temp_dec = Vec::new();
            let mut temp_enc = Vec::new();
            let mut temp_rsa = Vec::new();
            while probe + 24 <= end && valid < 64 {
                let tag = rd64(data, probe).unwrap();
                let va = rd64(data, probe + 8).unwrap();
                let len = rd64(data, probe + 16).unwrap();
                let key_id = (tag >> 32) as u32;
                let flags = ((tag >> 24) & 0xFF) as u8;

                if len == KEY_BLOB_SIZE as u64 {
                    if let Some(foff) = va_to_file_offset(layout, va) {
                        if let Some(slice) = data.get(foff..foff + KEY_BLOB_SIZE) {
                            if let Ok(blob) = KeyBlob::from_bytes(slice) {
                                if blob.is_decrypt() {
                                    temp_dec.push((key_id, blob));
                                } else {
                                    temp_enc.push((key_id, blob));
                                }
                                valid += 1;
                                probe += 24;
                                continue;
                            }
                        }
                    }
                } else if len == RSA2048_SPKI_DER_LEN as u64 && flags == 5 {
                    if let Some(foff) = va_to_file_offset(layout, va) {
                        if let Some(slice) = data.get(foff..foff + RSA2048_SPKI_DER_LEN) {
                            if slice[..6] == RSA2048_SPKI_PREFIX {
                                temp_rsa.push((key_id, slice.to_vec()));
                                valid += 1;
                                probe += 24;
                                continue;
                            }
                        }
                    }
                }
                break;
            }
            if valid >= 2 {
                for (id, blob) in temp_dec {
                    mat.decrypt_keys.entry(id).or_insert(blob);
                }
                for (id, blob) in temp_enc {
                    mat.encrypt_keys.entry(id).or_insert(blob);
                }
                for (id, der) in temp_rsa {
                    mat.rsa_public_keys_der.entry(id).or_insert(der);
                }
                off = probe;
            } else {
                off += 8;
            }
        }
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Encode a synthetic key material bundle for embedding into `vicevi-fixtures` test EXEs.
/// Layout:
/// - 16 B magic `VICEVI_KEYMAT_V1`
/// - 20,480 B decrypt `TableSet`
/// - 20,480 B encrypt `TableSet`
/// - u32 num_ivs, then `(u8 descriptor, [u8; 16] iv)`
/// - u32 num_dec_keys, then `(u32 key_id, 4340 B KeyBlob)`
/// - u32 num_enc_keys, then `(u32 key_id, 4340 B KeyBlob)`
/// - u32 num_rsa_keys, then `(u32 key_id, u32 der_len, der_bytes)`
pub fn encode_synthetic_manifest(mat: &DiscoveredKeyMaterial) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(SYNTHETIC_SECTION_MAGIC);
    let dec_t = mat
        .decrypt_tables
        .clone()
        .unwrap_or_else(TableSet::standard_decrypt);
    let enc_t = mat
        .encrypt_tables
        .clone()
        .unwrap_or_else(TableSet::standard_encrypt);
    out.extend_from_slice(&dec_t.to_bytes());
    out.extend_from_slice(&enc_t.to_bytes());

    out.extend_from_slice(&(mat.toc_ivs.len() as u32).to_le_bytes());
    let mut iv_keys: Vec<_> = mat.toc_ivs.keys().copied().collect();
    iv_keys.sort();
    for k in iv_keys {
        out.push(k);
        out.extend_from_slice(&mat.toc_ivs[&k]);
    }

    out.extend_from_slice(&(mat.decrypt_keys.len() as u32).to_le_bytes());
    let mut dec_ids: Vec<_> = mat.decrypt_keys.keys().copied().collect();
    dec_ids.sort();
    for id in dec_ids {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&mat.decrypt_keys[&id].to_bytes());
    }

    out.extend_from_slice(&(mat.encrypt_keys.len() as u32).to_le_bytes());
    let mut enc_ids: Vec<_> = mat.encrypt_keys.keys().copied().collect();
    enc_ids.sort();
    for id in enc_ids {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&mat.encrypt_keys[&id].to_bytes());
    }

    out.extend_from_slice(&(mat.rsa_public_keys_der.len() as u32).to_le_bytes());
    let mut rsa_ids: Vec<_> = mat.rsa_public_keys_der.keys().copied().collect();
    rsa_ids.sort();
    for id in rsa_ids {
        let der = &mat.rsa_public_keys_der[&id];
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(der.len() as u32).to_le_bytes());
        out.extend_from_slice(der);
    }

    out
}

fn parse_synthetic_manifest(buf: &[u8]) -> CryptoResult<DiscoveredKeyMaterial> {
    let mut c = 16usize;
    let dec_tables_slice = buf
        .get(c..c + TABLE_SET_SIZE)
        .ok_or_else(|| CryptoError::PeScan("truncated synthetic decrypt tables".into()))?;
    let decrypt_tables = Some(TableSet::from_bytes(dec_tables_slice)?);
    c += TABLE_SET_SIZE;

    let enc_tables_slice = buf
        .get(c..c + TABLE_SET_SIZE)
        .ok_or_else(|| CryptoError::PeScan("truncated synthetic encrypt tables".into()))?;
    let encrypt_tables = Some(TableSet::from_bytes(enc_tables_slice)?);
    c += TABLE_SET_SIZE;

    let num_ivs =
        rd32(buf, c).ok_or_else(|| CryptoError::PeScan("truncated iv count".into()))? as usize;
    c += 4;
    let mut toc_ivs = HashMap::new();
    for _ in 0..num_ivs {
        let desc = *buf
            .get(c)
            .ok_or_else(|| CryptoError::PeScan("truncated iv desc".into()))?;
        let mut iv = [0u8; 16];
        iv.copy_from_slice(
            buf.get(c + 1..c + 17)
                .ok_or_else(|| CryptoError::PeScan("truncated iv bytes".into()))?,
        );
        toc_ivs.insert(desc, iv);
        c += 17;
    }

    let num_dec =
        rd32(buf, c).ok_or_else(|| CryptoError::PeScan("truncated dec key count".into()))? as usize;
    c += 4;
    let mut decrypt_keys = HashMap::new();
    for _ in 0..num_dec {
        let id = rd32(buf, c).ok_or_else(|| CryptoError::PeScan("truncated dec key id".into()))?;
        let blob = KeyBlob::from_bytes(
            buf.get(c + 4..c + 4 + KEY_BLOB_SIZE)
                .ok_or_else(|| CryptoError::PeScan("truncated dec key blob".into()))?,
        )?;
        decrypt_keys.insert(id, blob);
        c += 4 + KEY_BLOB_SIZE;
    }

    let num_enc =
        rd32(buf, c).ok_or_else(|| CryptoError::PeScan("truncated enc key count".into()))? as usize;
    c += 4;
    let mut encrypt_keys = HashMap::new();
    for _ in 0..num_enc {
        let id = rd32(buf, c).ok_or_else(|| CryptoError::PeScan("truncated enc key id".into()))?;
        let blob = KeyBlob::from_bytes(
            buf.get(c + 4..c + 4 + KEY_BLOB_SIZE)
                .ok_or_else(|| CryptoError::PeScan("truncated enc key blob".into()))?,
        )?;
        encrypt_keys.insert(id, blob);
        c += 4 + KEY_BLOB_SIZE;
    }

    let num_rsa =
        rd32(buf, c).ok_or_else(|| CryptoError::PeScan("truncated rsa count".into()))? as usize;
    c += 4;
    let mut rsa_public_keys_der = HashMap::new();
    for _ in 0..num_rsa {
        let id = rd32(buf, c).ok_or_else(|| CryptoError::PeScan("truncated rsa id".into()))?;
        let len = rd32(buf, c + 4).ok_or_else(|| CryptoError::PeScan("truncated rsa len".into()))?
            as usize;
        let der = buf
            .get(c + 8..c + 8 + len)
            .ok_or_else(|| CryptoError::PeScan("truncated rsa der".into()))?
            .to_vec();
        rsa_public_keys_der.insert(id, der);
        c += 8 + len;
    }

    // Populate default alias if TOC_KEY_ALT is absent but default exists.
    if !decrypt_keys.contains_key(&TOC_KEY_ALT) {
        if let Some(d) = decrypt_keys.get(&TOC_KEY_DEFAULT).cloned() {
            decrypt_keys.insert(TOC_KEY_ALT, d);
        }
    }

    Ok(DiscoveredKeyMaterial {
        exe_sha256: String::new(),
        image_base: 0,
        decrypt_tables,
        encrypt_tables,
        decrypt_keys,
        encrypt_keys,
        toc_ivs,
        rsa_public_keys_der,
    })
}
