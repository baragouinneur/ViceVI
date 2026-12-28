//! Clean-room RPF9 writing: pre-flight validation, size-preserving in-place patching
//! (keeps RSA signature intact), and full archive rebuilding (cleartext or re-encrypted TOC).

use crate::chunks::{ChunkDesc, CHUNK_CODEC_STORED, CHUNK_CODEC_ZLIB, RESOURCE_LEAD_BYTES};
use crate::hash::entry_stored_digest;
use crate::header::{Header, HEADER_SIZE};
use crate::read::Archive;
use crate::toc::{
    align_up, align_up_u64, Entry, StorageForm, CHUNK_ID_SIGNATURE, CHUNK_ID_TOC_KEY,
    CHUNK_ID_TYPES, COL_CHUNKS, COL_DIGEST, COL_JOAAT, COL_LOC_24, COL_LOC_RESOURCE, COL_NAME64,
};
use crate::verify::compute_entry_stored_digest_streaming;
use crate::{RpfError, RpfResult};
use flate2::write::{DeflateEncoder, ZlibEncoder};
use flate2::Compression;
use rsa::pkcs1v15::SigningKey;
use rsa::signature::{SignatureEncoding, Signer};
use rsa::PrivateKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use vicevi_crypto::{cbc_encrypt, KeyProvider, PlatformProfile, TOC_KEY_DEFAULT};

/// A replacement or addition targeting an entry in an RPF9 archive.
#[derive(Debug, Clone)]
pub struct ArchiveEdit {
    /// Entry hash (MurmurHash3-64 of lowercase name without extension).
    pub name64: u64,
    /// Optional JOAAT-32 hash (kept from original on replace, required on add for JOAAT types).
    pub joaat: Option<u32>,
    /// Optional entry type id (`0` = rpf, `5` = ztd, `11` = zmt, `0xFF` = untyped).
    pub type_id: Option<u8>,
    /// Decoded replacement payload bytes.
    pub payload: Vec<u8>,
    /// For resources whose virtual block grew while keeping physical block length fixed.
    pub new_virtual_size: Option<u32>,
    /// Whether this edit is allowed to add a new entry when absent.
    pub allow_add: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditPlanEntry {
    pub name64: u64,
    pub mode: String, // "in_place" | "rebuild" | "add" | "refused"
    pub old_stored_size: u64,
    pub new_stored_size: u64,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditPlan {
    pub archive: String,
    pub can_patch_in_place: bool,
    pub can_rebuild: bool,
    pub entries: Vec<EditPlanEntry>,
    pub refusals: Vec<String>,
}

/// Optional signing + encryption configuration (used by `vicevi-fixtures` synthetic generator
/// or explicit user-owned keys). By default, `rebuild_archive` emits a clean cleartext TOC
/// (`toc_cipher = 0`), matching `vicerpf` writing conventions.
pub struct RebuildCryptoOptions<'a> {
    pub encrypt_toc: bool,
    pub outer_iv: [u8; 16],
    pub chunk1_key_id: u32,
    pub chunk1_iv: [u8; 16],
    pub rsa_private_key: Option<&'a PrivateKey>,
}

/// Encode raw payload into chunked bytes + chunk descriptors using the specified format (2, 3, or 4).
pub fn encode_chunks(
    payload: &[u8],
    format: u8,
    max_chunk: usize,
) -> RpfResult<(Vec<u8>, Vec<ChunkDesc>)> {
    let mut stored_buf = Vec::new();
    let mut descs = Vec::new();
    let mut offset = 0usize;
    let mut running_stored = 0u64;

    if payload.is_empty() {
        return Ok((stored_buf, descs));
    }

    while offset < payload.len() {
        let take = (payload.len() - offset).min(max_chunk);
        let plain_slice = &payload[offset..offset + take];
        offset += take;

        let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
        enc.write_all(plain_slice)
            .map_err(|e| RpfError::WriteRefused(format!("zlib encode failed: {e}")))?;
        let zipped = enc
            .finish()
            .map_err(|e| RpfError::WriteRefused(format!("zlib finish failed: {e}")))?;

        let (codec, bytes) = if zipped.len() < plain_slice.len() {
            (CHUNK_CODEC_ZLIB, zipped)
        } else {
            (CHUNK_CODEC_STORED, plain_slice.to_vec())
        };
        let rem = bytes.len() % 16;
        let pad = if rem == 0 { 0u8 } else { (16 - rem) as u8 };
        stored_buf.extend_from_slice(&bytes);
        stored_buf.resize(stored_buf.len() + pad as usize, 0);

        let desc = ChunkDesc {
            stored_size: bytes.len() as u32,
            pad,
            decoded_size: take as u32,
            codec,
            offset: running_stored,
        };
        desc.encode(format)?;
        running_stored += desc.aligned_total();
        descs.push(desc);
    }

    Ok((stored_buf, descs))
}

/// Split a resource block into chunks following retail loader rules:
/// 32 MiB cap (8 MiB for format 4), then whole 64 KiB part, then remainder.
pub fn encode_resource_payload(
    virtual_bytes: &[u8],
    physical_bytes: &[u8],
    format: u8,
) -> RpfResult<(Vec<u8>, Vec<ChunkDesc>)> {
    if !virtual_bytes.len().is_multiple_of(16) || !physical_bytes.len().is_multiple_of(16) {
        return Err(RpfError::WriteRefused(
            "resource virtual and physical block sizes must be multiples of 16 bytes".into(),
        ));
    }
    let cap = if format == 4 {
        8 * 1024 * 1024
    } else {
        32 * 1024 * 1024
    };
    let mut stored = vec![0u8; RESOURCE_LEAD_BYTES]; // Mandatory 16 zero lead bytes!
    let mut descs = Vec::new();
    let mut running = 0u64;

    for block in [virtual_bytes, physical_bytes] {
        if block.is_empty() {
            continue;
        }
        let big_len = block.len() & !0xFFFF;
        let rem_len = block.len() & 0xFFFF;
        let mut ranges = Vec::new();
        let mut pos = 0usize;
        while pos < big_len {
            let take = (big_len - pos).min(cap);
            ranges.push(&block[pos..pos + take]);
            pos += take;
        }
        if rem_len > 0 {
            ranges.push(&block[big_len..]);
        }

        for slice in ranges {
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
            enc.write_all(slice)
                .map_err(|e| RpfError::WriteRefused(format!("zlib encode failed: {e}")))?;
            let zipped = enc
                .finish()
                .map_err(|e| RpfError::WriteRefused(format!("zlib finish failed: {e}")))?;

            let (codec, bytes) = if zipped.len() < slice.len() {
                (CHUNK_CODEC_ZLIB, zipped)
            } else {
                (CHUNK_CODEC_STORED, slice.to_vec())
            };
            let rem = bytes.len() % 16;
            let pad = if rem == 0 { 0u8 } else { (16 - rem) as u8 };
            stored.extend_from_slice(&bytes);
            stored.resize(stored.len() + pad as usize, 0);

            let desc = ChunkDesc {
                stored_size: bytes.len() as u32,
                pad,
                decoded_size: slice.len() as u32,
                codec,
                offset: running,
            };
            desc.encode(format)?;
            running += desc.aligned_total();
            descs.push(desc);
        }
    }

    Ok((stored, descs))
}

type EncodedEntryReplacement = (
    Vec<u8>,
    Vec<ChunkDesc>,
    Option<u8>,
    Option<u32>,
    Option<u32>,
);

fn encode_replacement_for_entry(
    old: &Entry,
    edit: &ArchiveEdit,
) -> RpfResult<EncodedEntryReplacement> {
    match old.storage_form() {
        StorageForm::Resource => {
            let old_vw = old.location.virtual_word.unwrap_or(0);
            let old_pw = old.location.physical_word.unwrap_or(0);
            let old_vsize = old_vw & 0x7FFF_FFF0;
            let old_psize = old_pw & 0xFFFF_FFF0;
            let v_flags = old_vw & 0x8000_000F;
            let p_flags = old_pw & 0x0000_000F;

            let new_vsize = if let Some(nv) = edit.new_virtual_size {
                nv
            } else if old_psize == 0 {
                if !edit.payload.len().is_multiple_of(16) || edit.payload.is_empty() {
                    return Err(RpfError::WriteRefused(format!(
                        "resource 0x{:016X} new virtual size ({}) must be a non-zero multiple of 16 bytes",
                        old.name64,
                        edit.payload.len()
                    )));
                }
                edit.payload.len() as u32
            } else {
                if edit.payload.len() as u64 != old.location.decoded_size {
                    return Err(RpfError::WriteRefused(format!(
                        "resource 0x{:016X} has a physical block ({old_psize} B); replacement must keep total size {} B (got {} B) or specify new_virtual_size",
                        old.name64, old.location.decoded_size, edit.payload.len()
                    )));
                }
                old_vsize
            };

            if new_vsize == 0 || !new_vsize.is_multiple_of(16) {
                return Err(RpfError::WriteRefused(format!(
                    "resource 0x{:016X} virtual size ({new_vsize}) must be a non-zero multiple of 16",
                    old.name64
                )));
            }
            if (new_vsize as usize) + (old_psize as usize) != edit.payload.len() {
                return Err(RpfError::WriteRefused(format!(
                    "resource 0x{:016X} split mismatch: virtual ({new_vsize}) + physical ({old_psize}) != payload ({})",
                    old.name64, edit.payload.len()
                )));
            }
            let fmt = old.chunk_format.unwrap_or(2);
            let (stored, chunks) = encode_resource_payload(
                &edit.payload[..new_vsize as usize],
                &edit.payload[new_vsize as usize..],
                fmt,
            )?;
            Ok((
                stored,
                chunks,
                Some(fmt),
                Some(new_vsize | v_flags),
                Some(old_psize | p_flags),
            ))
        }
        StorageForm::ChunkedFile => {
            let fmt = old.chunk_format.unwrap_or(3);
            if fmt == 4 && edit.payload.len() > 0x1_0000 {
                return Err(RpfError::WriteRefused(format!(
                    "entry 0x{:016X} uses format-4 file table; payloads > 64 KiB are refused",
                    old.name64
                )));
            }
            let (stored, chunks) = encode_chunks(&edit.payload, fmt, 0x1_0000)?;
            Ok((stored, chunks, Some(fmt), None, None))
        }
        StorageForm::RawDeflate => {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
            enc.write_all(&edit.payload)
                .map_err(|e| RpfError::WriteRefused(format!("raw deflate failed: {e}")))?;
            let deflated = enc
                .finish()
                .map_err(|e| RpfError::WriteRefused(format!("raw deflate finish failed: {e}")))?;
            if deflated.len() >= edit.payload.len() {
                return Err(RpfError::WriteRefused(format!(
                    "entry 0x{:016X} raw deflate output ({}) is not smaller than input ({})",
                    old.name64,
                    deflated.len(),
                    edit.payload.len()
                )));
            }
            let mut stored = deflated;
            let rem = stored.len() % 16;
            if rem != 0 {
                stored.resize(stored.len() + (16 - rem), 0);
            }
            Ok((stored, Vec::new(), None, None, None))
        }
        StorageForm::RawFile => {
            let mut stored = edit.payload.clone();
            let rem = stored.len() % 16;
            if rem != 0 {
                stored.resize(stored.len() + (16 - rem), 0);
            }
            Ok((stored, Vec::new(), None, None, None))
        }
    }
}

/// Pre-flight check of edits before writing a single byte to disk.
pub fn check_edits(archive: &Archive, edits: &[ArchiveEdit]) -> EditPlan {
    let mut refusals = Vec::new();
    let mut plan_entries = Vec::new();
    let mut seen_targets = BTreeSet::new();

    if !archive.toc.unknown_columns.is_empty() {
        refusals.push(format!(
            "archive contains {} unknown TOC column(s); refusing rebuild to avoid corruption",
            archive.toc.unknown_columns.len()
        ));
    }
    if archive.toc.has_array_columns {
        refusals.push(
            "archive contains out-of-line array TOC columns that are not yet preserved; refusing rebuild to avoid corruption".into(),
        );
    }
    if archive.toc.has_extra_inline_columns {
        refusals.push(
            "archive contains extra inline TOC columns that are not yet preserved; refusing rebuild to avoid corruption".into(),
        );
    }
    if archive.toc.has_group_tag_column {
        refusals.push(
            "archive contains group_tag TOC column that is not yet preserved; refusing rebuild to avoid corruption".into(),
        );
    }
    if !archive.toc.unpreserved_section_b_chunks.is_empty() {
        refusals.push(format!(
            "archive contains unpreserved Section B chunk(s) {:?}; refusing rebuild to avoid corruption",
            archive.toc.unpreserved_section_b_chunks
        ));
    }
    if archive.toc.has_cipher_column || archive.entries().iter().any(|e| e.cipher.is_some()) {
        refusals.push(
            "archive contains CTR-encrypted entries; refusing rebuild until CTR write support is implemented".into(),
        );
    }

    let mut can_patch_in_place = true;
    for edit in edits {
        let key = (edit.name64, edit.type_id);
        if !seen_targets.insert(key) {
            refusals.push(format!(
                "duplicate edit targeting entry 0x{:016X}",
                edit.name64
            ));
            continue;
        }
        let matched: Vec<&Entry> = archive
            .entries()
            .iter()
            .filter(|e| {
                e.name64 == edit.name64 && edit.type_id.is_none_or(|t| e.location.type_id == t)
            })
            .collect();

        if matched.len() > 1 {
            let msg = format!(
                "ambiguous edit for 0x{:016X}: matches {} entries with different types",
                edit.name64,
                matched.len()
            );
            refusals.push(msg.clone());
            plan_entries.push(EditPlanEntry {
                name64: edit.name64,
                mode: "refused".into(),
                old_stored_size: 0,
                new_stored_size: 0,
                reason: Some(msg),
            });
            can_patch_in_place = false;
            continue;
        }

        if let Some(old) = matched.first() {
            match encode_replacement_for_entry(old, edit) {
                Ok((stored, _chunks, _fmt, _vw, _pw)) => {
                    let same_size = stored.len() as u64 == old.location.stored_size
                        && edit.payload.len() as u64 == old.location.decoded_size
                        && old.cipher.is_none()
                        && !archive.toc.has_digest_column;
                    if !same_size {
                        can_patch_in_place = false;
                    }
                    plan_entries.push(EditPlanEntry {
                        name64: edit.name64,
                        mode: if same_size { "in_place" } else { "rebuild" }.into(),
                        old_stored_size: old.location.stored_size,
                        new_stored_size: stored.len() as u64,
                        reason: None,
                    });
                }
                Err(e) => {
                    let msg = e.to_string();
                    refusals.push(msg.clone());
                    can_patch_in_place = false;
                    plan_entries.push(EditPlanEntry {
                        name64: edit.name64,
                        mode: "refused".into(),
                        old_stored_size: old.location.stored_size,
                        new_stored_size: 0,
                        reason: Some(msg),
                    });
                }
            }
        } else if edit.allow_add {
            can_patch_in_place = false;
            let padded = align_up(edit.payload.len(), 16) as u64;
            plan_entries.push(EditPlanEntry {
                name64: edit.name64,
                mode: "add".into(),
                old_stored_size: 0,
                new_stored_size: padded,
                reason: None,
            });
        } else {
            let msg = format!("entry 0x{:016X} not found in archive", edit.name64);
            refusals.push(msg.clone());
            can_patch_in_place = false;
            plan_entries.push(EditPlanEntry {
                name64: edit.name64,
                mode: "refused".into(),
                old_stored_size: 0,
                new_stored_size: 0,
                reason: Some(msg),
            });
        }
    }

    let can_rebuild = refusals.is_empty();
    EditPlan {
        archive: archive.path_label.clone(),
        can_patch_in_place: can_rebuild && can_patch_in_place,
        can_rebuild,
        entries: plan_entries,
        refusals,
    }
}

/// Apply size-preserving in-place edits into a copied output file, preserving the original TOC
/// and RSA-2048 signature untouched (so retail signature checks remain valid).
pub fn patch_in_place(
    src_path: &Path,
    dst_path: &Path,
    archive: &Archive,
    edits: &[ArchiveEdit],
) -> RpfResult<()> {
    let plan = check_edits(archive, edits);
    if !plan.can_patch_in_place {
        return Err(RpfError::WriteRefused(format!(
            "in-place patch refused: {}",
            plan.refusals
                .first()
                .cloned()
                .unwrap_or_else(|| "edits change entry size or require digest/cipher update".into())
        )));
    }
    if let Some(parent) = dst_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if src_path != dst_path {
        fs::copy(src_path, dst_path)?;
    }
    let mut f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dst_path)?;
    for edit in edits {
        let old = archive
            .entries()
            .iter()
            .find(|e| {
                e.name64 == edit.name64 && edit.type_id.is_none_or(|t| e.location.type_id == t)
            })
            .ok_or_else(|| {
                RpfError::WriteRefused(format!("entry 0x{:016X} missing", edit.name64))
            })?;
        let (stored, _, _, _, _) = encode_replacement_for_entry(old, edit)?;
        if stored.len() as u64 != old.location.stored_size {
            return Err(RpfError::WriteRefused(
                "stored size changed during in-place patch".into(),
            ));
        }
        f.seek(SeekFrom::Start(old.location.offset))?;
        f.write_all(&stored)?;
    }
    f.flush()?;
    Ok(())
}

/// A self-contained entry descriptor used to serialize a clean RPF9 TOC and payload stream.
pub struct WriteItem {
    pub name64: u64,
    pub joaat: Option<u32>,
    pub type_id: u8,
    pub deflate_flag: u8,
    pub is_resource: bool,
    pub virtual_word: Option<u32>,
    pub physical_word: Option<u32>,
    pub decoded_size: u64,
    pub stored_bytes: Vec<u8>,
    pub chunk_format: Option<u8>,
    pub chunks: Vec<ChunkDesc>,
}

enum EntryPayloadSource {
    Owned(Vec<u8>),
    ArchiveSlice { offset: u64, len: u64 },
}

struct StreamWriteItem {
    name64: u64,
    joaat: Option<u32>,
    type_id: u8,
    deflate_flag: u8,
    is_resource: bool,
    virtual_word: Option<u32>,
    physical_word: Option<u32>,
    decoded_size: u64,
    stored_len: u64,
    digest: u64,
    chunk_format: Option<u8>,
    chunks: Vec<ChunkDesc>,
    source: EntryPayloadSource,
}

const STREAM_COPY_CHUNK_BYTES: usize = 64 * 1024;

/// Rebuild an existing archive with `edits` into `out_path` atomically using streaming disk I/O
/// (`O(1 entry)` RAM for untouched payloads), verifying read-back of every edited/added entry.
/// Original archive is never modified.
pub fn rebuild_archive(
    archive: &Archive,
    edits: &[ArchiveEdit],
    out_path: &Path,
    keys: &dyn KeyProvider,
    crypto_opts: Option<&RebuildCryptoOptions<'_>>,
) -> RpfResult<()> {
    let plan = check_edits(archive, edits);
    if !plan.can_rebuild {
        return Err(RpfError::WriteRefused(plan.refusals.join("; ")));
    }

    let mut edit_map: HashMap<(u64, Option<u8>), &ArchiveEdit> = HashMap::new();
    for e in edits {
        edit_map.insert((e.name64, e.type_id), e);
    }
    let mut consumed = BTreeSet::new();
    let mut items = Vec::with_capacity(archive.entries().len() + edits.len());

    for old in archive.entries() {
        let matched = edit_map
            .get(&(old.name64, Some(old.location.type_id)))
            .or_else(|| edit_map.get(&(old.name64, None)))
            .copied();

        if let Some(edit) = matched {
            consumed.insert((edit.name64, edit.type_id));
            let (stored, chunks, fmt, vw, pw) = encode_replacement_for_entry(old, edit)?;
            let digest = entry_stored_digest(&stored);
            items.push(StreamWriteItem {
                name64: old.name64,
                joaat: old.joaat,
                type_id: old.location.type_id,
                deflate_flag: old.location.deflate_flag,
                is_resource: old.is_resource,
                virtual_word: vw,
                physical_word: pw,
                decoded_size: edit.payload.len() as u64,
                stored_len: stored.len() as u64,
                digest,
                chunk_format: fmt,
                chunks,
                source: EntryPayloadSource::Owned(stored),
            });
        } else {
            let digest = match old.digest {
                Some(d) => d,
                None => compute_entry_stored_digest_streaming(archive, old)?,
            };
            items.push(StreamWriteItem {
                name64: old.name64,
                joaat: old.joaat,
                type_id: old.location.type_id,
                deflate_flag: old.location.deflate_flag,
                is_resource: old.is_resource,
                virtual_word: old.location.virtual_word,
                physical_word: old.location.physical_word,
                decoded_size: old.location.decoded_size,
                stored_len: old.location.stored_size,
                digest,
                chunk_format: old.chunk_format,
                chunks: old.chunks.clone(),
                source: EntryPayloadSource::ArchiveSlice {
                    offset: old.location.offset,
                    len: old.location.stored_size,
                },
            });
        }
    }

    // Handle added entries.
    for edit in edits {
        if consumed.contains(&(edit.name64, edit.type_id)) || !edit.allow_add {
            continue;
        }
        let type_id = edit.type_id.unwrap_or(0xFF);
        let (stored_bytes, chunks, chunk_format) = if type_id == 0 {
            let mut b = edit.payload.clone();
            let rem = b.len() % 16;
            if rem != 0 {
                b.resize(b.len() + (16 - rem), 0);
            }
            (b, Vec::new(), None)
        } else {
            let (b, c) = encode_chunks(&edit.payload, 3, 0x1_0000)?;
            (b, c, Some(3))
        };
        let digest = entry_stored_digest(&stored_bytes);
        items.push(StreamWriteItem {
            name64: edit.name64,
            joaat: edit.joaat,
            type_id,
            deflate_flag: 0,
            is_resource: false,
            virtual_word: None,
            physical_word: None,
            decoded_size: edit.payload.len() as u64,
            stored_len: stored_bytes.len() as u64,
            digest,
            chunk_format,
            chunks,
            source: EntryPayloadSource::Owned(stored_bytes),
        });
    }

    let (front, offsets, total_size) = assemble_front_and_offsets(
        archive.header().archive_id,
        archive.header().platform_tag,
        &mut items,
        keys,
        crypto_opts,
    )?;

    // Atomic streaming write via temp file in same directory + read-back verification.
    let parent = out_path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(&front)?;
    let mut cursor = front.len() as u64;
    let mut copy_buf = vec![0u8; STREAM_COPY_CHUNK_BYTES];

    for (i, it) in items.iter().enumerate() {
        let target_off = offsets[i];
        if target_off < cursor {
            return Err(RpfError::WriteRefused(
                "entry layout cursor went backwards".into(),
            ));
        }
        let gap = target_off - cursor;
        if gap > 0 {
            write_zeros(&mut tmp, gap, &copy_buf)?;
            cursor = target_off;
        }
        match &it.source {
            EntryPayloadSource::Owned(bytes) => {
                tmp.write_all(bytes)?;
                cursor += bytes.len() as u64;
            }
            EntryPayloadSource::ArchiveSlice { offset, len } => {
                let mut rem = *len;
                let mut src_off = *offset;
                while rem > 0 {
                    let take = rem.min(STREAM_COPY_CHUNK_BYTES as u64) as usize;
                    archive
                        .source
                        .read_exact_at(src_off, &mut copy_buf[..take])?;
                    tmp.write_all(&copy_buf[..take])?;
                    src_off = src_off.saturating_add(take as u64);
                    rem -= take as u64;
                }
                cursor += *len;
            }
        }
    }
    if cursor < total_size {
        write_zeros(&mut tmp, total_size - cursor, &copy_buf)?;
    }
    tmp.flush()?;
    let tmp_path = tmp.path().to_path_buf();

    // Verify the rebuilt archive reads back cleanly before replacing out_path.
    let reopened = Archive::open_file(&tmp_path, keys)?;
    for edit in edits {
        let found = reopened
            .entries()
            .iter()
            .find(|e| {
                e.name64 == edit.name64 && edit.type_id.is_none_or(|t| e.location.type_id == t)
            })
            .ok_or_else(|| {
                RpfError::WriteRefused(format!("read-back missing entry 0x{:016X}", edit.name64))
            })?;
        let decoded = reopened.read_entry(found, keys)?;
        if decoded != edit.payload {
            return Err(RpfError::WriteRefused(format!(
                "read-back payload mismatch for entry 0x{:016X}",
                edit.name64
            )));
        }
    }

    drop(reopened);
    tmp.persist(out_path).map_err(|e| RpfError::Io(e.error))?;
    Ok(())
}

fn write_zeros<W: Write>(w: &mut W, mut count: u64, zero_buf: &[u8]) -> RpfResult<()> {
    // Callers pass a zero-filled scratch buffer, or we slice a static zero page.
    const ZEROS: [u8; 4096] = [0u8; 4096];
    let _ = zero_buf;
    while count > 0 {
        let take = count.min(ZEROS.len() as u64) as usize;
        w.write_all(&ZEROS[..take])?;
        count -= take as u64;
    }
    Ok(())
}

/// Build a complete, canonically sorted RPF9 archive byte image from `items`.
/// Used both by `rebuild_archive` and by `vicevi-fixtures` synthetic archive generation.
pub fn build_rpf9_bytes(
    archive_id: u64,
    platform_tag: u16,
    items: Vec<WriteItem>,
    keys: &dyn KeyProvider,
    crypto_opts: Option<&RebuildCryptoOptions<'_>>,
) -> RpfResult<Vec<u8>> {
    let mut stream_items: Vec<StreamWriteItem> = items
        .into_iter()
        .map(|it| {
            let digest = entry_stored_digest(&it.stored_bytes);
            let stored_len = it.stored_bytes.len() as u64;
            StreamWriteItem {
                name64: it.name64,
                joaat: it.joaat,
                type_id: it.type_id,
                deflate_flag: it.deflate_flag,
                is_resource: it.is_resource,
                virtual_word: it.virtual_word,
                physical_word: it.physical_word,
                decoded_size: it.decoded_size,
                stored_len,
                digest,
                chunk_format: it.chunk_format,
                chunks: it.chunks,
                source: EntryPayloadSource::Owned(it.stored_bytes),
            }
        })
        .collect();

    let (front, offsets, total_size) = assemble_front_and_offsets(
        archive_id,
        platform_tag,
        &mut stream_items,
        keys,
        crypto_opts,
    )?;

    let total_usize = usize::try_from(total_size)
        .map_err(|_| RpfError::WriteRefused("archive size exceeds usize".into()))?;
    let mut out = vec![0u8; total_usize];
    out[..front.len()].copy_from_slice(&front);
    for (i, it) in stream_items.iter().enumerate() {
        let off = usize::try_from(offsets[i])
            .map_err(|_| RpfError::WriteRefused("entry offset exceeds usize".into()))?;
        if let EntryPayloadSource::Owned(ref bytes) = it.source {
            out[off..off + bytes.len()].copy_from_slice(bytes);
        }
    }
    Ok(out)
}

fn assemble_front_and_offsets(
    archive_id: u64,
    platform_tag: u16,
    items: &mut [StreamWriteItem],
    keys: &dyn KeyProvider,
    crypto_opts: Option<&RebuildCryptoOptions<'_>>,
) -> RpfResult<(Vec<u8>, Vec<u64>, u64)> {
    let profile = PlatformProfile::xbox_series();

    // Canonical retail binary-search sort order (FORMAT.md):
    // entries without JOAAT come first sorted by name64; then entries with JOAAT sorted by u32.
    items.sort_by_key(|it| match it.joaat {
        None => (0u8, it.name64),
        Some(j) => (1u8, j as u64),
    });

    for it in items.iter() {
        if it.stored_len % 16 != 0 {
            return Err(RpfError::WriteRefused(format!(
                "entry 0x{:016X} stored_len ({}) is not 16-byte aligned",
                it.name64, it.stored_len
            )));
        }
    }

    let entry_count = items.len();
    let has_resource = items.iter().any(|i| i.is_resource);
    let has_regular = items.iter().any(|i| !i.is_resource);
    let has_joaat = items.iter().any(|i| i.joaat.is_some());
    let has_chunks = items.iter().any(|i| !i.chunks.is_empty());

    let types_set: BTreeSet<u8> = items.iter().map(|i| i.type_id).collect();
    let types_vec: Vec<u8> = types_set.into_iter().collect();
    let types_len_u8 = u8::try_from(types_vec.len()).map_err(|_| {
        RpfError::WriteRefused(format!(
            "too many distinct entry types ({}) for RPF9 chunk 9",
            types_vec.len()
        ))
    })?;

    // Decide columns: keep clean canonical layout (main + digest trailer).
    let mut main_col_hashes: Vec<(u64, u16)> = vec![(COL_NAME64, 8)];
    if has_joaat {
        main_col_hashes.push((COL_JOAAT, 4));
    }
    if has_regular {
        main_col_hashes.push((COL_LOC_24, 24));
    }
    if has_resource {
        main_col_hashes.push((COL_LOC_RESOURCE, 20));
    }
    if has_chunks {
        main_col_hashes.push((COL_CHUNKS, 8));
    }
    let trailer_col_hashes: Vec<(u64, u16)> = vec![(COL_DIGEST, 8)];

    let total_cols = main_col_hashes.len() + trailer_col_hashes.len();
    let index_width: u8 = if entry_count < 0xFF {
        1
    } else if entry_count < 0xFFFF {
        2
    } else {
        4
    };

    let encrypt_toc = crypto_opts.is_some_and(|o| o.encrypt_toc);
    let sign_toc = crypto_opts.is_some_and(|o| o.rsa_private_key.is_some());

    // Section A chunks: [1: key] (if enc), [6: signature] (if sign), [9: types].
    let mut chunk_ids: Vec<(u16, Vec<u8>)> = Vec::new();
    let mut sig_rel_in_b = 0usize;
    if encrypt_toc {
        let opts = crypto_opts.unwrap();
        let mut c1 = Vec::with_capacity(24);
        c1.extend_from_slice(&opts.chunk1_key_id.to_le_bytes());
        c1.extend_from_slice(&0x10u16.to_le_bytes());
        c1.extend_from_slice(&opts.chunk1_iv);
        c1.resize(align_up(c1.len(), 16), 0);
        chunk_ids.push((CHUNK_ID_TOC_KEY, c1));
    }
    if sign_toc {
        let mut c6 = vec![0u8; 4 + 256 + 12]; // 272 bytes (multiple of 16)
        c6[0] = 1; // scheme 1
        c6[2..4].copy_from_slice(&1u16.to_le_bytes()); // key id 1
        chunk_ids.push((CHUNK_ID_SIGNATURE, c6));
    }
    let mut c9 = Vec::with_capacity(16);
    c9.push(types_len_u8);
    c9.extend_from_slice(&types_vec);
    c9.resize(align_up(c9.len(), 16), 0);
    let c9_len = c9.len();
    chunk_ids.push((CHUNK_ID_TYPES, c9));

    let sec_a_len = align_up(chunk_ids.len() * 8, 16);
    let mut sec_b = Vec::new();
    let mut sec_a = Vec::with_capacity(sec_a_len);
    for (id, data) in &chunk_ids {
        let rel = sec_b.len();
        if *id == CHUNK_ID_SIGNATURE {
            sig_rel_in_b = rel + 4;
        }
        sec_a.extend_from_slice(&id.to_le_bytes());
        sec_a.extend_from_slice(&0u16.to_le_bytes());
        sec_a.extend_from_slice(&(rel as u32).to_le_bytes());
        sec_b.extend_from_slice(data);
    }
    sec_a.resize(sec_a_len, 0);
    let sec_b_len = align_up(sec_b.len(), 16);
    sec_b.resize(sec_b_len, 0);

    // When encrypting+signing, stream 1 covers A + B up to chunk 9 (so chunk 9 is in stream 2).
    let sec_b_tail_len = if encrypt_toc { c9_len as u32 } else { 0u32 };

    let sec_a_start = HEADER_SIZE;
    let sec_b_start = sec_a_start + sec_a_len;
    let sec_c_start = align_up(sec_b_start + sec_b_len, 16);
    let sec_c_len = total_cols * 24;
    let sec_d_start = align_up(sec_c_start + sec_c_len, index_width as usize);
    let sec_d_len = entry_count * main_col_hashes.len() * index_width as usize;
    let sec_e_start = align_up(sec_d_start + sec_d_len, 8);

    // Build main column values (Section E) and out-of-line chunk tables.
    let mut col_e_data = Vec::new();
    let mut col_e_descs: Vec<(u64, u32, u32, u16)> = Vec::new(); // (hash, count, offset, stride)
    let mut main_indices: Vec<Vec<Option<u32>>> =
        vec![vec![None; main_col_hashes.len()]; entry_count];

    let mut chunk_table_rel_base = 0usize;
    let mut chunk_table_bytes = Vec::new();
    for (ci, &(hash, stride)) in main_col_hashes.iter().enumerate() {
        let data_off = u32::try_from(col_e_data.len())
            .map_err(|_| RpfError::WriteRefused("TOC section E exceeds 4 GiB".into()))?;
        if hash == COL_CHUNKS {
            col_e_data.resize(col_e_data.len() + entry_count * 8, 0);
            col_e_descs.push((hash, entry_count as u32, data_off, stride));
            for (ei, it) in items.iter().enumerate() {
                if !it.chunks.is_empty() {
                    main_indices[ei][ci] = Some(ei as u32);
                }
            }
            chunk_table_rel_base = data_off as usize;
        } else {
            let mut val_count = 0u32;
            for (ei, it) in items.iter().enumerate() {
                match hash {
                    COL_NAME64 => {
                        col_e_data.extend_from_slice(&it.name64.to_le_bytes());
                        main_indices[ei][ci] = Some(val_count);
                        val_count += 1;
                    }
                    COL_JOAAT => {
                        if let Some(j) = it.joaat {
                            col_e_data.extend_from_slice(&j.to_le_bytes());
                            main_indices[ei][ci] = Some(val_count);
                            val_count += 1;
                        }
                    }
                    COL_LOC_24 => {
                        if !it.is_resource {
                            col_e_data.extend_from_slice(&[0u8; 24]);
                            main_indices[ei][ci] = Some(val_count);
                            val_count += 1;
                        }
                    }
                    COL_LOC_RESOURCE if it.is_resource => {
                        col_e_data.extend_from_slice(&[0u8; 20]);
                        main_indices[ei][ci] = Some(val_count);
                        val_count += 1;
                    }
                    _ => {}
                }
            }
            col_e_descs.push((hash, val_count, data_off, stride));
        }
    }

    let chunk_run_start = align_up(col_e_data.len(), 8);
    col_e_data.resize(chunk_run_start, 0);

    if has_chunks {
        for (ei, it) in items.iter().enumerate() {
            if it.chunks.is_empty() {
                continue;
            }
            let fmt = it.chunk_format.unwrap_or(3);
            let slot_off = chunk_table_rel_base + ei * 8;
            let table_off = chunk_run_start + chunk_table_bytes.len();
            let rel = u32::try_from(table_off - slot_off).map_err(|_| {
                RpfError::WriteRefused("chunk table relative offset overflow".into())
            })?;
            let chunk_count_u16 = u16::try_from(it.chunks.len()).map_err(|_| {
                RpfError::WriteRefused(format!(
                    "entry 0x{:016X} has too many chunks ({}) for u16 count",
                    it.name64,
                    it.chunks.len()
                ))
            })?;
            col_e_data[slot_off..slot_off + 4].copy_from_slice(&rel.to_le_bytes());
            col_e_data[slot_off + 4..slot_off + 6].copy_from_slice(&chunk_count_u16.to_le_bytes());
            col_e_data[slot_off + 6] = 8;
            col_e_data[slot_off + 7] = fmt;
            for ch in &it.chunks {
                chunk_table_bytes.extend_from_slice(&ch.encode(fmt)?.to_le_bytes());
            }
        }
    }
    col_e_data.extend_from_slice(&chunk_table_bytes);
    let toc_end = align_up(sec_e_start + col_e_data.len(), 16);

    // Trailer: digest column over stored bytes (already computed streamingly).
    let trailer_idx_start = toc_end;
    let trailer_idx_len = entry_count * trailer_col_hashes.len() * index_width as usize;
    let trailer_data_start = align_up(trailer_idx_start + trailer_idx_len, 8);
    let mut trailer_data = Vec::with_capacity(entry_count * 8);
    for it in items.iter() {
        trailer_data.extend_from_slice(&it.digest.to_le_bytes());
    }
    let front_size = align_up(trailer_data_start + trailer_data.len(), 16);

    // Layout payload bytes starting at 4 KiB boundary after TOC.
    let mut payload_cursor = align_up_u64(front_size as u64, 4096);
    let mut offsets = Vec::with_capacity(entry_count);
    for it in items.iter() {
        let stored_len = it.stored_len;
        if stored_len > 4096 {
            payload_cursor = align_up_u64(payload_cursor, 4096);
        } else {
            let page_rem = 4096 - (payload_cursor % 4096);
            if page_rem < stored_len {
                payload_cursor = align_up_u64(payload_cursor, 4096);
            } else {
                payload_cursor = align_up_u64(payload_cursor, 16);
            }
        }
        offsets.push(payload_cursor);
        payload_cursor = align_up_u64(
            payload_cursor
                .checked_add(stored_len)
                .ok_or_else(|| RpfError::WriteRefused("archive payload offset overflow".into()))?,
            16,
        );
    }

    // Patch location column values now that offsets are finalized.
    for (ci, &(hash, stride)) in main_col_hashes.iter().enumerate() {
        let base_off = col_e_descs[ci].2 as usize;
        for (ei, it) in items.iter().enumerate() {
            let Some(vi) = main_indices[ei][ci] else {
                continue;
            };
            let off = base_off + (vi as usize) * (stride as usize);
            match hash {
                COL_LOC_24 => {
                    let mut rec = [0u8; 24];
                    let off_s = offsets[ei] >> 4;
                    let len_s = it.stored_len >> 4;
                    if off_s > 0x00FF_FFFF_FFFF || len_s > 0x00FF_FFFF_FFFF {
                        return Err(RpfError::WriteRefused(
                            "COL_LOC_24 offset or stored length exceeds 40-bit limit".into(),
                        ));
                    }
                    let w0 = off_s;
                    let w1 = len_s;
                    let w2 = it.decoded_size & 0x0FFF_FFFF_FFFF;
                    rec[0..8].copy_from_slice(&w0.to_le_bytes());
                    rec[8..16].copy_from_slice(&w1.to_le_bytes());
                    rec[16..24].copy_from_slice(&w2.to_le_bytes());
                    rec[5] = it.type_id;
                    rec[6] = it.deflate_flag;
                    col_e_data[off..off + 24].copy_from_slice(&rec);
                }
                COL_LOC_RESOURCE => {
                    let mut rec = [0u8; 20];
                    let vw = it.virtual_word.unwrap_or(0);
                    let pw = it.physical_word.unwrap_or(0);
                    let stored_u32 = u32::try_from(it.stored_len >> 4).map_err(|_| {
                        RpfError::WriteRefused("resource stored size exceeds 64 GiB limit".into())
                    })?;
                    let off_u32 = u32::try_from(offsets[ei] >> 4).map_err(|_| {
                        RpfError::WriteRefused("resource offset exceeds 64 GiB limit".into())
                    })?;
                    rec[0..4].copy_from_slice(&vw.to_le_bytes());
                    rec[4..8].copy_from_slice(&pw.to_le_bytes());
                    rec[8..12].copy_from_slice(&stored_u32.to_le_bytes());
                    rec[12..16].copy_from_slice(&off_u32.to_le_bytes());
                    rec[16] = it.type_id;
                    rec[17] = it.deflate_flag;
                    col_e_data[off..off + 20].copy_from_slice(&rec);
                }
                _ => {}
            }
        }
    }

    // Assemble cleartext front buffer.
    let mut front = vec![0u8; front_size];
    front[sec_a_start..sec_a_start + sec_a.len()].copy_from_slice(&sec_a);
    front[sec_b_start..sec_b_start + sec_b.len()].copy_from_slice(&sec_b);

    // Section C descriptors.
    for (ci, &(hash, count, data_off, stride)) in col_e_descs.iter().enumerate() {
        let o = sec_c_start + ci * 24;
        front[o..o + 8].copy_from_slice(&hash.to_le_bytes());
        front[o + 8..o + 12].copy_from_slice(&count.to_le_bytes());
        front[o + 12..o + 16].copy_from_slice(&data_off.to_le_bytes());
        front[o + 16..o + 18].copy_from_slice(&stride.to_le_bytes());
        front[o + 18..o + 20].copy_from_slice(&0u16.to_le_bytes());
    }
    for (ti, &(hash, stride)) in trailer_col_hashes.iter().enumerate() {
        let o = sec_c_start + (main_col_hashes.len() + ti) * 24;
        front[o..o + 8].copy_from_slice(&hash.to_le_bytes());
        front[o + 8..o + 12].copy_from_slice(&(entry_count as u32).to_le_bytes());
        front[o + 12..o + 16].copy_from_slice(&0u32.to_le_bytes());
        front[o + 16..o + 18].copy_from_slice(&stride.to_le_bytes());
        front[o + 18..o + 20].copy_from_slice(&1u16.to_le_bytes());
    }

    // Section D indices.
    for (ei, row) in main_indices.iter().enumerate() {
        for (ci, val) in row.iter().enumerate() {
            let o = sec_d_start + (ei * main_col_hashes.len() + ci) * index_width as usize;
            write_index(&mut front, o, index_width, *val);
        }
    }
    front[sec_e_start..sec_e_start + col_e_data.len()].copy_from_slice(&col_e_data);

    // Trailer indices & values.
    for ei in 0..entry_count {
        let o = trailer_idx_start + ei * index_width as usize;
        write_index(&mut front, o, index_width, Some(ei as u32));
    }
    front[trailer_data_start..trailer_data_start + trailer_data.len()]
        .copy_from_slice(&trailer_data);

    // Clear bit 3 (0x08) since `type_set_hash` is 0; keep bit 0 (16-aligned sections) and bits 1..2.
    let header = Header {
        front_size: front_size as u32,
        toc_end: toc_end as u32,
        trailing_block_len: 0,
        archive_id,
        platform_tag,
        chunk_dir_count: chunk_ids.len() as u16,
        section_b_size: sec_b_len as u32,
        column_count: total_cols as u16,
        trailer_column_count: trailer_col_hashes.len() as u16,
        entry_count: entry_count as u32,
        type_set_hash: 0,
        index_width,
        flags: 0x07,
        toc_cipher: if encrypt_toc { (4 << 1) | 1 } else { 0 },
        reserved_2f: 0,
        section_b_tail_len: sec_b_tail_len,
        reserved_tail: [0u8; 12],
    };
    front[0..HEADER_SIZE].copy_from_slice(&header.to_bytes());

    // Optional encryption & signing.
    let stream1_end = sec_b_start + sec_b_len - sec_b_tail_len as usize;
    if encrypt_toc {
        let opts = crypto_opts.unwrap();
        let tables = keys
            .encrypt_tables()
            .map_err(|e| RpfError::Crypto(e.to_string()))?;
        let c1_key = keys
            .encrypt_key(opts.chunk1_key_id)
            .map_err(|e| RpfError::Crypto(e.to_string()))?;
        cbc_encrypt(
            tables,
            c1_key,
            &opts.chunk1_iv,
            &mut front[stream1_end..toc_end],
        )
        .map_err(|e| RpfError::Crypto(e.to_string()))?;
        cbc_encrypt(
            tables,
            c1_key,
            &opts.chunk1_iv,
            &mut front[toc_end..front_size],
        )
        .map_err(|e| RpfError::Crypto(e.to_string()))?;
    }

    if let Some(opts) = crypto_opts {
        if let Some(priv_key) = opts.rsa_private_key {
            let sig_off = sec_b_start + sig_rel_in_b;
            let mut inner = Sha256::new();
            inner.update(&front[0..0x10]);
            inner.update(&front[0x18..sig_off]);
            inner.update(&front[sig_off + 256..front_size]);
            let inner_digest = inner.finalize();
            let signer = SigningKey::<Sha256>::new(priv_key.clone());
            let sig = signer.sign(&inner_digest);
            front[sig_off..sig_off + 256].copy_from_slice(&sig.to_vec());
        }
    }

    if encrypt_toc {
        let opts = crypto_opts.unwrap();
        let tables = keys
            .encrypt_tables()
            .map_err(|e| RpfError::Crypto(e.to_string()))?;
        let outer_key = keys
            .encrypt_key(TOC_KEY_DEFAULT)
            .map_err(|e| RpfError::Crypto(e.to_string()))?;
        cbc_encrypt(
            tables,
            outer_key,
            &opts.outer_iv,
            &mut front[sec_a_start..stream1_end],
        )
        .map_err(|e| RpfError::Crypto(e.to_string()))?;
    }

    let _ = profile;
    Ok((front, offsets, payload_cursor))
}

fn write_index(buf: &mut [u8], off: usize, width: u8, val: Option<u32>) {
    match width {
        1 => buf[off] = val.map(|v| v as u8).unwrap_or(0xFF),
        2 => {
            let v = val.map(|v| v as u16).unwrap_or(0xFFFF);
            buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
        }
        4 => {
            let v = val.unwrap_or(0xFFFF_FFFF);
            buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::name64;
    use crate::verify::{compute_entry_stored_digest_streaming, verify_archive};
    use tempfile::tempdir;
    use vicevi_crypto::NoKeyProvider;

    #[test]
    fn streaming_rebuild_clears_sort_flag_and_verifies_digest() {
        let h1 = name64("alpha.txt");
        let h2 = name64("beta.txt");
        let p1 = b"hello world alpha".to_vec();
        let p2 = b"hello world beta untouched!".to_vec();
        let (s1, c1) = encode_chunks(&p1, 3, 0x1_0000).unwrap();
        let (s2, c2) = encode_chunks(&p2, 3, 0x1_0000).unwrap();

        let bytes = build_rpf9_bytes(
            1,
            0x7A00,
            vec![
                WriteItem {
                    name64: h1,
                    joaat: None,
                    type_id: 0xFF,
                    deflate_flag: 0,
                    is_resource: false,
                    virtual_word: None,
                    physical_word: None,
                    decoded_size: p1.len() as u64,
                    stored_bytes: s1,
                    chunk_format: Some(3),
                    chunks: c1,
                },
                WriteItem {
                    name64: h2,
                    joaat: None,
                    type_id: 0xFF,
                    deflate_flag: 0,
                    is_resource: false,
                    virtual_word: None,
                    physical_word: None,
                    decoded_size: p2.len() as u64,
                    stored_bytes: s2,
                    chunk_format: Some(3),
                    chunks: c2,
                },
            ],
            &NoKeyProvider,
            None,
        )
        .unwrap();

        let arch = Archive::open_bytes(bytes, "test.rpf", &NoKeyProvider).unwrap();
        assert_eq!(arch.header().flags & 0x08, 0);
        assert_eq!(arch.header().type_set_hash, 0);

        for e in arch.entries() {
            assert_eq!(
                Some(compute_entry_stored_digest_streaming(&arch, e).unwrap()),
                e.digest
            );
        }

        let dir = tempdir().unwrap();
        let out_path = dir.path().join("rebuilt.rpf");
        let edit = ArchiveEdit {
            name64: h1,
            joaat: None,
            type_id: Some(0xFF),
            payload: b"replaced alpha payload!".to_vec(),
            new_virtual_size: None,
            allow_add: false,
        };
        rebuild_archive(&arch, &[edit], &out_path, &NoKeyProvider, None).unwrap();

        let reopened = Archive::open_file(&out_path, &NoKeyProvider).unwrap();
        assert!(verify_archive(&reopened, &NoKeyProvider, true).is_ok());
        let e2 = reopened.find_entry_by_name64(h2).unwrap();
        assert_eq!(reopened.read_entry(e2, &NoKeyProvider).unwrap(), p2);
    }

    #[test]
    fn check_edits_refuses_unpreserved_columns_chunks_and_cipher() {
        let h1 = name64("alpha.txt");
        let p1 = b"alpha".to_vec();
        let (s1, c1) = encode_chunks(&p1, 3, 0x1_0000).unwrap();
        let bytes = build_rpf9_bytes(
            1,
            0x7A00,
            vec![WriteItem {
                name64: h1,
                joaat: None,
                type_id: 0xFF,
                deflate_flag: 0,
                is_resource: false,
                virtual_word: None,
                physical_word: None,
                decoded_size: p1.len() as u64,
                stored_bytes: s1,
                chunk_format: Some(3),
                chunks: c1,
            }],
            &NoKeyProvider,
            None,
        )
        .unwrap();

        let mut arch = Archive::open_bytes(bytes, "retail.rpf", &NoKeyProvider).unwrap();
        arch.toc.has_cipher_column = true;
        arch.toc.has_array_columns = true;
        arch.toc.has_extra_inline_columns = true;
        arch.toc.has_group_tag_column = true;
        arch.toc.unpreserved_section_b_chunks = vec![3, 11];
        let plan = check_edits(&arch, &[]);
        assert!(!plan.can_rebuild);
        assert_eq!(plan.refusals.len(), 5);
    }

    #[test]
    fn format3_reader_uses_explicit_chunk_offset() {
        let h1 = name64("padded.bin");
        let c1_data = b"FIRST_CHUNK_DATA".to_vec();
        let c2_data = b"SECOND_CHUNK_END".to_vec();
        // Insert a 16-byte gap between chunk 0 (offset 0) and chunk 1 (offset 32).
        let mut stored = Vec::new();
        stored.extend_from_slice(&c1_data);
        stored.extend_from_slice(&[0xAAu8; 16]);
        stored.extend_from_slice(&c2_data);

        let chunks = vec![
            ChunkDesc {
                stored_size: 16,
                pad: 0,
                decoded_size: 16,
                codec: CHUNK_CODEC_STORED,
                offset: 0,
            },
            ChunkDesc {
                stored_size: 16,
                pad: 0,
                decoded_size: 16,
                codec: CHUNK_CODEC_STORED,
                offset: 32,
            },
        ];
        let bytes = build_rpf9_bytes(
            1,
            0x7A00,
            vec![WriteItem {
                name64: h1,
                joaat: None,
                type_id: 0xFF,
                deflate_flag: 0,
                is_resource: false,
                virtual_word: None,
                physical_word: None,
                decoded_size: 32,
                stored_bytes: stored,
                chunk_format: Some(3),
                chunks,
            }],
            &NoKeyProvider,
            None,
        )
        .unwrap();
        let arch = Archive::open_bytes(bytes, "fmt3.rpf", &NoKeyProvider).unwrap();
        let entry = arch.find_entry_by_name64(h1).unwrap();
        let decoded = arch.read_entry(entry, &NoKeyProvider).unwrap();
        assert_eq!(&decoded[..16], &c1_data[..]);
        assert_eq!(&decoded[16..], &c2_data[..]);
    }
}
