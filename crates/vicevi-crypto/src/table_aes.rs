//! Table-form AES-256 block cipher matching RPF9's expanded key blob format.
//!
//! Layout per public `FORMAT.md`:
//! - Static `TableSet`: 16 x 256 input-byte S-boxes (4,096 B) + 16 x 1,024 T-tables (16,384 B)
//!   = 20,480 bytes total (`tables.bin` layout).
//! - Per-key `KeyBlob` (4,340 bytes):
//!   - `+0x00`: `u32` magic (`0x4E3B9B8E` decrypt, `0x2718CE5D` encrypt)
//!   - `+0x04`: 60 x `u32` round-key words (240 bytes)
//!   - `+0xF4`: 16 x 256 `u8` last-round output tables (4,096 bytes)
//!
//! Zero game tables or keys are included. Synthetic tests construct standard AES-256
//! tables/blobs in memory and verify bit-exact equivalence with the `aes` crate.

use crate::{CryptoError, CryptoResult};
use std::sync::OnceLock;

pub const KEY_MAGIC_DECRYPT: u32 = 0x4E3B_9B8E;
pub const KEY_MAGIC_ENCRYPT: u32 = 0x2718_CE5D;
pub const KEY_BLOB_SIZE: usize = 4 + 60 * 4 + 16 * 256; // 4,340 bytes
pub const TABLE_SET_SIZE: usize = 16 * 256 + 16 * 256 * 4; // 20,480 bytes

/// Standard FIPS-197 AES forward S-box.
const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

/// Standard FIPS-197 AES inverse S-box.
const INV_SBOX: [u8; 256] = [
    0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3, 0xd7, 0xfb,
    0x7c, 0xe3, 0x39, 0x82, 0x9b, 0x2f, 0xff, 0x87, 0x34, 0x8e, 0x43, 0x44, 0xc4, 0xde, 0xe9, 0xcb,
    0x54, 0x7b, 0x94, 0x32, 0xa6, 0xc2, 0x23, 0x3d, 0xee, 0x4c, 0x95, 0x0b, 0x42, 0xfa, 0xc3, 0x4e,
    0x08, 0x2e, 0xa1, 0x66, 0x28, 0xd9, 0x24, 0xb2, 0x76, 0x5b, 0xa2, 0x49, 0x6d, 0x8b, 0xd1, 0x25,
    0x72, 0xf8, 0xf6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xd4, 0xa4, 0x5c, 0xcc, 0x5d, 0x65, 0xb6, 0x92,
    0x6c, 0x70, 0x48, 0x50, 0xfd, 0xed, 0xb9, 0xda, 0x5e, 0x15, 0x46, 0x57, 0xa7, 0x8d, 0x9d, 0x84,
    0x90, 0xd8, 0xab, 0x00, 0x8c, 0xbc, 0xd3, 0x0a, 0xf7, 0xe4, 0x58, 0x05, 0xb8, 0xb3, 0x45, 0x06,
    0xd0, 0x2c, 0x1e, 0x8f, 0xca, 0x3f, 0x0f, 0x02, 0xc1, 0xaf, 0xbd, 0x03, 0x01, 0x13, 0x8a, 0x6b,
    0x3a, 0x91, 0x11, 0x41, 0x4f, 0x67, 0xdc, 0xea, 0x97, 0xf2, 0xcf, 0xce, 0xf0, 0xb4, 0xe6, 0x73,
    0x96, 0xac, 0x74, 0x22, 0xe7, 0xad, 0x35, 0x85, 0xe2, 0xf9, 0x37, 0xe8, 0x1c, 0x75, 0xdf, 0x6e,
    0x47, 0xf1, 0x1a, 0x71, 0x1d, 0x29, 0xc5, 0x89, 0x6f, 0xb7, 0x62, 0x0e, 0xaa, 0x18, 0xbe, 0x1b,
    0xfc, 0x56, 0x3e, 0x4b, 0xc6, 0xd2, 0x79, 0x20, 0x9a, 0xdb, 0xc0, 0xfe, 0x78, 0xcd, 0x5a, 0xf4,
    0x1f, 0xdd, 0xa8, 0x33, 0x88, 0x07, 0xc7, 0x31, 0xb1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xec, 0x5f,
    0x60, 0x51, 0x7f, 0xa9, 0x19, 0xb5, 0x4a, 0x0d, 0x2d, 0xe5, 0x7a, 0x9f, 0x93, 0xc9, 0x9c, 0xef,
    0xa0, 0xe0, 0x3b, 0x4d, 0xae, 0x2a, 0xf5, 0xb0, 0xc8, 0xeb, 0xbb, 0x3c, 0x83, 0x53, 0x99, 0x61,
    0x17, 0x2b, 0x04, 0x7e, 0xba, 0x77, 0xd6, 0x26, 0xe1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0c, 0x7d,
];

const RCON: [u8; 8] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80];

#[inline]
fn xtime(x: u8) -> u8 {
    (x << 1) ^ if (x & 0x80) != 0 { 0x1b } else { 0x00 }
}

#[inline]
fn gmul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    p
}

fn expand_aes256_round_keys(key: &[u8; 32]) -> [u32; 60] {
    let mut w = [0u32; 60];
    for i in 0..8 {
        w[i] = u32::from_le_bytes([key[4 * i], key[4 * i + 1], key[4 * i + 2], key[4 * i + 3]]);
    }
    for i in 8..60 {
        let mut temp = w[i - 1];
        if i % 8 == 0 {
            let b = temp.to_le_bytes();
            let sub = [
                SBOX[b[1] as usize],
                SBOX[b[2] as usize],
                SBOX[b[3] as usize],
                SBOX[b[0] as usize],
            ];
            temp = u32::from_le_bytes(sub) ^ (RCON[(i / 8) - 1] as u32);
        } else if i % 8 == 4 {
            let b = temp.to_le_bytes();
            temp = u32::from_le_bytes([
                SBOX[b[0] as usize],
                SBOX[b[1] as usize],
                SBOX[b[2] as usize],
                SBOX[b[3] as usize],
            ]);
        }
        w[i] = w[i - 8] ^ temp;
    }
    w
}

/// Static 16x256 input tables + 16x256 T-tables (20,480 bytes total).
#[derive(Clone, Debug)]
pub struct TableSet {
    /// Input substitution tables: `input[byte_idx][val]`.
    pub input: [[u8; 256]; 16],
    /// Column-mixing T-tables (little-endian words): `t[byte_idx][val]`.
    /// For each column `c = byte_idx / 4`, row `r = byte_idx % 4`, the word mixes byte `val`
    /// into all four rows of the column in round order.
    pub t: [[u32; 256]; 16],
}

impl TableSet {
    /// Parse a 20,480-byte raw table set (4,096 B input S-boxes + 16,384 B T-tables).
    pub fn from_bytes(bytes: &[u8]) -> CryptoResult<Self> {
        if bytes.len() != TABLE_SET_SIZE {
            return Err(CryptoError::InvalidTableSet(format!(
                "expected {TABLE_SET_SIZE} bytes, got {}",
                bytes.len()
            )));
        }
        let mut input = [[0u8; 256]; 16];
        for (i, row) in input.iter_mut().enumerate() {
            let start = i * 256;
            row.copy_from_slice(&bytes[start..start + 256]);
        }
        let mut t = [[0u32; 256]; 16];
        let t_base = 16 * 256;
        for (i, row) in t.iter_mut().enumerate() {
            for (v, cell) in row.iter_mut().enumerate() {
                let off = t_base + (i * 256 + v) * 4;
                *cell = u32::from_le_bytes([
                    bytes[off],
                    bytes[off + 1],
                    bytes[off + 2],
                    bytes[off + 3],
                ]);
            }
        }
        Ok(Self { input, t })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(TABLE_SET_SIZE);
        for row in &self.input {
            out.extend_from_slice(row);
        }
        for row in &self.t {
            for &word in row {
                out.extend_from_slice(&word.to_le_bytes());
            }
        }
        out
    }

    /// Standard FIPS-197 AES encryption table set (for synthetic testing & verification).
    pub fn standard_encrypt() -> Self {
        static STD_ENC: OnceLock<TableSet> = OnceLock::new();
        STD_ENC
            .get_or_init(|| {
                let input = [SBOX; 16];
                let mut t = [[0u32; 256]; 16];
                for col in 0..4 {
                    for row in 0..4 {
                        let idx = col * 4 + row;
                        for v in 0..256 {
                            let s = SBOX[v];
                            let m = match row {
                                0 => [gmul(s, 2), s, s, gmul(s, 3)],
                                1 => [gmul(s, 3), gmul(s, 2), s, s],
                                2 => [s, gmul(s, 3), gmul(s, 2), s],
                                _ => [s, s, gmul(s, 3), gmul(s, 2)],
                            };
                            t[idx][v] = u32::from_le_bytes(m);
                        }
                    }
                }
                TableSet { input, t }
            })
            .clone()
    }

    /// Standard FIPS-197 AES decryption table set (Equivalent Inverse Cipher).
    pub fn standard_decrypt() -> Self {
        static STD_DEC: OnceLock<TableSet> = OnceLock::new();
        STD_DEC
            .get_or_init(|| {
                let input = [INV_SBOX; 16];
                let mut t = [[0u32; 256]; 16];
                for col in 0..4 {
                    for row in 0..4 {
                        let idx = col * 4 + row;
                        for v in 0..256 {
                            let s = INV_SBOX[v];
                            let m = match row {
                                0 => [gmul(s, 14), gmul(s, 9), gmul(s, 13), gmul(s, 11)],
                                1 => [gmul(s, 11), gmul(s, 14), gmul(s, 9), gmul(s, 13)],
                                2 => [gmul(s, 13), gmul(s, 11), gmul(s, 14), gmul(s, 9)],
                                _ => [gmul(s, 9), gmul(s, 13), gmul(s, 11), gmul(s, 14)],
                            };
                            t[idx][v] = u32::from_le_bytes(m);
                        }
                    }
                }
                TableSet { input, t }
            })
            .clone()
    }
}

/// Expanded AES-256 key blob matching RPF9's 4,340-byte representation.
#[derive(Clone, Debug)]
pub struct KeyBlob {
    pub magic: u32,
    pub round_keys: [u32; 60],
    pub final_tables: [[u8; 256]; 16],
}

impl KeyBlob {
    pub fn is_decrypt(&self) -> bool {
        self.magic == KEY_MAGIC_DECRYPT
    }

    pub fn is_encrypt(&self) -> bool {
        self.magic == KEY_MAGIC_ENCRYPT
    }

    /// Parse a 4,340-byte key blob from disk or executable memory.
    pub fn from_bytes(bytes: &[u8]) -> CryptoResult<Self> {
        if bytes.len() != KEY_BLOB_SIZE {
            return Err(CryptoError::InvalidKeyBlob(format!(
                "expected {KEY_BLOB_SIZE} bytes, got {}",
                bytes.len()
            )));
        }
        let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if magic != KEY_MAGIC_DECRYPT && magic != KEY_MAGIC_ENCRYPT {
            return Err(CryptoError::InvalidKeyBlob(format!(
                "unexpected magic 0x{magic:08X}"
            )));
        }
        let mut round_keys = [0u32; 60];
        for (i, key) in round_keys.iter_mut().enumerate() {
            let off = 4 + i * 4;
            *key = u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
        }
        let mut final_tables = [[0u8; 256]; 16];
        for (i, table) in final_tables.iter_mut().enumerate() {
            let off = 4 + 240 + i * 256;
            table.copy_from_slice(&bytes[off..off + 256]);
        }
        Ok(Self {
            magic,
            round_keys,
            final_tables,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(KEY_BLOB_SIZE);
        out.extend_from_slice(&self.magic.to_le_bytes());
        for &rk in &self.round_keys {
            out.extend_from_slice(&rk.to_le_bytes());
        }
        for row in &self.final_tables {
            out.extend_from_slice(row);
        }
        out
    }

    /// Build a standard encrypt blob from a raw 256-bit AES key (used in synthetic tests).
    pub fn from_standard_aes256_encrypt(key: &[u8; 32]) -> Self {
        let round_keys = expand_aes256_round_keys(key);
        let final_tables = [SBOX; 16];
        Self {
            magic: KEY_MAGIC_ENCRYPT,
            round_keys,
            final_tables,
        }
    }

    /// Build a standard Equivalent Inverse Cipher decrypt blob from a raw 256-bit AES key.
    pub fn from_standard_aes256_decrypt(key: &[u8; 32]) -> Self {
        let enc_rk = expand_aes256_round_keys(key);
        let mut dec_rk = [0u32; 60];

        // Reverse round order: round 0 gets enc round 14, round 14 gets enc round 0.
        for r in 0..=14 {
            let src = (14 - r) * 4;
            let dst = r * 4;
            for c in 0..4 {
                let mut word = enc_rk[src + c];
                if r > 0 && r < 14 {
                    // Apply InvMixColumns to intermediate round keys (Equivalent Inverse Cipher).
                    let b = word.to_le_bytes();
                    word = inv_mix_column(b);
                }
                dec_rk[dst + c] = word;
            }
        }

        let final_tables = [INV_SBOX; 16];
        Self {
            magic: KEY_MAGIC_DECRYPT,
            round_keys: dec_rk,
            final_tables,
        }
    }

    /// Encrypt one 16-byte block using the supplied encryption `TableSet`.
    pub fn encrypt_block(&self, tables: &TableSet, block: [u8; 16]) -> [u8; 16] {
        let mut s = [0u32; 4];
        for c in 0..4 {
            let off = c * 4;
            s[c] = u32::from_le_bytes([block[off], block[off + 1], block[off + 2], block[off + 3]])
                ^ self.round_keys[c];
        }

        // Rounds 1..=13: ShiftRows + SubBytes + MixColumns via T-tables + AddRoundKey.
        for r in 1..=13 {
            let b: [[u8; 4]; 4] = [
                s[0].to_le_bytes(),
                s[1].to_le_bytes(),
                s[2].to_le_bytes(),
                s[3].to_le_bytes(),
            ];
            let mut next = [0u32; 4];
            for c in 0..4 {
                let rk = self.round_keys[r * 4 + c];
                next[c] = tables.t[c * 4][b[c][0] as usize]
                    ^ tables.t[c * 4 + 1][b[(c + 1) % 4][1] as usize]
                    ^ tables.t[c * 4 + 2][b[(c + 2) % 4][2] as usize]
                    ^ tables.t[c * 4 + 3][b[(c + 3) % 4][3] as usize]
                    ^ rk;
            }
            s = next;
        }

        // Round 14: ShiftRows + SubBytes via final_tables + AddRoundKey.
        let b: [[u8; 4]; 4] = [
            s[0].to_le_bytes(),
            s[1].to_le_bytes(),
            s[2].to_le_bytes(),
            s[3].to_le_bytes(),
        ];
        let mut out = [0u8; 16];
        for c in 0..4 {
            let rk = self.round_keys[14 * 4 + c].to_le_bytes();
            for row in 0..4 {
                let byte_idx = c * 4 + row;
                let src_col = (c + row) % 4;
                out[byte_idx] = self.final_tables[byte_idx][b[src_col][row] as usize] ^ rk[row];
            }
        }
        out
    }

    /// Decrypt one 16-byte block using the supplied decryption `TableSet`.
    pub fn decrypt_block(&self, tables: &TableSet, block: [u8; 16]) -> [u8; 16] {
        let mut s = [0u32; 4];
        for c in 0..4 {
            let off = c * 4;
            s[c] = u32::from_le_bytes([block[off], block[off + 1], block[off + 2], block[off + 3]])
                ^ self.round_keys[c];
        }

        // Rounds 1..=13: InvShiftRows + InvSubBytes + InvMixColumns via T-tables + AddRoundKey.
        for r in 1..=13 {
            let b: [[u8; 4]; 4] = [
                s[0].to_le_bytes(),
                s[1].to_le_bytes(),
                s[2].to_le_bytes(),
                s[3].to_le_bytes(),
            ];
            let mut next = [0u32; 4];
            for c in 0..4 {
                let rk = self.round_keys[r * 4 + c];
                next[c] = tables.t[c * 4][b[c][0] as usize]
                    ^ tables.t[c * 4 + 1][b[(c + 3) % 4][1] as usize]
                    ^ tables.t[c * 4 + 2][b[(c + 2) % 4][2] as usize]
                    ^ tables.t[c * 4 + 3][b[(c + 1) % 4][3] as usize]
                    ^ rk;
            }
            s = next;
        }

        // Round 14: InvShiftRows + InvSubBytes via final_tables + AddRoundKey.
        let b: [[u8; 4]; 4] = [
            s[0].to_le_bytes(),
            s[1].to_le_bytes(),
            s[2].to_le_bytes(),
            s[3].to_le_bytes(),
        ];
        let mut out = [0u8; 16];
        for c in 0..4 {
            let rk = self.round_keys[14 * 4 + c].to_le_bytes();
            for row in 0..4 {
                let byte_idx = c * 4 + row;
                let src_col = (c + 4 - row) % 4;
                out[byte_idx] = self.final_tables[byte_idx][b[src_col][row] as usize] ^ rk[row];
            }
        }
        out
    }
}

fn inv_mix_column(b: [u8; 4]) -> u32 {
    let r0 = gmul(b[0], 14) ^ gmul(b[1], 11) ^ gmul(b[2], 13) ^ gmul(b[3], 9);
    let r1 = gmul(b[0], 9) ^ gmul(b[1], 14) ^ gmul(b[2], 11) ^ gmul(b[3], 13);
    let r2 = gmul(b[0], 13) ^ gmul(b[1], 9) ^ gmul(b[2], 14) ^ gmul(b[3], 11);
    let r3 = gmul(b[0], 11) ^ gmul(b[1], 13) ^ gmul(b[2], 9) ^ gmul(b[3], 14);
    u32::from_le_bytes([r0, r1, r2, r3])
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
    use aes::Aes256;

    #[test]
    fn matches_standard_aes256_crate_bit_for_bit() {
        // FIPS-197 Appendix C.3 test vector
        let key: [u8; 32] = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b,
            0x1c, 0x1d, 0x1e, 0x1f,
        ];
        let pt: [u8; 16] = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let expected_ct: [u8; 16] = [
            0x8e, 0xa2, 0xb7, 0xca, 0x51, 0x67, 0x45, 0xbf, 0xea, 0xfc, 0x49, 0x90, 0x4b, 0x49,
            0x60, 0x89,
        ];

        let enc_tables = TableSet::standard_encrypt();
        let dec_tables = TableSet::standard_decrypt();
        let enc_blob = KeyBlob::from_standard_aes256_encrypt(&key);
        let dec_blob = KeyBlob::from_standard_aes256_decrypt(&key);

        let ct = enc_blob.encrypt_block(&enc_tables, pt);
        assert_eq!(ct, expected_ct);

        let cipher = Aes256::new((&key).into());
        let mut crate_block = pt.into();
        cipher.encrypt_block(&mut crate_block);
        assert_eq!(ct, crate_block.as_slice());

        let back = dec_blob.decrypt_block(&dec_tables, ct);
        assert_eq!(back, pt);

        let mut crate_dec = ct.into();
        cipher.decrypt_block(&mut crate_dec);
        assert_eq!(back, crate_dec.as_slice());

        // Blob & TableSet binary round-trip
        let round_blob = KeyBlob::from_bytes(&dec_blob.to_bytes()).unwrap();
        assert_eq!(round_blob.decrypt_block(&dec_tables, ct), pt);
        let round_tables = TableSet::from_bytes(&dec_tables.to_bytes()).unwrap();
        assert_eq!(round_blob.decrypt_block(&round_tables, ct), pt);
    }
}
