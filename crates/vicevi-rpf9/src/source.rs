//! Lazy positioned I/O sources so 200 GB+ archives are never loaded into RAM.

use crate::{RpfError, RpfResult};
use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::Arc;

/// Thread-safe positioned read interface backing `Archive`.
pub trait ArchiveSource: Send + Sync {
    fn len(&self) -> u64;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> RpfResult<()>;

    fn read_vec_at(&self, offset: u64, len: usize) -> RpfResult<Vec<u8>> {
        let end = offset
            .checked_add(len as u64)
            .ok_or_else(|| RpfError::Bounds(format!("offset {offset} + len {len} overflows u64")))?;
        if end > self.len() {
            return Err(RpfError::Bounds(format!(
                "read [{offset}..{end}) exceeds archive length {}",
                self.len()
            )));
        }
        let mut buf = Vec::new();
        buf.try_reserve_exact(len)
            .map_err(|e| RpfError::Bounds(format!("allocation refused ({len} bytes): {e}")))?;
        buf.resize(len, 0);
        self.read_exact_at(offset, &mut buf)?;
        Ok(buf)
    }
}

/// File-backed source using OS positioned reads (`pread` on Unix, `seek_read` on Windows).
#[derive(Debug)]
pub struct FileSource {
    file: File,
    len: u64,
}

impl FileSource {
    pub fn open(path: &Path) -> RpfResult<Self> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        Ok(Self { file, len })
    }
}

impl ArchiveSource for FileSource {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_exact_at(&self, offset: u64, mut buf: &mut [u8]) -> RpfResult<()> {
        let end = offset
            .checked_add(buf.len() as u64)
            .ok_or_else(|| RpfError::Bounds("positioned read overflow".into()))?;
        if end > self.len {
            return Err(RpfError::Bounds(format!(
                "read [{offset}..{end}) exceeds file length {}",
                self.len
            )));
        }
        let mut pos = offset;
        while !buf.is_empty() {
            #[cfg(unix)]
            let read_n = {
                use std::os::unix::fs::FileExt;
                self.file.read_at(buf, pos)?
            };
            #[cfg(windows)]
            let read_n = {
                use std::os::windows::fs::FileExt;
                self.file.seek_read(buf, pos)?
            };
            if read_n == 0 {
                return Err(RpfError::Io(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!("unexpected EOF at offset {pos}"),
                )));
            }
            pos += read_n as u64;
            buf = &mut buf[read_n..];
        }
        Ok(())
    }
}

/// Zero-copy sub-range view used for opening nested `.rpf` archives in place.
#[derive(Clone)]
pub struct SubSliceSource {
    parent: Arc<dyn ArchiveSource>,
    base_offset: u64,
    len: u64,
}

impl SubSliceSource {
    pub fn new(parent: Arc<dyn ArchiveSource>, base_offset: u64, len: u64) -> RpfResult<Self> {
        let end = base_offset
            .checked_add(len)
            .ok_or_else(|| RpfError::Bounds("nested archive range overflow".into()))?;
        if end > parent.len() {
            return Err(RpfError::Bounds(format!(
                "nested archive [{base_offset}..{end}) exceeds parent length {}",
                parent.len()
            )));
        }
        Ok(Self {
            parent,
            base_offset,
            len,
        })
    }
}

impl ArchiveSource for SubSliceSource {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> RpfResult<()> {
        let end = offset
            .checked_add(buf.len() as u64)
            .ok_or_else(|| RpfError::Bounds("sub-slice read overflow".into()))?;
        if end > self.len {
            return Err(RpfError::Bounds(format!(
                "sub-slice read [{offset}..{end}) exceeds nested length {}",
                self.len
            )));
        }
        self.parent.read_exact_at(self.base_offset + offset, buf)
    }
}

/// In-memory source used for synthetic fixtures and unit tests.
#[derive(Clone, Debug)]
pub struct MemorySource {
    data: Arc<[u8]>,
}

impl MemorySource {
    pub fn new(data: Vec<u8>) -> Self {
        Self {
            data: Arc::from(data.into_boxed_slice()),
        }
    }
}

impl ArchiveSource for MemorySource {
    fn len(&self) -> u64 {
        self.data.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> RpfResult<()> {
        let start = usize::try_from(offset)
            .map_err(|_| RpfError::Bounds("memory offset overflow".into()))?;
        let end = start
            .checked_add(buf.len())
            .ok_or_else(|| RpfError::Bounds("memory read overflow".into()))?;
        let slice = self
            .data
            .get(start..end)
            .ok_or_else(|| RpfError::Bounds(format!("memory read [{start}..{end}) out of bounds")))?;
        buf.copy_from_slice(slice);
        Ok(())
    }
}
