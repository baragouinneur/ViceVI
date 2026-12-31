//! Lazy RPF9 archive reader supporting all 4 storage forms, striped CTR, and nested archives.

use crate::chunks::{CHUNK_CODEC_STORED, CHUNK_CODEC_ZLIB, RESOURCE_LEAD_BYTES};
use crate::header::{Header, HEADER_SIZE};
use crate::source::{ArchiveSource, FileSource, MemorySource, SubSliceSource};
use crate::toc::{parse_toc, Entry, ParsedToc, StorageForm};
use crate::{RpfError, RpfResult};
use flate2::read::{DeflateDecoder, ZlibDecoder};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use vicevi_crypto::{ctr_stripes, KeyProvider};

/// An open RPF9 archive backed by lazy positioned I/O.
pub struct Archive {
    pub source: Arc<dyn ArchiveSource>,
    pub toc: ParsedToc,
    pub path_label: String,
}

impl Archive {
    /// Open an RPF9 archive file on disk without loading its payloads into RAM.
    pub fn open_file(path: &Path, keys: &dyn KeyProvider) -> RpfResult<Self> {
        let src = Arc::new(FileSource::open(path)?);
        Self::open_source(src, path.display().to_string(), keys)
    }

    /// Open an RPF9 archive from an in-memory byte vector (for synthetic tests).
    pub fn open_bytes(
        bytes: Vec<u8>,
        label: impl Into<String>,
        keys: &dyn KeyProvider,
    ) -> RpfResult<Self> {
        let src = Arc::new(MemorySource::new(bytes));
        Self::open_source(src, label.into(), keys)
    }

    /// Open an RPF9 archive from any `ArchiveSource`.
    pub fn open_source(
        source: Arc<dyn ArchiveSource>,
        label: impl Into<String>,
        keys: &dyn KeyProvider,
    ) -> RpfResult<Self> {
        if source.len() < HEADER_SIZE as u64 {
            return Err(RpfError::InvalidHeader(format!(
                "file too small ({} bytes) for 64-byte RPF9 header",
                source.len()
            )));
        }
        let header_bytes = source.read_vec_at(0, HEADER_SIZE)?;
        let header = Header::parse(&header_bytes)?;
        if header.front_size as u64 > source.len() {
            return Err(RpfError::InvalidHeader(format!(
                "front_size ({}) exceeds archive length ({})",
                header.front_size,
                source.len()
            )));
        }
        let front = source.read_vec_at(0, header.front_size as usize)?;
        let toc = parse_toc(&header, &front, keys)?;
        Ok(Self {
            source,
            toc,
            path_label: label.into(),
        })
    }

    pub fn header(&self) -> &Header {
        &self.toc.header
    }

    pub fn entries(&self) -> &[Entry] {
        &self.toc.entries
    }

    pub fn find_entry_by_name64(&self, hash: u64) -> Option<&Entry> {
        self.toc.entries.iter().find(|e| e.name64 == hash)
    }

    pub fn find_entry_by_joaat(&self, hash: u32) -> Option<&Entry> {
        self.toc.entries.iter().find(|e| e.joaat == Some(hash))
    }

    /// Open a nested `.rpf` entry zero-copy in place via `SubSliceSource`.
    pub fn open_nested(&self, entry: &Entry, keys: &dyn KeyProvider) -> RpfResult<Self> {
        if !entry.is_nested_rpf() {
            return Err(RpfError::NotNestedArchive(entry.name64));
        }
        if entry.cipher.is_some() || !entry.chunks.is_empty() || entry.location.deflate_flag == 1 {
            return Err(RpfError::Crypto(
                "encrypted/compressed nested RPF9 cannot be opened zero-copy".into(),
            ));
        }
        let sub = Arc::new(SubSliceSource::new(
            Arc::clone(&self.source),
            entry.location.offset,
            entry.location.decoded_size,
        )?);
        Self::open_source(
            sub,
            format!("{}/0x{:016x}.rpf", self.path_label, entry.name64),
            keys,
        )
    }

    /// Read raw stored bytes of an entry exactly as stored on disk (including lead bytes & padding).
    pub fn read_raw_stored(&self, entry: &Entry) -> RpfResult<Vec<u8>> {
        if entry.location.stored_size > MAX_STORED_ENTRY_BYTES {
            return Err(RpfError::Bounds(format!(
                "stored_size ({}) exceeds maximum allowed ({MAX_STORED_ENTRY_BYTES})",
                entry.location.stored_size
            )));
        }
        let len = usize::try_from(entry.location.stored_size)
            .map_err(|_| RpfError::Bounds("stored size exceeds usize".into()))?;
        self.source.read_vec_at(entry.location.offset, len)
    }

    /// Read a bounded slice of raw stored bytes (used by the Raw/Hex inspector).
    pub fn read_raw_slice(
        &self,
        entry: &Entry,
        rel_offset: u64,
        max_len: usize,
    ) -> RpfResult<Vec<u8>> {
        if rel_offset >= entry.location.stored_size {
            return Ok(Vec::new());
        }
        let avail = (entry.location.stored_size - rel_offset) as usize;
        let to_read = avail.min(max_len);
        self.source
            .read_vec_at(entry.location.offset + rel_offset, to_read)
    }

    /// Decode an entry's full payload according to its storage form (resource, chunked, raw, deflate),
    /// applying striped AES-256-CTR decryption when present.
    pub fn read_entry(&self, entry: &Entry, keys: &dyn KeyProvider) -> RpfResult<Vec<u8>> {
        if entry.location.stored_size > MAX_STORED_ENTRY_BYTES {
            return Err(RpfError::Bounds(format!(
                "stored_size ({}) exceeds maximum allowed ({MAX_STORED_ENTRY_BYTES})",
                entry.location.stored_size
            )));
        }
        let stored_len = usize::try_from(entry.location.stored_size)
            .map_err(|_| RpfError::Bounds("stored_size exceeds usize".into()))?;
        let mut stored = self.source.read_vec_at(entry.location.offset, stored_len)?;

        // Resources always carry 16 zero lead bytes ahead of their chunk stream.
        let payload_bytes: &mut [u8] = match entry.storage_form() {
            StorageForm::Resource => {
                if stored.len() < RESOURCE_LEAD_BYTES {
                    return Err(RpfError::CorruptChunk(
                        "resource shorter than 16 lead bytes".into(),
                    ));
                }
                if stored[..RESOURCE_LEAD_BYTES].iter().any(|&b| b != 0) {
                    return Err(RpfError::CorruptChunk(
                        "resource 16-byte lead padding is non-zero".into(),
                    ));
                }
                &mut stored[RESOURCE_LEAD_BYTES..]
            }
            _ => &mut stored[..],
        };

        // Apply striped AES-256-CTR decryption if entry carries a file cipher column.
        if let Some(ref cipher) = entry.cipher {
            if cipher.alg != 0x11 {
                return Err(RpfError::Crypto(format!(
                    "unsupported file cipher alg 0x{:04X}",
                    cipher.alg
                )));
            }
            let enc_key = keys
                .encrypt_key(cipher.key_id)
                .map_err(|e| RpfError::Crypto(e.to_string()))?;
            let storage_form = entry.storage_form();
            let validate_enc = |cand: &vicevi_crypto::TableSet| -> bool {
                const MAX_PROBE_BYTES: usize = 2 * 1024 * 1024;
                if payload_bytes.len() > MAX_PROBE_BYTES {
                    return false;
                }
                match storage_form {
                    StorageForm::Resource | StorageForm::ChunkedFile => {
                        let use_explicit_offset = entry.chunk_format == Some(3);
                        let mut cursor = 0usize;
                        let mut found_chunk = None;
                        for ch in &entry.chunks {
                            let start = if use_explicit_offset {
                                match usize::try_from(ch.offset) {
                                    Ok(v) => v,
                                    Err(_) => return false,
                                }
                            } else {
                                cursor
                            };
                            let Some(end) = start.checked_add(ch.stored_size as usize) else {
                                return false;
                            };
                            if ch.codec == CHUNK_CODEC_ZLIB && end <= payload_bytes.len() {
                                found_chunk = Some((start, end, ch.decoded_size));
                                break;
                            }
                            let Some(next) = start.checked_add(ch.aligned_total() as usize) else {
                                return false;
                            };
                            cursor = next;
                        }
                        let Some((start, end, decoded_size)) = found_chunk else {
                            return false;
                        };
                        let mut trial = payload_bytes.to_vec();
                        ctr_stripes(cand, enc_key, cipher, &mut trial);
                        let dec = ZlibDecoder::new(&trial[start..end]);
                        read_bounded(dec, decoded_size as u64, "ctr probe")
                            .is_ok_and(|out| out.len() == decoded_size as usize)
                    }
                    StorageForm::RawDeflate => {
                        let cap = if entry.location.decoded_size > 0 {
                            entry
                                .location
                                .decoded_size
                                .min(MAX_DECOMPRESSED_ENTRY_BYTES)
                        } else {
                            MAX_PROBE_BYTES as u64
                        };
                        let mut trial = payload_bytes.to_vec();
                        ctr_stripes(cand, enc_key, cipher, &mut trial);
                        let dec = DeflateDecoder::new(&trial[..]);
                        read_bounded(dec, cap, "ctr probe").is_ok()
                    }
                    StorageForm::RawFile => false,
                }
            };
            let enc_tables = keys
                .resolve_encrypt_tables(&validate_enc)
                .map_err(|e| RpfError::Crypto(e.to_string()))?;
            ctr_stripes(enc_tables, enc_key, cipher, payload_bytes);
        }

        match entry.storage_form() {
            StorageForm::RawFile => {
                let want = usize::try_from(entry.location.decoded_size)
                    .map_err(|_| RpfError::Bounds("decoded_size exceeds usize".into()))?;
                if payload_bytes.len() < want {
                    return Err(RpfError::Bounds(format!(
                        "raw entry shorter than decoded size ({} < {want})",
                        payload_bytes.len()
                    )));
                }
                Ok(payload_bytes[..want].to_vec())
            }
            StorageForm::RawDeflate => {
                let cap = if entry.location.decoded_size > 0 {
                    entry
                        .location
                        .decoded_size
                        .min(MAX_DECOMPRESSED_ENTRY_BYTES)
                } else {
                    MAX_DECOMPRESSED_ENTRY_BYTES
                };
                let dec = DeflateDecoder::new(&payload_bytes[..]);
                read_bounded(dec, cap, "raw deflate")
            }
            StorageForm::Resource | StorageForm::ChunkedFile => {
                let mut out = Vec::with_capacity(
                    usize::try_from(entry.location.decoded_size)
                        .unwrap_or(0)
                        .min(64 * 1024 * 1024),
                );
                let mut cursor = 0usize;
                let use_explicit_offset = entry.chunk_format == Some(3);
                for (i, ch) in entry.chunks.iter().enumerate() {
                    let start = if use_explicit_offset {
                        usize::try_from(ch.offset).map_err(|_| {
                            RpfError::CorruptChunk(format!("chunk {i} explicit offset overflow"))
                        })?
                    } else {
                        cursor
                    };
                    let end = start.checked_add(ch.stored_size as usize).ok_or_else(|| {
                        RpfError::CorruptChunk(format!("chunk {i} offset overflow"))
                    })?;
                    let slice = payload_bytes.get(start..end).ok_or_else(|| {
                        RpfError::CorruptChunk(format!(
                            "chunk {i} [{start}..{end}) outside payload ({})",
                            payload_bytes.len()
                        ))
                    })?;
                    let remaining = MAX_DECOMPRESSED_ENTRY_BYTES.saturating_sub(out.len() as u64);
                    match ch.codec {
                        CHUNK_CODEC_STORED => {
                            if (slice.len() as u64) > remaining {
                                return Err(RpfError::Decompress(format!(
                                    "chunk {i} exceeds maximum entry size of {MAX_DECOMPRESSED_ENTRY_BYTES} bytes"
                                )));
                            }
                            out.extend_from_slice(slice);
                        }
                        CHUNK_CODEC_ZLIB => {
                            let expected = ch.decoded_size as u64;
                            if expected > remaining {
                                return Err(RpfError::Decompress(format!(
                                    "chunk {i} declared size {expected} exceeds remaining entry budget {remaining}"
                                )));
                            }
                            let dec = ZlibDecoder::new(slice);
                            let chunk_out =
                                read_bounded(dec, expected, &format!("chunk {i} zlib"))?;
                            if chunk_out.len() != ch.decoded_size as usize {
                                return Err(RpfError::Decompress(format!(
                                    "chunk {i} decoded size mismatch: got {}, expected {}",
                                    chunk_out.len(),
                                    ch.decoded_size
                                )));
                            }
                            out.extend_from_slice(&chunk_out);
                        }
                        other => {
                            return Err(RpfError::Decompress(format!(
                                "chunk {i} unsupported codec {other}"
                            )));
                        }
                    }
                    cursor = start
                        .checked_add(ch.aligned_total() as usize)
                        .ok_or_else(|| RpfError::CorruptChunk("chunk cursor overflow".into()))?;
                }
                Ok(out)
            }
        }
    }
}

/// Hard upper bound on any single stored entry allocation read into memory (2 GiB).
pub const MAX_STORED_ENTRY_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Hard upper bound on any single decompressed RPF9 entry (512 MiB) to stop zip/zlib bombs.
pub const MAX_DECOMPRESSED_ENTRY_BYTES: u64 = 512 * 1024 * 1024;

fn read_bounded<R: Read>(reader: R, max_bytes: u64, context: &str) -> RpfResult<Vec<u8>> {
    let mut out = Vec::new();
    let limit = max_bytes.saturating_add(1);
    reader
        .take(limit)
        .read_to_end(&mut out)
        .map_err(|e| RpfError::Decompress(format!("{context} failed: {e}")))?;
    if (out.len() as u64) > max_bytes {
        return Err(RpfError::Decompress(format!(
            "{context} exceeded maximum allowed decoded size of {max_bytes} bytes"
        )));
    }
    Ok(out)
}

#[cfg(test)]
mod security_tests {
    use super::*;
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;

    #[test]
    fn read_bounded_rejects_decompression_bomb() {
        // Compress 256 KiB of zeros (~300 bytes compressed) and enforce a 4 KiB cap.
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
        enc.write_all(&vec![0u8; 256 * 1024]).unwrap();
        let compressed = enc.finish().unwrap();
        assert!(compressed.len() < 1024);

        let dec = ZlibDecoder::new(&compressed[..]);
        let err = read_bounded(dec, 4096, "test bomb").unwrap_err();
        assert!(err
            .to_string()
            .contains("exceeded maximum allowed decoded size"));
    }
}
