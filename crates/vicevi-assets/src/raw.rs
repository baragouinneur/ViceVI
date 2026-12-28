//! Transparent `UnverifiedRaw` fallback inspector: metadata, entropy, magic sniff, SHA-256, and hex dump.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawInspection {
    pub total_size: u64,
    pub sha256: String,
    pub magic_ascii: String,
    pub magic_hex: String,
    pub entropy_bits_per_byte: f32,
    pub page_offset: u64,
    pub page_len: usize,
    pub hex_lines: Vec<String>,
    pub reason: String,
}

/// Inspect a byte slice starting at `page_offset` with formatted hex lines.
pub fn inspect_raw(
    data: &[u8],
    total_size: u64,
    page_offset: u64,
    max_bytes: usize,
    reason: impl Into<String>,
) -> RawInspection {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let sha256 = hex::encode(hasher.finalize());

    let magic_len = data.len().min(16);
    let magic_hex = hex::encode(&data[..magic_len]);
    let magic_ascii: String = data[..magic_len]
        .iter()
        .map(|&b| {
            if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '.'
            }
        })
        .collect();

    let entropy = shannon_entropy(data);
    let start = (page_offset as usize).min(data.len());
    let end = start.saturating_add(max_bytes).min(data.len());
    let slice = &data[start..end];
    let hex_lines = format_hex_lines(slice, page_offset);

    RawInspection {
        total_size,
        sha256,
        magic_ascii,
        magic_hex,
        entropy_bits_per_byte: entropy,
        page_offset,
        page_len: slice.len(),
        hex_lines,
        reason: reason.into(),
    }
}

pub fn format_hex_lines(data: &[u8], base_offset: u64) -> Vec<String> {
    let mut lines = Vec::with_capacity(data.len().div_ceil(16));
    for (i, chunk) in data.chunks(16).enumerate() {
        let off = base_offset + (i * 16) as u64;
        let mut hex_part = String::with_capacity(48);
        for j in 0..16 {
            if j == 8 {
                hex_part.push(' ');
            }
            if j < chunk.len() {
                hex_part.push_str(&format!("{:02x} ", chunk[j]));
            } else {
                hex_part.push_str("   ");
            }
        }
        let ascii: String = chunk
            .iter()
            .map(|&b| {
                if (0x20..=0x7E).contains(&b) {
                    b as char
                } else {
                    '.'
                }
            })
            .collect();
        lines.push(format!("{off:08x}  {hex_part} |{ascii}|"));
    }
    lines
}

pub fn shannon_entropy(data: &[u8]) -> f32 {
    if data.is_empty() {
        return 0.0;
    }
    let mut counts = [0u64; 256];
    for &b in data {
        counts[b as usize] += 1;
    }
    let total = data.len() as f64;
    let mut ent = 0.0f64;
    for &c in &counts {
        if c > 0 {
            let p = c as f64 / total;
            ent -= p * p.log2();
        }
    }
    ent as f32
}
