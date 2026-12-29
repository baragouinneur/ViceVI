//! Clean-room RPF9 (`9FPR`) container reader, verifier, in-place patcher, and rebuilder.
//! Built strictly from verified public specifications with zero embedded keys or game data.

pub mod chunks;
pub mod hash;
pub mod header;
pub mod read;
pub mod source;
pub mod toc;
pub mod verify;
pub mod write;

pub use chunks::{
    resource_memory_blocks, ChunkDesc, LooseResourceHeader, CHUNK_CODEC_STORED, CHUNK_CODEC_ZLIB,
    RESOURCE_LEAD_BYTES,
};
pub use hash::{entry_stored_digest, joaat, joaat_raw, murmur3_x64_128_lo64, name64, DigestHasher};
pub use header::{Header, HEADER_SIZE, RPF9_MAGIC};
pub use read::Archive;
pub use source::{ArchiveSource, FileSource, MemorySource, SubSliceSource};
pub use toc::{
    Entry, EntryLocation, ParsedToc, PreservedArrayColumn, PreservedArraySlot,
    PreservedInlineColumn, PreservedSectionBChunk, RawColumnSample, SectionBChunkSummary,
    StorageForm,
};
pub use verify::{verify_archive, verify_resource_placement, VerifyIssue, VerifyReport};
pub use write::{
    build_rpf9_bytes, check_edits, encode_chunks, encode_resource_payload, patch_in_place,
    rebuild_archive, ArchiveEdit, EditPlan, EditPlanEntry, PreservedTocExtras,
    RebuildCryptoOptions, WriteItem,
};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum RpfError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid RPF9 magic (expected 9FPR)")]
    InvalidMagic,
    #[error("invalid header: {0}")]
    InvalidHeader(String),
    #[error("truncated TOC at offset 0x{0:X}")]
    TruncatedToc(usize),
    #[error("corrupt TOC: {0}")]
    CorruptToc(String),
    #[error("corrupt chunk: {0}")]
    CorruptChunk(String),
    #[error("bounds error: {0}")]
    Bounds(String),
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("decompress error: {0}")]
    Decompress(String),
    #[error("entry 0x{0:016X} is not a nested RPF9 archive")]
    NotNestedArchive(u64),
    #[error("write refused: {0}")]
    WriteRefused(String),
}

pub type RpfResult<T> = Result<T, RpfError>;
