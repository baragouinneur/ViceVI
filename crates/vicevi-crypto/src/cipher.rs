use crate::table_aes::{KeyBlob, TableSet};
use crate::{CryptoError, CryptoResult};
use rsa::pkcs1v15::{Signature, VerifyingKey};
use rsa::pkcs8::DecodePublicKey;
use rsa::signature::Verifier;
use rsa::PublicKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A contiguous byte range `[start, end)` within a file buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    pub start: usize,
    pub end: usize,
}

/// Striped AES-256-CTR parameters from RPF9 column `0x286030A358A789FB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileCipherParams {
    pub key_id: u32,
    pub alg: u16,
    pub iv: [u8; 16],
    pub head: u64,
    pub enc: u64,
    pub skip: u64,
    pub tail: u64,
    pub flags: u32,
}

/// Compute the byte spans encrypted by RPF9 striped CTR (alg `0x11`).
/// Spec: first `head` bytes, then `enc` of every `enc + skip` up to `max(len - tail, head)`,
/// then all of the last `tail` bytes.
pub fn stripe_ranges(len: usize, p: &FileCipherParams) -> Vec<ByteRange> {
    if len == 0 {
        return Vec::new();
    }
    let len_u64 = len as u64;
    let head = p.head.min(len_u64) as usize;
    let tail = p.tail.min(len_u64) as usize;
    let tail_start = len.saturating_sub(tail).max(head);

    let mut out = Vec::new();
    if head > 0 {
        out.push(ByteRange {
            start: 0,
            end: head,
        });
    }

    if p.enc > 0 {
        let step = p.enc.saturating_add(p.skip);
        if step > 0 {
            let mut pos = p.head;
            while pos < tail_start as u64 {
                let s = pos as usize;
                let e = if p.skip == 0 {
                    tail_start
                } else {
                    pos.saturating_add(p.enc).min(tail_start as u64) as usize
                };
                if e > s {
                    out.push(ByteRange { start: s, end: e });
                }
                if p.skip == 0 {
                    // Continuous encryption up to tail_start.
                    break;
                }
                let next = pos.saturating_add(step);
                if next <= pos {
                    break;
                }
                pos = next;
            }
        }
    }

    if tail_start < len {
        // Merge if adjacent to last range.
        if let Some(last) = out.last_mut() {
            if last.end == tail_start {
                last.end = len;
                return out;
            }
        }
        out.push(ByteRange {
            start: tail_start,
            end: len,
        });
    }

    out
}

/// AES-256-CBC decrypt (alg `0x10`, used for TOC sections and trailer).
pub fn cbc_decrypt(
    tables: &TableSet,
    key: &KeyBlob,
    iv: &[u8; 16],
    data: &mut [u8],
) -> CryptoResult<()> {
    if !data.len().is_multiple_of(16) {
        return Err(CryptoError::UnalignedCiphertext(data.len()));
    }
    let mut prev = *iv;
    for chunk in data.as_chunks_mut::<16>().0 {
        let mut ct = [0u8; 16];
        ct.copy_from_slice(chunk);
        let pt = key.decrypt_block(tables, ct);
        for i in 0..16 {
            chunk[i] = pt[i] ^ prev[i];
        }
        prev = ct;
    }
    Ok(())
}

/// AES-256-CBC encrypt (alg `0x10`, used for synthetic fixtures & optional re-encryption).
pub fn cbc_encrypt(
    tables: &TableSet,
    key: &KeyBlob,
    iv: &[u8; 16],
    data: &mut [u8],
) -> CryptoResult<()> {
    if !data.len().is_multiple_of(16) {
        return Err(CryptoError::UnalignedCiphertext(data.len()));
    }
    let mut prev = *iv;
    for chunk in data.as_chunks_mut::<16>().0 {
        let mut block = [0u8; 16];
        for i in 0..16 {
            block[i] = chunk[i] ^ prev[i];
        }
        let ct = key.encrypt_block(tables, block);
        chunk.copy_from_slice(&ct);
        prev = ct;
    }
    Ok(())
}

/// Striped AES-256-CTR transform (alg `0x11`). Symmetric for encrypt & decrypt.
/// The 128-bit big-endian counter tracks `base_iv + (byte_offset / 16)`.
pub fn ctr_stripes(
    tables: &TableSet,
    enc_key: &KeyBlob,
    params: &FileCipherParams,
    data: &mut [u8],
) {
    let base_ctr = u128::from_be_bytes(params.iv);
    let ranges = stripe_ranges(data.len(), params);
    let mut cached_block_idx = u64::MAX;
    let mut keystream = [0u8; 16];

    for range in ranges {
        for pos in range.start..range.end {
            let block_idx = (pos / 16) as u64;
            if block_idx != cached_block_idx {
                let ctr_val = base_ctr.wrapping_add(block_idx as u128).to_be_bytes();
                keystream = enc_key.encrypt_block(tables, ctr_val);
                cached_block_idx = block_idx;
            }
            data[pos] ^= keystream[pos % 16];
        }
    }
}

/// Verify RPF9 chunk 6 RSA-2048 PKCS#1 v1.5 signature over `SHA-256(SHA-256(regions))`.
///
/// The verifier hashes the inner 32-byte digest with SHA-256 again (matching the double-hash
/// observed in the retail game executable verifier).
pub fn verify_rsa2048_double_sha256(
    spki_der: &[u8],
    signature_bytes: &[u8],
    regions: &[&[u8]],
) -> CryptoResult<bool> {
    let pub_key = PublicKey::from_public_key_der(spki_der)
        .map_err(|e| CryptoError::InvalidRsaKey(e.to_string()))?;
    let sig = Signature::try_from(signature_bytes)
        .map_err(|e| CryptoError::InvalidRsaKey(format!("invalid signature length: {e}")))?;

    let mut inner = Sha256::new();
    for region in regions {
        inner.update(region);
    }
    let inner_digest = inner.finalize();

    let verifying_key = VerifyingKey::<Sha256>::new(pub_key);
    Ok(verifying_key.verify(&inner_digest, &sig).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::pkcs1v15::SigningKey;
    use rsa::pkcs8::EncodePublicKey;
    use rsa::signature::{SignatureEncoding, Signer};
    use rsa::PrivateKey;

    #[test]
    fn cbc_round_trip() {
        let key = [0x42u8; 32];
        let iv = [0x13u8; 16];
        let enc_t = TableSet::standard_encrypt();
        let dec_t = TableSet::standard_decrypt();
        let enc_k = KeyBlob::from_standard_aes256_encrypt(&key);
        let dec_k = KeyBlob::from_standard_aes256_decrypt(&key);

        let orig = b"ViceVI clean-room AES-256-CBC test payload 12345".to_vec();
        let mut buf = orig.clone();
        cbc_encrypt(&enc_t, &enc_k, &iv, &mut buf).unwrap();
        assert_ne!(buf, orig);
        cbc_decrypt(&dec_t, &dec_k, &iv, &mut buf).unwrap();
        assert_eq!(buf, orig);
    }

    #[test]
    fn ctr_stripes_round_trip_and_leaves_gaps_plain() {
        let key = [0x7Au8; 32];
        let enc_t = TableSet::standard_encrypt();
        let enc_k = KeyBlob::from_standard_aes256_encrypt(&key);
        let params = FileCipherParams {
            key_id: 2,
            alg: 0x11,
            iv: [0x01; 16],
            head: 32,
            enc: 16,
            skip: 32,
            tail: 24,
            flags: 0,
        };
        let orig: Vec<u8> = (0..256).map(|i| i as u8).collect();
        let mut buf = orig.clone();
        ctr_stripes(&enc_t, &enc_k, &params, &mut buf);
        // Unencrypted stripe [48..80) must remain untouched.
        assert_eq!(&buf[48..80], &orig[48..80]);
        // Head and tail must be transformed.
        assert_ne!(&buf[0..32], &orig[0..32]);
        assert_ne!(&buf[232..256], &orig[232..256]);
        // Second application restores exact plaintext.
        ctr_stripes(&enc_t, &enc_k, &params, &mut buf);
        assert_eq!(buf, orig);
    }

    #[test]
    fn rsa_double_sha256_verification() {
        let mut rng = rand::rng();
        let priv_key = PrivateKey::new(&mut rng, 2048).unwrap();
        let pub_der = priv_key
            .to_public_key()
            .to_public_key_der()
            .unwrap()
            .as_bytes()
            .to_vec();
        let signing_key = SigningKey::<Sha256>::new(priv_key);

        let r1 = b"header-prefix";
        let r2 = b"toc-body-and-trailer";
        let mut inner = Sha256::new();
        inner.update(r1);
        inner.update(r2);
        let inner_digest = inner.finalize();
        let sig = signing_key.sign(&inner_digest).to_vec();

        assert!(verify_rsa2048_double_sha256(&pub_der, &sig, &[r1, r2]).unwrap());
        assert!(!verify_rsa2048_double_sha256(&pub_der, &sig, &[b"tampered", r2]).unwrap());
    }

    #[test]
    fn stripe_ranges_skip_zero_covers_continuous_middle() {
        let p = FileCipherParams {
            key_id: 2,
            alg: 0x11,
            iv: [0; 16],
            head: 0,
            enc: 16,
            skip: 0,
            tail: 0,
            flags: 0,
        };
        assert_eq!(
            stripe_ranges(256, &p),
            vec![ByteRange { start: 0, end: 256 }]
        );

        let p2 = FileCipherParams {
            head: 16,
            enc: 16,
            skip: 0,
            tail: 32,
            ..p
        };
        assert_eq!(
            stripe_ranges(256, &p2),
            vec![
                ByteRange { start: 0, end: 16 },
                ByteRange {
                    start: 16,
                    end: 256
                },
            ]
        );

        let p_none = FileCipherParams {
            head: 0,
            enc: 0,
            skip: 32,
            tail: 0,
            ..p
        };
        assert!(stripe_ranges(256, &p_none).is_empty());
        assert!(stripe_ranges(0, &p).is_empty());
    }
}
