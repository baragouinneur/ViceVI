//! Zero-key-leak retail installation diagnostic report.
//!
//! Reports executable SHA-256, key/table counts and key IDs (never raw key bytes, round keys,
//! S-boxes, T-tables, IVs, DER blobs, or BCPack table bytes), archive open/RSA/CTR checks,
//! `.zft` fragment counts, and `.ttpf`/BCPack status.

use crate::profiles::{discover_bcpack_tables, infer_platform};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use vicevi_assets::texture::{load_bcpack_tables, BcPackTables, TtpfStore};
use vicevi_crypto::{
    scan_pe64_key_material, KeyProvider, MemoryKeyProvider, NoKeyProvider, PlatformKind,
    PlatformProfile,
};
use vicevi_rpf9::{verify_archive, Archive};
use walkdir::WalkDir;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticStatus {
    Ready,
    Partial,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutableDiagnostic {
    pub found: bool,
    pub path: Option<String>,
    pub sha256: Option<String>,
    pub scan_ok: bool,
    pub scan_error: Option<String>,
    pub decrypt_key_count: usize,
    pub encrypt_key_count: usize,
    pub rsa_key_count: usize,
    pub decrypt_key_ids: Vec<String>,
    pub encrypt_key_ids: Vec<String>,
    pub candidate_table_sets: usize,
    pub decrypt_tables_settled: bool,
    pub encrypt_tables_settled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BcpackDiagnostic {
    pub found: bool,
    pub path: Option<String>,
    pub valid: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveDiagnosticSample {
    pub rel_path: String,
    pub opened: bool,
    pub entry_count: usize,
    pub toc_encrypted: bool,
    pub toc_descriptor: Option<u8>,
    pub rsa_status: String,
    pub ctr_sample_ok: Option<bool>,
    pub zft_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetailDiagnosticReport {
    pub game_dir: String,
    pub platform: PlatformKind,
    pub overall_status: DiagnosticStatus,
    pub executable: ExecutableDiagnostic,
    pub bcpack: BcpackDiagnostic,
    pub archives_total: usize,
    pub archives_opened: usize,
    pub archives_failed: usize,
    pub rsa_verified: usize,
    pub rsa_failed: usize,
    pub total_entries: usize,
    pub encrypted_entries: usize,
    pub zft_fragments_found: usize,
    pub ttpf_stores_found: usize,
    pub ttpf_with_bcpack: usize,
    pub bcpack_sample_decode_ok: Option<bool>,
    pub toc_descriptors_resolved: Vec<u8>,
    pub encrypt_tables_settled: bool,
    pub samples: Vec<ArchiveDiagnosticSample>,
    pub recommendations: Vec<String>,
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

fn format_key_ids(ids: Vec<u32>) -> Vec<String> {
    ids.into_iter().map(|id| format!("0x{id:08X}")).collect()
}

/// Run a read-only, zero-key-leak diagnostic against `game_dir`.
pub fn run_retail_diagnostic(
    game_dir: &Path,
    exe_override: Option<&Path>,
    bcpack_override: Option<&Path>,
    max_archives: usize,
) -> RetailDiagnosticReport {
    let platform = infer_platform(game_dir);
    let mut recommendations = Vec::new();

    if !game_dir.is_dir() {
        recommendations.push(
            "Game directory does not exist or is not accessible. Relink or verify the path.".into(),
        );
        return RetailDiagnosticReport {
            game_dir: game_dir.display().to_string(),
            platform,
            overall_status: DiagnosticStatus::Error,
            executable: ExecutableDiagnostic {
                found: false,
                path: None,
                sha256: None,
                scan_ok: false,
                scan_error: Some("game directory missing".into()),
                decrypt_key_count: 0,
                encrypt_key_count: 0,
                rsa_key_count: 0,
                decrypt_key_ids: Vec::new(),
                encrypt_key_ids: Vec::new(),
                candidate_table_sets: 0,
                decrypt_tables_settled: false,
                encrypt_tables_settled: false,
            },
            bcpack: BcpackDiagnostic {
                found: false,
                path: None,
                valid: false,
                error: None,
            },
            archives_total: 0,
            archives_opened: 0,
            archives_failed: 0,
            rsa_verified: 0,
            rsa_failed: 0,
            total_entries: 0,
            encrypted_entries: 0,
            zft_fragments_found: 0,
            ttpf_stores_found: 0,
            ttpf_with_bcpack: 0,
            bcpack_sample_decode_ok: None,
            toc_descriptors_resolved: Vec::new(),
            encrypt_tables_settled: false,
            samples: Vec::new(),
            recommendations,
        };
    }

    // 1. Executable discovery and shape scan.
    let spec = PlatformProfile::for_kind(platform);
    let exe_candidate = exe_override
        .map(Path::to_path_buf)
        .or_else(|| {
            let p = game_dir.join(&spec.executable_name);
            p.is_file().then_some(p)
        })
        .or_else(|| {
            let p = game_dir.join("game_scarlett_master.exe");
            p.is_file().then_some(p)
        });

    let mut exe_diag = ExecutableDiagnostic {
        found: false,
        path: None,
        sha256: None,
        scan_ok: false,
        scan_error: None,
        decrypt_key_count: 0,
        encrypt_key_count: 0,
        rsa_key_count: 0,
        decrypt_key_ids: Vec::new(),
        encrypt_key_ids: Vec::new(),
        candidate_table_sets: 0,
        decrypt_tables_settled: false,
        encrypt_tables_settled: false,
    };

    let keys: Arc<dyn KeyProvider> = if let Some(exe_path) = exe_candidate.filter(|p| p.is_file()) {
        exe_diag.found = true;
        exe_diag.path = Some(exe_path.display().to_string());
        exe_diag.sha256 = sha256_file_hex(&exe_path);
        match scan_pe64_key_material(&exe_path) {
            Ok(mat) => {
                exe_diag.scan_ok = true;
                if exe_diag.sha256.is_none() && !mat.exe_sha256.is_empty() {
                    exe_diag.sha256 = Some(mat.exe_sha256.clone());
                }
                MemoryKeyProvider::from_discovered("diagnostic-exe", mat).into_arc()
            }
            Err(e) => {
                exe_diag.scan_error = Some(e.to_string());
                recommendations.push(
                    "Executable scan failed. Verify you selected an unencrypted PE64 executable (Xbox Series game_scarlett_master.exe)."
                        .into(),
                );
                Arc::new(NoKeyProvider)
            }
        }
    } else {
        recommendations.push(
            "Game executable not found. Encrypted RPF9 TOCs require the executable or external tables.bin/keys.bin."
                .into(),
        );
        Arc::new(NoKeyProvider)
    };

    // 2. BCPack tables validation (optional).
    let bcpack_path = discover_bcpack_tables(game_dir, bcpack_override);
    let mut bcpack_tables: Option<BcPackTables> = None;
    let bcpack_diag = match bcpack_path {
        Some(ref p) => match load_bcpack_tables(p) {
            Ok(tables) => {
                bcpack_tables = Some(tables);
                BcpackDiagnostic {
                    found: true,
                    path: Some(p.display().to_string()),
                    valid: true,
                    error: None,
                }
            }
            Err(e) => {
                recommendations.push(format!(
                    "bcpack-tables.bin found at {} but failed validation: {e}",
                    p.display()
                ));
                BcpackDiagnostic {
                    found: true,
                    path: Some(p.display().to_string()),
                    valid: false,
                    error: Some(e.to_string()),
                }
            }
        },
        None => BcpackDiagnostic {
            found: false,
            path: None,
            valid: false,
            error: None,
        },
    };

    // 3. Collect `.rpf` archives and `.ttpf` stores.
    let mut rpf_paths = Vec::new();
    let mut ttpf_paths = Vec::new();
    for entry in WalkDir::new(game_dir)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        if let Some(ext) = entry.path().extension().and_then(|e| e.to_str()) {
            if ext.eq_ignore_ascii_case("rpf") {
                rpf_paths.push(entry.path().to_path_buf());
            } else if ext.eq_ignore_ascii_case("ttpf") {
                ttpf_paths.push(entry.path().to_path_buf());
            }
        }
    }
    rpf_paths.sort();
    ttpf_paths.sort();

    let archives_total = rpf_paths.len();
    let limit = max_archives.max(1);
    let mut archives_opened = 0usize;
    let mut archives_failed = 0usize;
    let mut rsa_verified = 0usize;
    let mut rsa_failed = 0usize;
    let mut total_entries = 0usize;
    let mut encrypted_entries = 0usize;
    let mut zft_fragments_found = 0usize;
    let mut samples = Vec::new();
    let mut ctr_tested = false;

    for path in rpf_paths.into_iter().take(limit) {
        let rel_path = path
            .strip_prefix(game_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        match Archive::open_file(&path, keys.as_ref()) {
            Ok(arch) => {
                archives_opened += 1;
                let entry_count = arch.entries().len();
                total_entries += entry_count;
                let toc_encrypted = arch.header().is_toc_encrypted();
                let toc_descriptor = toc_encrypted.then(|| arch.header().cipher_descriptor());
                let enc_count = arch.entries().iter().filter(|e| e.cipher.is_some()).count();
                encrypted_entries += enc_count;
                let zft_count = arch
                    .entries()
                    .iter()
                    .filter(|e| e.location.type_id == 4)
                    .count();
                zft_fragments_found += zft_count;

                let report = verify_archive(&arch, keys.as_ref(), false);
                let rsa_status = report.signature_status.clone();
                if rsa_status == "valid" {
                    rsa_verified += 1;
                } else if rsa_status == "invalid" {
                    rsa_failed += 1;
                }

                // Sample CTR decryption once (or until encrypt_tables settles).
                let mut ctr_sample_ok = None;
                if (!ctr_tested || !keys.is_encrypt_tables_settled()) && enc_count > 0 {
                    if let Some(sample_entry) = arch.entries().iter().find(|e| e.cipher.is_some()) {
                        let ok = arch.read_entry(sample_entry, keys.as_ref()).is_ok();
                        ctr_sample_ok = Some(ok);
                        ctr_tested = true;
                    }
                }

                samples.push(ArchiveDiagnosticSample {
                    rel_path,
                    opened: true,
                    entry_count,
                    toc_encrypted,
                    toc_descriptor,
                    rsa_status,
                    ctr_sample_ok,
                    zft_count,
                    error: None,
                });
            }
            Err(e) => {
                archives_failed += 1;
                samples.push(ArchiveDiagnosticSample {
                    rel_path,
                    opened: false,
                    entry_count: 0,
                    toc_encrypted: false,
                    toc_descriptor: None,
                    rsa_status: "unverified".into(),
                    ctr_sample_ok: None,
                    zft_count: 0,
                    error: Some(e.to_string()),
                });
            }
        }
    }

    // 4. Scan `.ttpf` stores and optionally test 1 BCPack chunk decode.
    let ttpf_stores_found = ttpf_paths.len();
    let mut ttpf_with_bcpack = 0usize;
    let mut bcpack_sample_decode_ok: Option<bool> = None;

    for path in ttpf_paths {
        if let Ok(store) = TtpfStore::open(&path) {
            if store.has_bcpack_chunks() {
                ttpf_with_bcpack += 1;
                if bcpack_sample_decode_ok.is_none() {
                    if let Some(ref tables) = bcpack_tables {
                        if let Some(chunk_idx) = store.chunks.iter().position(|c| {
                            matches!(c.codec, 0x04 | 0x08 | 0x0C | 0x10 | 0x14 | 0x18 | 0x1C)
                        }) {
                            bcpack_sample_decode_ok =
                                Some(store.decode_chunk(chunk_idx, Some(tables)).is_ok());
                        }
                    }
                }
            }
        }
    }

    // Refresh executable diagnostic counts after on-demand TOC IV / CTR table settling.
    let dec_ids = keys.decrypt_key_ids();
    let enc_ids = keys.encrypt_key_ids();
    let rsa_ids = keys.rsa_key_ids();
    exe_diag.decrypt_key_count = dec_ids.len();
    exe_diag.encrypt_key_count = enc_ids.len();
    exe_diag.rsa_key_count = rsa_ids.len();
    exe_diag.decrypt_key_ids = format_key_ids(dec_ids);
    exe_diag.encrypt_key_ids = format_key_ids(enc_ids);
    exe_diag.candidate_table_sets = keys.candidate_table_set_count();
    exe_diag.decrypt_tables_settled = keys.is_decrypt_tables_settled();
    exe_diag.encrypt_tables_settled = keys.is_encrypt_tables_settled();

    let toc_descriptors_resolved = keys.resolved_toc_descriptors();
    let encrypt_tables_settled = keys.is_encrypt_tables_settled();

    if archives_total == 0 {
        recommendations.push("No .rpf archives found inside the selected directory.".into());
    }
    if ttpf_with_bcpack > 0 && !bcpack_diag.valid {
        recommendations.push(
            "Found Xbox BCPack-compressed .ttpf texture stores. Supply bcpack-tables.bin in Settings to decode high-resolution textures."
                .into(),
        );
    }
    if bcpack_sample_decode_ok == Some(false) {
        recommendations.push(
            "A sample BCPack chunk failed to decode with the loaded bcpack-tables.bin. Verify the table file matches your game build."
                .into(),
        );
    }
    if archives_failed > 0 {
        recommendations.push(format!(
            "{archives_failed} archive(s) failed to open. Check executable compatibility and TOC IV discovery errors."
        ));
    }
    if rsa_failed > 0 {
        recommendations.push(format!(
            "{rsa_failed} archive(s) failed RSA-2048 signature verification (archives may be modified or signed with a different key)."
        ));
    }
    if platform == PlatformKind::Ps5 {
        recommendations.push(
            "PS5 (eboot.bin) full support is planned post-v0.5.0; Xbox Series X|S 1.0.2.1 is the primary target for v0.5.0."
                .into(),
        );
    }

    let overall_status = if archives_total == 0 || (archives_opened == 0 && archives_failed > 0) {
        DiagnosticStatus::Error
    } else if archives_failed > 0
        || rsa_failed > 0
        || (ttpf_with_bcpack > 0 && !bcpack_diag.valid)
        || bcpack_sample_decode_ok == Some(false)
        || (!exe_diag.scan_ok && encrypted_entries > 0)
    {
        DiagnosticStatus::Partial
    } else {
        DiagnosticStatus::Ready
    };

    RetailDiagnosticReport {
        game_dir: game_dir.display().to_string(),
        platform,
        overall_status,
        executable: exe_diag,
        bcpack: bcpack_diag,
        archives_total,
        archives_opened,
        archives_failed,
        rsa_verified,
        rsa_failed,
        total_entries,
        encrypted_entries,
        zft_fragments_found,
        ttpf_stores_found,
        ttpf_with_bcpack,
        bcpack_sample_decode_ok,
        toc_descriptors_resolved,
        encrypt_tables_settled,
        samples,
        recommendations,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use tempfile::tempdir;
    use vicevi_crypto::exe_scanner::{encode_synthetic_manifest, DiscoveredKeyMaterial};
    use vicevi_crypto::{KeyBlob, TableSet, TOC_KEY_ALT, TOC_KEY_DEFAULT};
    use vicevi_rpf9::{build_rpf9_bytes, encode_chunks, name64, RebuildCryptoOptions, WriteItem};

    fn build_minimal_pe64(manifest: &[u8]) -> Vec<u8> {
        let hdr_size = 0x200usize;
        let sec_len = manifest.len().next_multiple_of(0x200);
        let mut out = vec![0u8; hdr_size + sec_len];
        out[0..2].copy_from_slice(b"MZ");
        let pe_off = 0x80usize;
        out[0x3C..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());
        out[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
        out[pe_off + 4..pe_off + 6].copy_from_slice(&0x8664u16.to_le_bytes());
        out[pe_off + 6..pe_off + 8].copy_from_slice(&1u16.to_le_bytes());
        let opt_size = 0xF0u16;
        out[pe_off + 20..pe_off + 22].copy_from_slice(&opt_size.to_le_bytes());
        let opt_off = pe_off + 24;
        out[opt_off..opt_off + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
        out[opt_off + 24..opt_off + 32].copy_from_slice(&0x1_4000_0000u64.to_le_bytes());
        let sec = opt_off + opt_size as usize;
        out[sec..sec + 5].copy_from_slice(b".vkey");
        out[sec + 8..sec + 12].copy_from_slice(&(manifest.len() as u32).to_le_bytes());
        out[sec + 12..sec + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        out[sec + 16..sec + 20].copy_from_slice(&(sec_len as u32).to_le_bytes());
        out[sec + 20..sec + 24].copy_from_slice(&(hdr_size as u32).to_le_bytes());
        out[hdr_size..hdr_size + manifest.len()].copy_from_slice(manifest);
        out
    }

    #[test]
    fn diagnostic_reports_ready_and_leaks_zero_key_material() {
        let dir = tempdir().unwrap();
        let outer_key: [u8; 32] = std::array::from_fn(|i| 0xA5u8 ^ (i as u8 * 5));
        let outer_iv: [u8; 16] = std::array::from_fn(|i| 0x7Cu8.wrapping_add(i as u8 * 11));
        let inner_iv: [u8; 16] = std::array::from_fn(|i| 0x3Eu8.wrapping_add(i as u8 * 7));

        let mut decrypt_keys = HashMap::new();
        let mut encrypt_keys = HashMap::new();
        decrypt_keys.insert(
            TOC_KEY_DEFAULT,
            KeyBlob::from_standard_aes256_decrypt(&outer_key),
        );
        decrypt_keys.insert(
            TOC_KEY_ALT,
            KeyBlob::from_standard_aes256_decrypt(&outer_key),
        );
        encrypt_keys.insert(
            TOC_KEY_DEFAULT,
            KeyBlob::from_standard_aes256_encrypt(&outer_key),
        );
        let mut toc_ivs = HashMap::new();
        toc_ivs.insert(4u8, outer_iv);

        let keymat = DiscoveredKeyMaterial {
            exe_sha256: String::new(),
            image_base: 0x1_4000_0000,
            decrypt_tables: Some(TableSet::standard_decrypt()),
            encrypt_tables: Some(TableSet::standard_encrypt()),
            decrypt_keys,
            encrypt_keys,
            toc_ivs,
            rsa_public_keys_der: HashMap::new(),
            candidate_table_sets: Vec::new(),
            rdata_bytes: None,
        };
        let exe_bytes = build_minimal_pe64(&encode_synthetic_manifest(&keymat));
        let exe_path = dir.path().join("game_scarlett_master.exe");
        std::fs::write(&exe_path, exe_bytes).unwrap();

        let provider = MemoryKeyProvider::from_discovered("test", keymat);
        let payload = b"synthetic zft diagnostic payload".to_vec();
        let (stored, chunks) = encode_chunks(&payload, 3, 0x1_0000).unwrap();
        let items = vec![WriteItem {
            name64: name64("vehicles/demo_car"),
            joaat: Some(0x1234_5678),
            type_id: 4, // .zft
            deflate_flag: 0,
            is_resource: false,
            virtual_word: None,
            physical_word: None,
            decoded_size: payload.len() as u64,
            stored_bytes: stored,
            chunk_format: Some(3),
            chunks,
        }];
        let opts = RebuildCryptoOptions {
            encrypt_toc: true,
            reencrypt_ctr: false,
            outer_iv,
            chunk1_key_id: TOC_KEY_DEFAULT,
            chunk1_iv: inner_iv,
            rsa_private_key: None,
        };
        let archive_bytes = build_rpf9_bytes(0x42, 0x7A00, items, &provider, Some(&opts)).unwrap();
        std::fs::write(dir.path().join("vehicles.rpf"), archive_bytes).unwrap();

        let report = run_retail_diagnostic(dir.path(), None, None, 10);
        assert_eq!(report.overall_status, DiagnosticStatus::Ready);
        assert_eq!(report.archives_opened, 1);
        assert_eq!(report.archives_failed, 0);
        assert_eq!(report.zft_fragments_found, 1);
        assert!(report.executable.scan_ok);
        assert!(report.executable.decrypt_tables_settled);

        let json = serde_json::to_string_pretty(&report)
            .unwrap()
            .to_lowercase();
        assert!(
            !json.contains(&hex::encode(outer_key)),
            "report leaked raw AES key!"
        );
        assert!(
            !json.contains(&hex::encode(outer_iv)),
            "report leaked TOC IV!"
        );
        assert!(
            !json.contains(&hex::encode(inner_iv)),
            "report leaked inner IV!"
        );
    }
}
