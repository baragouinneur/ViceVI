//! RPF9 hashing functions per verified `FORMAT.md`.

/// Jenkins one-at-a-time 32-bit hash ("joaat"), lowercased ASCII.
pub fn joaat(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0;
    for &b in bytes {
        hash = hash.wrapping_add(b.to_ascii_lowercase() as u32);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash = hash.wrapping_add(hash << 15);
    hash
}

/// Case-sensitive JOAAT helper (used when hashing already-normalized strings).
pub fn joaat_raw(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0;
    for &b in bytes {
        hash = hash.wrapping_add(b as u32);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash = hash.wrapping_add(hash << 15);
    hash
}

#[inline]
fn fmix64(mut k: u64) -> u64 {
    k ^= k >> 33;
    k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
    k ^= k >> 33;
    k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    k ^= k >> 33;
    k
}

fn murmur3_x64_128_impl(data: &[u8], seed: u32, trunc_len_byte: bool) -> u64 {
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;

    let mut h1: u64 = seed as u64;
    let mut h2: u64 = seed as u64;

    let nblocks = data.len() / 16;
    for i in 0..nblocks {
        let base = i * 16;
        let mut k1 = u64::from_le_bytes(data[base..base + 8].try_into().unwrap());
        let mut k2 = u64::from_le_bytes(data[base + 8..base + 16].try_into().unwrap());

        k1 = k1.wrapping_mul(C1);
        k1 = k1.rotate_left(31);
        k1 = k1.wrapping_mul(C2);
        h1 ^= k1;

        h1 = h1.rotate_left(27);
        h1 = h1.wrapping_add(h2);
        h1 = h1.wrapping_mul(5).wrapping_add(0x52dc_e729);

        k2 = k2.wrapping_mul(C2);
        k2 = k2.rotate_left(33);
        k2 = k2.wrapping_mul(C1);
        h2 ^= k2;

        h2 = h2.rotate_left(31);
        h2 = h2.wrapping_add(h1);
        h2 = h2.wrapping_mul(5).wrapping_add(0x3849_5ab5);
    }

    let tail = &data[nblocks * 16..];
    let mut k1: u64 = 0;
    let mut k2: u64 = 0;
    let rem = tail.len();
    if rem >= 15 {
        k2 ^= (tail[14] as u64) << 48;
    }
    if rem >= 14 {
        k2 ^= (tail[13] as u64) << 40;
    }
    if rem >= 13 {
        k2 ^= (tail[12] as u64) << 32;
    }
    if rem >= 12 {
        k2 ^= (tail[11] as u64) << 24;
    }
    if rem >= 11 {
        k2 ^= (tail[10] as u64) << 16;
    }
    if rem >= 10 {
        k2 ^= (tail[9] as u64) << 8;
    }
    if rem >= 9 {
        k2 ^= tail[8] as u64;
        k2 = k2.wrapping_mul(C2);
        k2 = k2.rotate_left(33);
        k2 = k2.wrapping_mul(C1);
        h2 ^= k2;
    }
    if rem >= 8 {
        k1 ^= (tail[7] as u64) << 56;
    }
    if rem >= 7 {
        k1 ^= (tail[6] as u64) << 48;
    }
    if rem >= 6 {
        k1 ^= (tail[5] as u64) << 40;
    }
    if rem >= 5 {
        k1 ^= (tail[4] as u64) << 32;
    }
    if rem >= 4 {
        k1 ^= (tail[3] as u64) << 24;
    }
    if rem >= 3 {
        k1 ^= (tail[2] as u64) << 16;
    }
    if rem >= 2 {
        k1 ^= (tail[1] as u64) << 8;
    }
    if rem >= 1 {
        k1 ^= tail[0] as u64;
        k1 = k1.wrapping_mul(C1);
        k1 = k1.rotate_left(31);
        k1 = k1.wrapping_mul(C2);
        h1 ^= k1;
    }

    let len_term = if trunc_len_byte {
        (data.len() & 0xFF) as u64
    } else {
        data.len() as u64
    };
    h1 ^= len_term;
    h2 ^= len_term;

    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);

    h1 = fmix64(h1);
    h2 = fmix64(h2);

    h1 = h1.wrapping_add(h2);
    h1
}

/// Low 64 bits of MurmurHash3 x64_128 (standard seed-0 / custom seed).
pub fn murmur3_x64_128_lo64(data: &[u8], seed: u32) -> u64 {
    murmur3_x64_128_impl(data, seed, false)
}

/// RPF9 entry name hash (`column 0x73BCB72DCE74F11F`): MurmurHash3 x64_128 lo64, seed 0,
/// over the lowercase entry name without its typed extension.
pub fn name64(name: &str) -> u64 {
    let lower = name.to_ascii_lowercase();
    murmur3_x64_128_lo64(lower.as_bytes(), 0)
}

/// RPF9 trailer digest column (`0xB6F5BDB2C66DA2E9`): MurmurHash3 x64_128 lo64,
/// seed `0x7FFFFFFF`, XORing only `len & 0xFF` during finalization.
pub fn entry_stored_digest(stored_bytes: &[u8]) -> u64 {
    murmur3_x64_128_impl(stored_bytes, 0x7FFF_FFFF, true)
}

/// Streaming variant of `entry_stored_digest` (used when hashing large entries without buffering all bytes).
pub struct DigestHasher {
    h1: u64,
    h2: u64,
    buf: [u8; 16],
    buf_len: usize,
    total_len: u64,
}

impl Default for DigestHasher {
    fn default() -> Self {
        Self::new()
    }
}

impl DigestHasher {
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;

    pub fn new() -> Self {
        Self {
            h1: 0x7FFF_FFFF,
            h2: 0x7FFF_FFFF,
            buf: [0u8; 16],
            buf_len: 0,
            total_len: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_len += data.len() as u64;
        if self.buf_len > 0 {
            let need = (16 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + need].copy_from_slice(&data[..need]);
            self.buf_len += need;
            data = &data[need..];
            if self.buf_len == 16 {
                let block = self.buf;
                self.mix_block(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 16 {
            let block: [u8; 16] = data[..16].try_into().unwrap();
            self.mix_block(&block);
            data = &data[16..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn mix_block(&mut self, block: &[u8; 16]) {
        let mut k1 = u64::from_le_bytes(block[0..8].try_into().unwrap());
        let mut k2 = u64::from_le_bytes(block[8..16].try_into().unwrap());

        k1 = k1
            .wrapping_mul(Self::C1)
            .rotate_left(31)
            .wrapping_mul(Self::C2);
        self.h1 ^= k1;
        self.h1 = self
            .h1
            .rotate_left(27)
            .wrapping_add(self.h2)
            .wrapping_mul(5)
            .wrapping_add(0x52dc_e729);

        k2 = k2
            .wrapping_mul(Self::C2)
            .rotate_left(33)
            .wrapping_mul(Self::C1);
        self.h2 ^= k2;
        self.h2 = self
            .h2
            .rotate_left(31)
            .wrapping_add(self.h1)
            .wrapping_mul(5)
            .wrapping_add(0x3849_5ab5);
    }

    pub fn finish(mut self) -> u64 {
        let tail = &self.buf[..self.buf_len];
        let mut k1: u64 = 0;
        let mut k2: u64 = 0;
        let rem = tail.len();
        if rem >= 15 {
            k2 ^= (tail[14] as u64) << 48;
        }
        if rem >= 14 {
            k2 ^= (tail[13] as u64) << 40;
        }
        if rem >= 13 {
            k2 ^= (tail[12] as u64) << 32;
        }
        if rem >= 12 {
            k2 ^= (tail[11] as u64) << 24;
        }
        if rem >= 11 {
            k2 ^= (tail[10] as u64) << 16;
        }
        if rem >= 10 {
            k2 ^= (tail[9] as u64) << 8;
        }
        if rem >= 9 {
            k2 ^= tail[8] as u64;
            k2 = k2
                .wrapping_mul(Self::C2)
                .rotate_left(33)
                .wrapping_mul(Self::C1);
            self.h2 ^= k2;
        }
        if rem >= 8 {
            k1 ^= (tail[7] as u64) << 56;
        }
        if rem >= 7 {
            k1 ^= (tail[6] as u64) << 48;
        }
        if rem >= 6 {
            k1 ^= (tail[5] as u64) << 40;
        }
        if rem >= 5 {
            k1 ^= (tail[4] as u64) << 32;
        }
        if rem >= 4 {
            k1 ^= (tail[3] as u64) << 24;
        }
        if rem >= 3 {
            k1 ^= (tail[2] as u64) << 16;
        }
        if rem >= 2 {
            k1 ^= (tail[1] as u64) << 8;
        }
        if rem >= 1 {
            k1 ^= tail[0] as u64;
            k1 = k1
                .wrapping_mul(Self::C1)
                .rotate_left(31)
                .wrapping_mul(Self::C2);
            self.h1 ^= k1;
        }

        let len_term = self.total_len & 0xFF;
        self.h1 ^= len_term;
        self.h2 ^= len_term;
        self.h1 = self.h1.wrapping_add(self.h2);
        self.h2 = self.h2.wrapping_add(self.h1);
        self.h1 = fmix64(self.h1);
        self.h2 = fmix64(self.h2);
        self.h1.wrapping_add(self.h2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_digest_matches_format_spec_vector() {
        // Exact test vector from FORMAT.md:
        // "The stored bytes `FORCE_EMPTY_RPF\0` (16 bytes) give 0xA0AE9368507B47E3."
        let sample = b"FORCE_EMPTY_RPF\0";
        assert_eq!(entry_stored_digest(sample), 0xA0AE_9368_507B_47E3);

        let mut h = DigestHasher::new();
        h.update(&sample[..5]);
        h.update(&sample[5..]);
        assert_eq!(h.finish(), 0xA0AE_9368_507B_47E3);
    }

    #[test]
    fn joaat_is_case_insensitive() {
        assert_eq!(joaat(b"common"), joaat(b"COMMON"));
        assert_eq!(joaat(b"Common"), joaat(b"common"));
        assert_eq!(joaat(b""), 0);
    }

    #[test]
    fn name64_is_case_insensitive() {
        assert_eq!(name64("data/Version.txt"), name64("data/version.txt"));
        assert_ne!(name64("alpha"), name64("beta"));
    }
}
