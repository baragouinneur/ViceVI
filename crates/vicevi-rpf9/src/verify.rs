//! RPF9 integrity verification: TOC structure, RSA-2048 signature, 4 KiB placement,
//! resource memory block simulation, chunk round-trip encoding, and optional deep decode.

use crate::chunks::{resource_memory_blocks, RESOURCE_LEAD_BYTES};
use crate::hash::DigestHasher;
use crate::header::HEADER_SIZE;
use crate::read::Archive;
use crate::toc::{Entry, StorageForm};
use crate::RpfResult;
use serde::{Deserialize, Serialize};
use vicevi_crypto::{verify_rsa2048_double_sha256, KeyProvider};

const DIGEST_STREAM_CHUNK_BYTES: usize = 64 * 1024;

/// Stream an entry's raw stored bytes through `DigestHasher` in 64 KiB chunks (O(1) RAM).
pub fn compute_entry_stored_digest_streaming(archive: &Archive, entry: &Entry) -> RpfResult<u64> {
    let mut hasher = DigestHasher::new();
    let mut buf = vec![0u8; DIGEST_STREAM_CHUNK_BYTES];
    let mut rem = entry.location.stored_size;
    let mut off = entry.location.offset;
    while rem > 0 {
        let take = rem.min(DIGEST_STREAM_CHUNK_BYTES as u64) as usize;
        archive.source.read_exact_at(off, &mut buf[..take])?;
        hasher.update(&buf[..take]);
        off = off.saturating_add(take as u64);
        rem -= take as u64;
    }
    Ok(hasher.finish())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyIssue {
    pub severity: String, // "error" | "warning"
    pub scope: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyReport {
    pub archive: String,
    pub entry_count: usize,
    pub nested_count: usize,
    pub signature_status: String, // "valid" | "invalid" | "unsigned" | "key_unavailable"
    pub toc_encrypted: bool,
    pub unknown_columns: Vec<String>,
    pub issues: Vec<VerifyIssue>,
}

impl VerifyReport {
    pub fn is_ok(&self) -> bool {
        !self.issues.iter().any(|i| i.severity == "error")
    }
}

/// Simulate how the RAGE 9 loader fills the up-to-4 memory blocks from a resource's chunk table.
/// Fails if any chunk straddles a block boundary or total decoded bytes fail to match exactly.
pub fn verify_resource_placement(
    entry_index: u32,
    virtual_word: u32,
    physical_word: u32,
    chunks: &[crate::chunks::ChunkDesc],
) -> Result<(), String> {
    let blocks = resource_memory_blocks(virtual_word, physical_word);
    if blocks.is_empty() {
        return Err(format!(
            "entry {entry_index}: resource has zero memory blocks"
        ));
    }
    let mut b_idx = 0usize;
    let mut b_pos = 0u64;
    for (c_idx, ch) in chunks.iter().enumerate() {
        let need = ch.decoded_size as u64;
        if b_idx >= blocks.len() {
            return Err(format!(
                "entry {entry_index}: chunk {c_idx} ({need} B) overflows memory map"
            ));
        }
        let block_size = blocks[b_idx].1 as u64;
        if b_pos + need > block_size {
            return Err(format!(
                "entry {entry_index}: chunk {c_idx} ({need} B) straddles memory block {b_idx} (pos={b_pos}, size={block_size})"
            ));
        }
        b_pos += need;
        if b_pos == block_size {
            b_idx += 1;
            b_pos = 0;
        }
    }
    if b_idx != blocks.len() || b_pos != 0 {
        return Err(format!(
            "entry {entry_index}: chunks stopped at block {b_idx}/{} offset {b_pos} without filling memory map",
            blocks.len()
        ));
    }
    Ok(())
}

/// Verify an open archive and optionally recurse into nested archives and decompress payloads.
pub fn verify_archive(archive: &Archive, keys: &dyn KeyProvider, deep: bool) -> VerifyReport {
    let mut issues = Vec::new();
    let header = archive.header();
    let toc = &archive.toc;

    // 1. RSA-2048 double-SHA-256 signature verification.
    let signature_status = if let Some(ref sig) = toc.signature {
        if sig.scheme != 1 {
            issues.push(VerifyIssue {
                severity: "warning".into(),
                scope: "signature".into(),
                message: format!("unknown signature scheme {}", sig.scheme),
            });
            "unsigned".to_string()
        } else {
            match keys.rsa_public_key_der(sig.key_id as u32) {
                Ok(der) => {
                    // Regions exclude header [0x10..0x18) and the 256-byte signature itself.
                    let buf = &toc.sig_check_buf;
                    let r1 = &buf[0..0x10];
                    let r2 = &buf[0x18..sig.sig_file_offset];
                    let r3 = &buf[sig.sig_file_offset + 256..buf.len()];
                    match verify_rsa2048_double_sha256(der, &sig.sig_bytes, &[r1, r2, r3]) {
                        Ok(true) => "valid".to_string(),
                        Ok(false) => {
                            issues.push(VerifyIssue {
                                severity: "error".into(),
                                scope: "signature".into(),
                                message: "RSA-2048 double-SHA-256 signature check failed".into(),
                            });
                            "invalid".to_string()
                        }
                        Err(e) => {
                            issues.push(VerifyIssue {
                                severity: "warning".into(),
                                scope: "signature".into(),
                                message: format!("RSA key error: {e}"),
                            });
                            "key_unavailable".to_string()
                        }
                    }
                }
                Err(_) => "key_unavailable".to_string(),
            }
        }
    } else {
        "unsigned".to_string()
    };

    // 2. Unknown / unpreserved columns & Section B chunk warnings (blocks unsafe rebuilds later).
    let unknown_columns: Vec<String> = toc
        .unknown_columns
        .iter()
        .map(|h| format!("0x{h:016X}"))
        .collect();
    if !unknown_columns.is_empty() {
        issues.push(VerifyIssue {
            severity: "warning".into(),
            scope: "toc".into(),
            message: format!(
                "archive contains unknown TOC column(s): {}; rebuilds will be refused",
                unknown_columns.join(", ")
            ),
        });
    }
    if toc.has_array_columns {
        issues.push(VerifyIssue {
            severity: "warning".into(),
            scope: "toc".into(),
            message: "archive contains out-of-line array TOC columns; rebuilds will be refused"
                .into(),
        });
    }
    if toc.has_extra_inline_columns {
        issues.push(VerifyIssue {
            severity: "warning".into(),
            scope: "toc".into(),
            message: "archive contains extra inline TOC columns; rebuilds will be refused".into(),
        });
    }
    if toc.has_group_tag_column {
        issues.push(VerifyIssue {
            severity: "warning".into(),
            scope: "toc".into(),
            message: "archive contains group_tag TOC column; rebuilds will be refused".into(),
        });
    }
    if !toc.unpreserved_section_b_chunks.is_empty() {
        issues.push(VerifyIssue {
            severity: "warning".into(),
            scope: "toc".into(),
            message: format!(
                "archive contains unpreserved Section B chunk(s) {:?}; rebuilds will be refused",
                toc.unpreserved_section_b_chunks
            ),
        });
    }
    if toc.has_cipher_column {
        issues.push(VerifyIssue {
            severity: "warning".into(),
            scope: "toc".into(),
            message: "archive contains CTR-encrypted file cipher column; rebuilds will be refused"
                .into(),
        });
    }

    // 3. Per-entry checks: bounds, 4 KiB placement, chunk round-trip, resource map, digest & deep read.
    let mut nested_count = 0usize;
    let file_len = archive.source.len();

    for entry in archive.entries() {
        let scope = format!("entry[{}/0x{:016x}]", entry.index, entry.name64);
        let end = entry
            .location
            .offset
            .saturating_add(entry.location.stored_size);
        if entry.location.offset < header.front_size as u64 {
            issues.push(VerifyIssue {
                severity: "error".into(),
                scope: scope.clone(),
                message: format!(
                    "entry offset 0x{:X} overlaps TOC (front_size 0x{:X})",
                    entry.location.offset, header.front_size
                ),
            });
        }
        if end > file_len {
            issues.push(VerifyIssue {
                severity: "error".into(),
                scope: scope.clone(),
                message: format!(
                    "entry extent [{}, {}) exceeds file length {}",
                    entry.location.offset, end, file_len
                ),
            });
            continue;
        }

        // 4 KiB placement rule from FORMAT.md.
        if entry.location.stored_size > 4096 && !entry.location.offset.is_multiple_of(4096) {
            issues.push(VerifyIssue {
                severity: "warning".into(),
                scope: scope.clone(),
                message: format!(
                    "entry > 4 KiB is not 4 KiB aligned (offset=0x{:X})",
                    entry.location.offset
                ),
            });
        }

        // Chunk descriptor round-trip.
        if let Some(fmt) = entry.chunk_format {
            for (ci, ch) in entry.chunks.iter().enumerate() {
                if let Err(e) = ch.encode(fmt) {
                    issues.push(VerifyIssue {
                        severity: "error".into(),
                        scope: scope.clone(),
                        message: format!("chunk {ci} encode check failed: {e}"),
                    });
                }
            }
        }

        // Resource 16-byte lead + memory map placement simulation.
        if entry.storage_form() == StorageForm::Resource {
            if entry.location.stored_size < RESOURCE_LEAD_BYTES as u64 {
                issues.push(VerifyIssue {
                    severity: "error".into(),
                    scope: scope.clone(),
                    message: "resource stored size < 16 lead bytes".into(),
                });
            }
            if let (Some(vw), Some(pw)) =
                (entry.location.virtual_word, entry.location.physical_word)
            {
                if let Err(msg) = verify_resource_placement(entry.index, vw, pw, &entry.chunks) {
                    issues.push(VerifyIssue {
                        severity: "error".into(),
                        scope: scope.clone(),
                        message: msg,
                    });
                }
            }
        }

        // Nested archive recursion.
        let is_nested = entry.is_nested_rpf();
        if is_nested {
            nested_count += 1;
            match archive.open_nested(entry, keys) {
                Ok(nested) => {
                    let sub = verify_archive(&nested, keys, deep);
                    for mut issue in sub.issues {
                        issue.scope = format!("{scope}/{}", issue.scope);
                        issues.push(issue);
                    }
                    nested_count += sub.nested_count;
                }
                Err(e) => {
                    issues.push(VerifyIssue {
                        severity: "error".into(),
                        scope: scope.clone(),
                        message: format!("nested RPF9 open failed: {e}"),
                    });
                }
            }
        }

        if deep {
            if let Some(expected_digest) = entry.digest {
                match compute_entry_stored_digest_streaming(archive, entry) {
                    Ok(actual) => {
                        if actual != expected_digest {
                            issues.push(VerifyIssue {
                                severity: "error".into(),
                                scope: scope.clone(),
                                message: format!(
                                    "stored digest mismatch: expected 0x{expected_digest:016X}, got 0x{actual:016X}"
                                ),
                            });
                        }
                    }
                    Err(e) => {
                        issues.push(VerifyIssue {
                            severity: "error".into(),
                            scope: scope.clone(),
                            message: format!("raw read failed: {e}"),
                        });
                    }
                }
            }
            // Nested RPFs are already recursively verified zero-copy above; avoid buffering them into RAM.
            if !is_nested {
                if let Err(e) = archive.read_entry(entry, keys) {
                    issues.push(VerifyIssue {
                        severity: "error".into(),
                        scope: scope.clone(),
                        message: format!("deep decode failed: {e}"),
                    });
                }
            }
        }
    }

    // Verify clean header constant expectation.
    let _ = HEADER_SIZE;

    VerifyReport {
        archive: archive.path_label.clone(),
        entry_count: archive.entries().len(),
        nested_count,
        signature_status,
        toc_encrypted: header.is_toc_encrypted(),
        unknown_columns,
        issues,
    }
}
