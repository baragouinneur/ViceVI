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
    /// Candidate `(rdata_offset, TableSet)` discovered by shape scan on real PE64 executables.
    pub candidate_table_sets: Vec<(usize, TableSet)>,
    /// Retained `.rdata` slice for on-demand TOC IV discovery on real PE64 executables.
    pub rdata_bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
struct PeSection {
    name: [u8; 8],
    virtual_address: u32,
    virtual_size: u32,
    raw_offset: u32,
    raw_size: u32,
}

impl PeSection {
    fn is_rdata(&self) -> bool {
        &self.name[..6] == b".rdata"
    }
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
        let mut name = [0u8; 8];
        name.copy_from_slice(&data[s..s + 8]);
        sections.push(PeSection {
            name,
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

fn extract_rdata(layout: &PeLayout, data: &[u8]) -> Option<Vec<u8>> {
    if let Some(sec) = layout.sections.iter().find(|s| s.is_rdata()) {
        let start = sec.raw_offset as usize;
        let end = start.saturating_add(sec.raw_size as usize).min(data.len());
        if end > start {
            return Some(data[start..end].to_vec());
        }
    }
    // Fallback if executable lacks a named `.rdata` section: concatenate raw section payloads.
    let mut combined = Vec::new();
    for sec in &layout.sections {
        let start = sec.raw_offset as usize;
        let end = start.saturating_add(sec.raw_size as usize).min(data.len());
        if end > start {
            // Keep 16-byte alignment between concatenated sections.
            let rem = combined.len() % 16;
            if rem != 0 {
                combined.resize(combined.len() + (16 - rem), 0);
            }
            combined.extend_from_slice(&data[start..end]);
        }
    }
    (!combined.is_empty()).then_some(combined)
}

/// Read only the `.rdata` section from a PE64 executable on disk (for lazy IV/table reload).
pub fn read_pe64_rdata(path: &Path) -> CryptoResult<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = fs::File::open(path)?;
    let mut head = [0u8; 0x1000];
    let n = file.read(&mut head)?;
    let layout = parse_pe64(&head[..n])?;
    if let Some(sec) = layout.sections.iter().find(|s| s.is_rdata()) {
        let mut out = vec![0u8; sec.raw_size as usize];
        file.seek(SeekFrom::Start(sec.raw_offset as u64))?;
        file.read_exact(&mut out)?;
        return Ok(out);
    }
    let data = fs::read(path)?;
    extract_rdata(&layout, &data)
        .ok_or_else(|| CryptoError::PeScan("no readable .rdata section found".into()))
}

/// Check whether 16 consecutive 256-byte rows starting at `off` are each a permutation of `0..=255`.
fn is_16x256_permutations(buf: &[u8], off: usize) -> bool {
    if off + 16 * 256 > buf.len() {
        return false;
    }
    (0..16).all(|row| {
        let mut seen = [0u64; 4];
        buf[off + row * 256..off + (row + 1) * 256]
            .iter()
            .all(|&x| {
                let word = (x >> 6) as usize;
                let bit = 1u64 << (x & 63);
                let is_new = (seen[word] & bit) == 0;
                seen[word] |= bit;
                is_new
            })
    })
}

/// Scan `.rdata` on 16-byte boundaries for candidate RPF9 cipher `TableSet`s
/// (`0x1000` bytes of 16x256 input permutations + `0x4000` bytes of T-tables).
pub fn scan_table_sets(rdata: &[u8]) -> Vec<(usize, TableSet)> {
    let mut sets = Vec::new();
    let mut off = 0usize;
    while off + TABLE_SET_SIZE <= rdata.len() {
        // Extra guard against matching a key blob's final_tables at blob + 0xF4.
        let looks_like_blob_tail = off >= 0xF4
            && matches!(
                rd32(rdata, off - 0xF4),
                Some(KEY_MAGIC_DECRYPT) | Some(KEY_MAGIC_ENCRYPT)
            );
        if !looks_like_blob_tail && is_16x256_permutations(rdata, off) {
            if let Ok(ts) = TableSet::from_bytes(&rdata[off..off + TABLE_SET_SIZE]) {
                sets.push((off, ts));
                off += 0x1000;
                continue;
            }
        }
        off += 16;
    }
    sets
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
    // 1. Discover key records `{ u64 id<<32 | flags<<24, u64 va, u64 len }` pointing to
    //    valid 4,340-byte AES key blobs (flags == 2) or DER RSA public keys (flags == 5).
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

    // 4. Scan `.rdata` on 16-byte alignment for candidate cipher TableSets and retain
    //    `.rdata` bytes so TOC IVs and encrypt/decrypt table sets can settle on demand.
    if let Some(rdata) = extract_rdata(&layout, data) {
        let candidates = scan_table_sets(&rdata);
        if !candidates.is_empty() {
            mat.candidate_table_sets = candidates;
            mat.rdata_bytes = Some(rdata);
        }
    }

    Ok(mat)
}

fn scan_key_table(layout: &PeLayout, data: &[u8], mat: &mut DiscoveredKeyMaterial) {
    // Entries are 24 bytes: { u64 (id<<32 | flags<<24), u64 ptr_va, u64 len }.
    // Prioritize `.rdata` sections first, then scan remaining sections.
    let mut ordered_sections: Vec<&PeSection> =
        layout.sections.iter().filter(|s| s.is_rdata()).collect();
    ordered_sections.extend(layout.sections.iter().filter(|s| !s.is_rdata()));

    for sec in ordered_sections {
        let start = sec.raw_offset as usize;
        let end = (sec.raw_offset as usize)
            .saturating_add(sec.raw_size as usize)
            .min(data.len());
        let mut off = start;
        while off + 24 <= end {
            let tag = rd64(data, off).unwrap();
            if (tag & 0xFF_FFFF) == 0 {
                let va = rd64(data, off + 8).unwrap();
                let len = rd64(data, off + 16).unwrap();
                let key_id = (tag >> 32) as u32;
                let flags = ((tag >> 24) & 0xFF) as u8;

                if flags == 2 && len == KEY_BLOB_SIZE as u64 {
                    if let Some(foff) = va_to_file_offset(layout, va) {
                        if let Some(slice) = data.get(foff..foff + KEY_BLOB_SIZE) {
                            if let Ok(blob) = KeyBlob::from_bytes(slice) {
                                if blob.is_decrypt() {
                                    mat.decrypt_keys.entry(key_id).or_insert(blob);
                                } else {
                                    mat.encrypt_keys.entry(key_id).or_insert(blob);
                                }
                                off += 24;
                                continue;
                            }
                        }
                    }
                } else if flags == 5 && (128..=1024).contains(&len) {
                    let len_usize = len as usize;
                    if let Some(foff) = va_to_file_offset(layout, va) {
                        if let Some(slice) = data.get(foff..foff + len_usize) {
                            if slice.first() == Some(&0x30) {
                                mat.rsa_public_keys_der
                                    .entry(key_id)
                                    .or_insert_with(|| slice.to_vec());
                                off += 24;
                                continue;
                            }
                        }
                    }
                }
            }
            off += 8;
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
        candidate_table_sets: Vec::new(),
        rdata_bytes: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KeyProvider, MemoryKeyProvider};

    #[test]
    fn retail_shaped_pe64_scan_and_on_demand_toc_iv_and_ctr_settle() {
        // Build a synthetic PE64 WITHOUT `VICEVI_KEYMAT_V1` containing realistic `.rdata` layout.
        let image_base = 0x1_4000_0000u64;
        let rdata_rva = 0x2000u32;
        let rdata_file_off = 0x200usize;
        let rdata_va = image_base + rdata_rva as u64;

        let dec_key_raw = [0x17u8; 32];
        let enc_key_raw = [0x29u8; 32];
        let toc_iv: [u8; 16] = [
            0xA1, 0xB2, 0xC3, 0xD4, 0xE5, 0xF6, 0x07, 0x18, 0x29, 0x3A, 0x4B, 0x5C, 0x6D, 0x7E,
            0x8F, 0x90,
        ];
        let dec_blob = KeyBlob::from_standard_aes256_decrypt(&dec_key_raw);
        let enc_blob = KeyBlob::from_standard_aes256_encrypt(&enc_key_raw);
        let dec_tables = TableSet::standard_decrypt();
        let enc_tables = TableSet::standard_encrypt();

        // Build minimal valid 294-byte-style SPKI DER stub starting with 0x30.
        let mut rsa_der = vec![0u8; RSA2048_SPKI_DER_LEN];
        rsa_der[..6].copy_from_slice(&RSA2048_SPKI_PREFIX);
        rsa_der[RSA2048_SPKI_DER_LEN - 5..].copy_from_slice(&RSA2048_EXPONENT_SUFFIX);

        // Layout inside `.rdata`:
        // 0x0000: noise + 3 key records (24 B each)
        // 0x0100: decrypt KeyBlob (4340 B, intentionally misaligned at +0x100 so +0x1F4 is not 16-byte aligned)
        // 0x1200: encrypt KeyBlob (4340 B)
        // 0x2300: RSA SPKI DER (294 B)
        // 0x2500: hidden 16-byte aligned TOC IV
        // 0x3000: decrypt TableSet (20480 B)
        // 0xD000: encrypt TableSet (20480 B) — exactly +0xA000 after decrypt TableSet
        let mut rdata = vec![0xCCu8; 0x13000];
        let dec_blob_off = 0x0100usize;
        let enc_blob_off = 0x1200usize;
        let rsa_off = 0x2300usize;
        let iv_off = 0x2500usize;
        let dec_tbl_off = 0x3000usize;
        let enc_tbl_off = dec_tbl_off + 0xA000;

        rdata[dec_blob_off..dec_blob_off + KEY_BLOB_SIZE].copy_from_slice(&dec_blob.to_bytes());
        rdata[enc_blob_off..enc_blob_off + KEY_BLOB_SIZE].copy_from_slice(&enc_blob.to_bytes());
        rdata[rsa_off..rsa_off + rsa_der.len()].copy_from_slice(&rsa_der);
        rdata[iv_off..iv_off + 16].copy_from_slice(&toc_iv);
        rdata[dec_tbl_off..dec_tbl_off + TABLE_SET_SIZE].copy_from_slice(&dec_tables.to_bytes());
        rdata[enc_tbl_off..enc_tbl_off + TABLE_SET_SIZE].copy_from_slice(&enc_tables.to_bytes());

        // Write 3 key table records at 0x0010 (non-contiguous junk after).
        let write_rec = |buf: &mut [u8], off: usize, id: u32, flags: u8, va: u64, len: u64| {
            let tag = ((id as u64) << 32) | ((flags as u64) << 24);
            buf[off..off + 8].copy_from_slice(&tag.to_le_bytes());
            buf[off + 8..off + 16].copy_from_slice(&va.to_le_bytes());
            buf[off + 16..off + 24].copy_from_slice(&len.to_le_bytes());
        };
        write_rec(
            &mut rdata,
            0x10,
            TOC_KEY_DEFAULT,
            2,
            rdata_va + dec_blob_off as u64,
            KEY_BLOB_SIZE as u64,
        );
        write_rec(
            &mut rdata,
            0x28,
            0x1000_0002,
            2,
            rdata_va + enc_blob_off as u64,
            KEY_BLOB_SIZE as u64,
        );
        write_rec(
            &mut rdata,
            0x40,
            1,
            5,
            rdata_va + rsa_off as u64,
            rsa_der.len() as u64,
        );

        // Assemble minimal PE64 binary.
        let mut pe = vec![0u8; rdata_file_off + rdata.len()];
        pe[0..2].copy_from_slice(b"MZ");
        let pe_off = 0x80usize;
        pe[0x3C..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());
        pe[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
        pe[pe_off + 4..pe_off + 6].copy_from_slice(&0x8664u16.to_le_bytes());
        pe[pe_off + 6..pe_off + 8].copy_from_slice(&1u16.to_le_bytes());
        let opt_size = 0xF0u16;
        pe[pe_off + 20..pe_off + 22].copy_from_slice(&opt_size.to_le_bytes());
        let opt_off = pe_off + 24;
        pe[opt_off..opt_off + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
        pe[opt_off + 24..opt_off + 32].copy_from_slice(&image_base.to_le_bytes());
        let sec = opt_off + opt_size as usize;
        pe[sec..sec + 6].copy_from_slice(b".rdata");
        pe[sec + 8..sec + 12].copy_from_slice(&(rdata.len() as u32).to_le_bytes());
        pe[sec + 12..sec + 16].copy_from_slice(&rdata_rva.to_le_bytes());
        pe[sec + 16..sec + 20].copy_from_slice(&(rdata.len() as u32).to_le_bytes());
        pe[sec + 20..sec + 24].copy_from_slice(&(rdata_file_off as u32).to_le_bytes());
        pe[rdata_file_off..].copy_from_slice(&rdata);

        let mat = scan_pe64_bytes(&pe).unwrap();
        assert!(mat.decrypt_keys.contains_key(&TOC_KEY_DEFAULT));
        assert!(mat.encrypt_keys.contains_key(&0x1000_0002));
        assert!(mat.rsa_public_keys_der.contains_key(&1));
        assert_eq!(mat.candidate_table_sets.len(), 2);
        assert!(mat.decrypt_tables.is_none());
        assert!(mat.toc_ivs.is_empty());

        let provider = MemoryKeyProvider::from_discovered("retail-shape", mat);
        assert!(provider.has_decrypt_support());

        // Encrypt a realistic Section A chunk directory block 0:
        // entry 0: id=1, off=0; entry 1: id=6, off=0x18
        let mut plain_sec_a = [0u8; 16];
        plain_sec_a[0..2].copy_from_slice(&1u16.to_le_bytes());
        plain_sec_a[8..10].copy_from_slice(&6u16.to_le_bytes());
        plain_sec_a[12..16].copy_from_slice(&0x18u32.to_le_bytes());
        let mut c0 = plain_sec_a;
        crate::cbc_encrypt(
            &enc_tables,
            &KeyBlob::from_standard_aes256_encrypt(&dec_key_raw),
            &toc_iv,
            &mut c0,
        )
        .unwrap();

        let (settled_dec, found_iv) = provider
            .resolve_toc_decrypt(4, TOC_KEY_DEFAULT, &c0, 2)
            .unwrap();
        assert_eq!(found_iv, toc_iv);
        assert_eq!(settled_dec.input, dec_tables.input);
        assert!(provider.is_decrypt_tables_settled());
        assert_eq!(provider.resolved_toc_descriptors(), vec![4]);

        // Settle encrypt tables via predicate verifying known CTR output.
        let sample_pt = [0x55u8; 16];
        let params = crate::FileCipherParams {
            key_id: 0x1000_0002,
            alg: 0x11,
            iv: [0x01; 16],
            head: 16,
            enc: 0,
            skip: 0,
            tail: 0,
            flags: 0,
        };
        let mut expected_ct = sample_pt;
        crate::ctr_stripes(&enc_tables, &enc_blob, &params, &mut expected_ct);

        let settled_enc = provider
            .resolve_encrypt_tables(&|cand| {
                let mut trial = expected_ct;
                crate::ctr_stripes(cand, &enc_blob, &params, &mut trial);
                trial == sample_pt
            })
            .unwrap();
        assert_eq!(settled_enc.t[0], enc_tables.t[0]);
        assert!(provider.is_encrypt_tables_settled());
    }
}
