//! DXGI texture block decoding, Gfx10 4 KiB / 64 KiB tiling & retiling,
//! DDS export/import, PNG export/channel extraction, and pure-Rust BC1/BC2/BC3/BC4/BC5/BC7/uncompressed encoding.

use crate::{AssetError, AssetResult};
use flate2::read::ZlibDecoder;
use png::{BitDepth, ColorType, Encoder};
use std::io::Read;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelView {
    Rgba,
    R,
    G,
    B,
    A,
}

#[derive(Debug, Clone)]
pub struct DdsImage {
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub dxgi: u32,
    pub levels: Vec<Vec<u8>>,
}

/// Element geometry for a verified DXGI format: `(block_dim, bytes_per_element)`.
/// `block_dim == 4` for BCn block-compressed formats, `1` for uncompressed pixel formats.
pub fn dxgi_block_info(dxgi: u32) -> Option<(u32, usize)> {
    match dxgi {
        70..=72 | 79..=81 => Some((4, 8)),                // BC1, BC4
        73..=78 | 82..=84 | 94..=99 => Some((4, 16)),     // BC2, BC3, BC5, BC6H, BC7
        10 => Some((1, 8)),                               // R16G16B16A16_FLOAT
        24 | 27..=32 | 34 | 41 | 87..=93 => Some((1, 4)), // R10G10B10A2, R8G8B8A8, R16G16F, R32F, B8G8R8A8
        49 | 53..=57 => Some((1, 2)),                     // R8G8, R16
        61 | 65 => Some((1, 1)),                          // R8, A8
        _ => None,
    }
}

pub fn dxgi_format_name(dxgi: u32) -> &'static str {
    match dxgi {
        10 => "R16G16B16A16_FLOAT",
        24 => "R10G10B10A2_UNORM",
        27 => "R8G8B8A8_TYPELESS",
        28 => "R8G8B8A8_UNORM",
        29 => "R8G8B8A8_UNORM_SRGB",
        34 => "R16G16_FLOAT",
        41 => "R32_FLOAT",
        49 => "R8G8_UNORM",
        53 => "R16_TYPELESS",
        54 => "R16_FLOAT",
        55 => "D16_UNORM",
        56 => "R16_UNORM",
        57 => "R16_UINT",
        61 => "R8_UNORM",
        65 => "A8_UNORM",
        70 => "BC1_TYPELESS",
        71 => "BC1_UNORM",
        72 => "BC1_UNORM_SRGB",
        73 => "BC2_TYPELESS",
        74 => "BC2_UNORM",
        75 => "BC2_UNORM_SRGB",
        76 => "BC3_TYPELESS",
        77 => "BC3_UNORM",
        78 => "BC3_UNORM_SRGB",
        79 => "BC4_TYPELESS",
        80 => "BC4_UNORM",
        81 => "BC4_SNORM",
        82 => "BC5_TYPELESS",
        83 => "BC5_UNORM",
        84 => "BC5_SNORM",
        87 => "B8G8R8A8_UNORM",
        91 => "B8G8R8A8_UNORM_SRGB",
        94 => "BC6H_TYPELESS",
        95 => "BC6H_UF16",
        96 => "BC6H_SF16",
        97 => "BC7_TYPELESS",
        98 => "BC7_UNORM",
        99 => "BC7_UNORM_SRGB",
        _ => "UNKNOWN_DXGI",
    }
}

/// Verified Gfx10 swizzle bit pattern (lowest address bit first) per `FORMAT.md`.
pub fn gfx10_pattern(elem_bytes: usize, is_64k: bool) -> AssetResult<&'static str> {
    match (is_64k, elem_bytes) {
        (true, 16) => Ok("xyxyyxyxyxyx"),
        (true, 8) => Ok("xyxxyyxyxyxyx"),
        (false, 16) => Ok("yyxxyxyx"),
        (false, 8) => Ok("xyyxxyxyx"),
        (false, 4) => Ok("xxyyyxyxyx"),
        (false, 2) => Ok("xxxyyyxyxyx"),
        (false, 1) => Ok("xxxxyyyyyxyx"),
        _ => Err(AssetError::Unverified(format!(
            "unverified Gfx10 swizzle pattern for elem_bytes={elem_bytes}, is_64k={is_64k}"
        ))),
    }
}

pub fn tile_lut(pattern: &str) -> (Vec<u32>, Vec<u32>, usize, usize) {
    let n = pattern.len();
    let mut lx = Vec::with_capacity(1 << n);
    let mut ly = Vec::with_capacity(1 << n);
    for j in 0..(1u32 << n) {
        let (mut x, mut y, mut xi, mut yi) = (0u32, 0u32, 0u32, 0u32);
        for (b, c) in pattern.bytes().enumerate() {
            let bit = (j >> b) & 1;
            if c == b'x' {
                x |= bit << xi;
                xi += 1;
            } else {
                y |= bit << yi;
                yi += 1;
            }
        }
        lx.push(x);
        ly.push(y);
    }
    let xs = pattern.bytes().filter(|&c| c == b'x').count() as u32;
    (lx, ly, 1usize << xs, 1usize << (n as u32 - xs))
}

#[derive(Debug, Clone)]
pub struct MipPlacement {
    pub w: u32,
    pub h: u32,
    pub off: u64,
    pub len: u64,
    /// Padded tile-aligned dimensions in elements.
    pub pw_el: usize,
    pub ph_el: usize,
    /// Origin inside tile-aligned grid in elements (non-zero for shared tail levels).
    pub ox_el: usize,
    pub oy_el: usize,
}

/// Verified Gfx10 mip chain layout matching `FORMAT.md` & `bcpack-rs/src/ttpf.rs`.
/// Returns `(levels_largest_first, total_virtual_bytes)`.
pub fn gfx10_mip_chain(
    dxgi: u32,
    w: u32,
    h: u32,
    mips: u32,
    is_64k: bool,
    non_tail: u32,
) -> AssetResult<(Vec<MipPlacement>, u64)> {
    let (block_dim, elem_bytes) = dxgi_block_info(dxgi)
        .ok_or_else(|| AssetError::Unverified(format!("unsupported DXGI format {dxgi}")))?;
    let pattern = gfx10_pattern(elem_bytes, is_64k)?;
    let (_, _, bw, bh) = tile_lut(pattern);
    let tile_bytes = (bw * bh * elem_bytes) as u64;
    let max_in_tail = if is_64k { 12 } else { 8 };
    let mips = mips.max(1);
    if non_tail > mips || w == 0 || h == 0 {
        return Err(AssetError::InvalidFormat("invalid mip parameters".into()));
    }

    let px = |i: u32| ((w >> i).max(1), (h >> i).max(1));
    let el = |i: u32| {
        let (lw, lh) = px(i);
        (
            lw.div_ceil(block_dim) as usize,
            lh.div_ceil(block_dim) as usize,
        )
    };

    // Determine tail start level (single-level textures still live in the tail only if flagged in stores).
    let mut tail = mips;
    if mips > 1 {
        for i in non_tail..mips {
            let (ew, eh) = el(i);
            if ew <= bw / 2 && eh <= bh && mips - i <= max_in_tail {
                tail = i;
                break;
            }
        }
    }

    // Micro block dimensions for 256-byte tail slots per FORMAT.md.
    let (mw, mh) = match elem_bytes {
        1 => (16usize, 16usize),
        2 => (16, 8),
        4 => (8, 8),
        8 => (8, 4),
        16 => (4, 4),
        _ => (4, 4),
    };

    let mut levels: Vec<Option<MipPlacement>> = vec![None; mips as usize];
    let mut pos = 0u64;

    if tail < mips {
        pos = tile_bytes;
        for i in tail..mips {
            let slot = max_in_tail - 1 - (i - tail);
            let at: u32 = if slot > 6 { 16 << slot } else { slot << 8 };
            let morton = at >> 8;
            let (mut mx, mut my) = (0u32, 0u32);
            for bit in 0..8 {
                my |= ((morton >> (2 * bit)) & 1) << bit;
                mx |= ((morton >> (2 * bit + 1)) & 1) << bit;
            }
            let (ox, oy) = (mx as usize * mw, my as usize * mh);
            let (ew, eh) = el(i);
            if ox + ew > bw || oy + eh > bh {
                return Err(AssetError::InvalidFormat(format!(
                    "tail level {i} exceeds tile bounds ({ox}+{ew} > {bw} or {oy}+{eh} > {bh})"
                )));
            }
            let (lw, lh) = px(i);
            levels[i as usize] = Some(MipPlacement {
                w: lw,
                h: lh,
                off: 0,
                len: tile_bytes,
                pw_el: bw,
                ph_el: bh,
                ox_el: ox,
                oy_el: oy,
            });
        }
    }

    for i in (0..tail).rev() {
        let (ew, eh) = el(i);
        let nx = ew.div_ceil(bw);
        let ny = eh.div_ceil(bh);
        let len = (nx as u64) * (ny as u64) * tile_bytes;
        let (lw, lh) = px(i);
        levels[i as usize] = Some(MipPlacement {
            w: lw,
            h: lh,
            off: pos,
            len,
            pw_el: nx * bw,
            ph_el: ny * bh,
            ox_el: 0,
            oy_el: 0,
        });
        pos += len;
    }

    Ok((levels.into_iter().map(Option::unwrap).collect(), pos))
}

/// Detile one Gfx10 mip level into tightly packed row-major elements.
pub fn detile_level(
    tiled: &[u8],
    place: &MipPlacement,
    dxgi: u32,
    is_64k: bool,
) -> AssetResult<Vec<u8>> {
    let (block_dim, elem_bytes) = dxgi_block_info(dxgi)
        .ok_or_else(|| AssetError::Unverified(format!("unsupported DXGI {dxgi}")))?;
    let pattern = gfx10_pattern(elem_bytes, is_64k)?;
    let (lx, ly, tw, th) = tile_lut(pattern);
    let tile_elems = tw * th;
    let total_elems = place.pw_el * place.ph_el;
    if tiled.len() != total_elems * elem_bytes {
        return Err(AssetError::InvalidFormat(format!(
            "tiled buffer size mismatch: got {}, expected {}",
            tiled.len(),
            total_elems * elem_bytes
        )));
    }
    let tpr = (place.pw_el / tw).max(1);
    let mut lin = vec![0u8; total_elems * elem_bytes];
    for i in 0..total_elems {
        let k = i / tile_elems;
        let j = i % tile_elems;
        let x = (k % tpr) * tw + lx[j] as usize;
        let y = (k / tpr) * th + ly[j] as usize;
        let dst = (y * place.pw_el + x) * elem_bytes;
        let src = i * elem_bytes;
        lin[dst..dst + elem_bytes].copy_from_slice(&tiled[src..src + elem_bytes]);
    }

    let ew = place.w.div_ceil(block_dim) as usize;
    let eh = place.h.div_ceil(block_dim) as usize;
    let mut out = Vec::with_capacity(ew * eh * elem_bytes);
    for y in place.oy_el..place.oy_el + eh {
        let row_start = (y * place.pw_el + place.ox_el) * elem_bytes;
        out.extend_from_slice(&lin[row_start..row_start + ew * elem_bytes]);
    }
    Ok(out)
}

/// Retile row-major elements back into a Gfx10 tiled buffer (preserving untouched tail regions in `dst`).
pub fn retile_level(
    linear: &[u8],
    dst_tiled: &mut [u8],
    place: &MipPlacement,
    dxgi: u32,
    is_64k: bool,
) -> AssetResult<()> {
    let (block_dim, elem_bytes) = dxgi_block_info(dxgi)
        .ok_or_else(|| AssetError::Unverified(format!("unsupported DXGI {dxgi}")))?;
    let pattern = gfx10_pattern(elem_bytes, is_64k)?;
    let (lx, ly, tw, th) = tile_lut(pattern);
    let tile_elems = tw * th;
    let total_elems = place.pw_el * place.ph_el;
    let ew = place.w.div_ceil(block_dim) as usize;
    let eh = place.h.div_ceil(block_dim) as usize;
    if linear.len() != ew * eh * elem_bytes {
        return Err(AssetError::InvalidFormat(
            "linear mip buffer length mismatch".into(),
        ));
    }
    if dst_tiled.len() != total_elems * elem_bytes {
        return Err(AssetError::InvalidFormat(
            "destination tiled buffer length mismatch".into(),
        ));
    }

    let tpr = (place.pw_el / tw).max(1);
    for i in 0..total_elems {
        let k = i / tile_elems;
        let j = i % tile_elems;
        let x = (k % tpr) * tw + lx[j] as usize;
        let y = (k / tpr) * th + ly[j] as usize;
        if x >= place.ox_el && x < place.ox_el + ew && y >= place.oy_el && y < place.oy_el + eh {
            let src = ((y - place.oy_el) * ew + (x - place.ox_el)) * elem_bytes;
            let dst = i * elem_bytes;
            dst_tiled[dst..dst + elem_bytes].copy_from_slice(&linear[src..src + elem_bytes]);
        }
    }
    Ok(())
}

/// Decode linear DXGI blocks/pixels into 8-bit RGBA.
pub fn decode_blocks_to_rgba(blocks: &[u8], w: u32, h: u32, dxgi: u32) -> AssetResult<Vec<u8>> {
    const MAX_TEX_DIM: u32 = 16384;
    if w == 0 || h == 0 || w > MAX_TEX_DIM || h > MAX_TEX_DIM {
        return Err(AssetError::InvalidFormat(format!(
            "texture dimensions {w}x{h} outside allowed range (1..={MAX_TEX_DIM})"
        )));
    }
    let npx = (w as usize)
        .checked_mul(h as usize)
        .ok_or_else(|| AssetError::InvalidFormat("texture pixel count overflow".into()))?;
    let mut argb_u32 = vec![0u32; npx];
    match dxgi {
        70..=72 => {
            texture2ddecoder::decode_bc1(blocks, w as usize, h as usize, &mut argb_u32)
                .map_err(|e| AssetError::Codec(format!("BC1 decode failed: {e}")))?;
            Ok(argb_u32_to_rgba(&argb_u32))
        }
        73..=75 => decode_bc2(blocks, w as usize, h as usize),
        76..=78 => {
            texture2ddecoder::decode_bc3(blocks, w as usize, h as usize, &mut argb_u32)
                .map_err(|e| AssetError::Codec(format!("BC3 decode failed: {e}")))?;
            Ok(argb_u32_to_rgba(&argb_u32))
        }
        79..=81 => {
            texture2ddecoder::decode_bc4(blocks, w as usize, h as usize, &mut argb_u32)
                .map_err(|e| AssetError::Codec(format!("BC4 decode failed: {e}")))?;
            Ok(argb_u32_to_rgba(&argb_u32))
        }
        82..=84 => {
            texture2ddecoder::decode_bc5(blocks, w as usize, h as usize, &mut argb_u32)
                .map_err(|e| AssetError::Codec(format!("BC5 decode failed: {e}")))?;
            Ok(argb_u32_to_rgba(&argb_u32))
        }
        94..=96 => {
            let signed = dxgi == 96;
            texture2ddecoder::decode_bc6(blocks, w as usize, h as usize, &mut argb_u32, signed)
                .map_err(|e| AssetError::Codec(format!("BC6H decode failed: {e}")))?;
            Ok(argb_u32_to_rgba(&argb_u32))
        }
        97..=99 => {
            texture2ddecoder::decode_bc7(blocks, w as usize, h as usize, &mut argb_u32)
                .map_err(|e| AssetError::Codec(format!("BC7 decode failed: {e}")))?;
            Ok(argb_u32_to_rgba(&argb_u32))
        }
        10 => {
            let need = npx
                .checked_mul(8)
                .ok_or_else(|| AssetError::InvalidFormat("RGBA16F size overflow".into()))?;
            if blocks.len() < need {
                return Err(AssetError::Codec(
                    "R16G16B16A16_FLOAT buffer truncated".into(),
                ));
            }
            let mut out = Vec::with_capacity(npx * 4);
            for px in blocks[..need].as_chunks::<8>().0 {
                let r = f16_to_f32(u16::from_le_bytes([px[0], px[1]]));
                let g = f16_to_f32(u16::from_le_bytes([px[2], px[3]]));
                let b = f16_to_f32(u16::from_le_bytes([px[4], px[5]]));
                let a = f16_to_f32(u16::from_le_bytes([px[6], px[7]]));
                out.extend_from_slice(&[
                    tonemap_hdr_to_u8(r),
                    tonemap_hdr_to_u8(g),
                    tonemap_hdr_to_u8(b),
                    hdr_alpha_to_u8(a),
                ]);
            }
            Ok(out)
        }
        24 => {
            let need = npx
                .checked_mul(4)
                .ok_or_else(|| AssetError::InvalidFormat("R10G10B10A2 size overflow".into()))?;
            if blocks.len() < need {
                return Err(AssetError::Codec(
                    "R10G10B10A2_UNORM buffer truncated".into(),
                ));
            }
            let mut out = Vec::with_capacity(npx * 4);
            for px in blocks[..need].as_chunks::<4>().0 {
                let v = u32::from_le_bytes(*px);
                let r = (((v & 0x3FF) * 255 + 511) / 1023) as u8;
                let g = ((((v >> 10) & 0x3FF) * 255 + 511) / 1023) as u8;
                let b = ((((v >> 20) & 0x3FF) * 255 + 511) / 1023) as u8;
                let a = (((v >> 30) & 0x3) * 85) as u8;
                out.extend_from_slice(&[r, g, b, a]);
            }
            Ok(out)
        }
        27..=32 => {
            if blocks.len() < npx * 4 {
                return Err(AssetError::Codec("RGBA8 buffer truncated".into()));
            }
            Ok(blocks[..npx * 4].to_vec())
        }
        34 => {
            let need = npx
                .checked_mul(4)
                .ok_or_else(|| AssetError::InvalidFormat("R16G16F size overflow".into()))?;
            if blocks.len() < need {
                return Err(AssetError::Codec("R16G16_FLOAT buffer truncated".into()));
            }
            let mut out = Vec::with_capacity(npx * 4);
            for px in blocks[..need].as_chunks::<4>().0 {
                let r = f16_to_f32(u16::from_le_bytes([px[0], px[1]]));
                let g = f16_to_f32(u16::from_le_bytes([px[2], px[3]]));
                out.extend_from_slice(&[tonemap_hdr_to_u8(r), tonemap_hdr_to_u8(g), 0, 255]);
            }
            Ok(out)
        }
        41 => {
            let need = npx
                .checked_mul(4)
                .ok_or_else(|| AssetError::InvalidFormat("R32F size overflow".into()))?;
            if blocks.len() < need {
                return Err(AssetError::Codec("R32_FLOAT buffer truncated".into()));
            }
            let mut out = Vec::with_capacity(npx * 4);
            for px in blocks[..need].as_chunks::<4>().0 {
                let v = tonemap_hdr_to_u8(f32::from_le_bytes(*px));
                out.extend_from_slice(&[v, v, v, 255]);
            }
            Ok(out)
        }
        49 => {
            let need = npx
                .checked_mul(2)
                .ok_or_else(|| AssetError::InvalidFormat("R8G8 size overflow".into()))?;
            if blocks.len() < need {
                return Err(AssetError::Codec("R8G8_UNORM buffer truncated".into()));
            }
            let mut out = Vec::with_capacity(npx * 4);
            for px in blocks[..need].as_chunks::<2>().0 {
                out.extend_from_slice(&[px[0], px[1], 0, 255]);
            }
            Ok(out)
        }
        53..=57 => {
            let need = npx
                .checked_mul(2)
                .ok_or_else(|| AssetError::InvalidFormat("R16 size overflow".into()))?;
            if blocks.len() < need {
                return Err(AssetError::Codec("R16 buffer truncated".into()));
            }
            let mut out = Vec::with_capacity(npx * 4);
            if dxgi == 54 {
                for px in blocks[..need].as_chunks::<2>().0 {
                    let v = tonemap_hdr_to_u8(f16_to_f32(u16::from_le_bytes(*px)));
                    out.extend_from_slice(&[v, v, v, 255]);
                }
            } else {
                for px in blocks[..need].as_chunks::<2>().0 {
                    let v = ((u16::from_le_bytes(*px) as u32 * 255 + 32767) / 65535) as u8;
                    out.extend_from_slice(&[v, v, v, 255]);
                }
            }
            Ok(out)
        }
        87..=93 => {
            if blocks.len() < npx * 4 {
                return Err(AssetError::Codec("BGRA8 buffer truncated".into()));
            }
            let mut out = vec![0u8; npx * 4];
            for i in 0..npx {
                out[i * 4] = blocks[i * 4 + 2];
                out[i * 4 + 1] = blocks[i * 4 + 1];
                out[i * 4 + 2] = blocks[i * 4];
                out[i * 4 + 3] = blocks[i * 4 + 3];
            }
            Ok(out)
        }
        61 => {
            let mut out = vec![255u8; npx * 4];
            for (i, &v) in blocks.iter().take(npx).enumerate() {
                out[i * 4] = v;
                out[i * 4 + 1] = v;
                out[i * 4 + 2] = v;
            }
            Ok(out)
        }
        65 => {
            let mut out = vec![255u8; npx * 4];
            for (i, &v) in blocks.iter().take(npx).enumerate() {
                out[i * 4] = v;
                out[i * 4 + 1] = v;
                out[i * 4 + 2] = v;
                out[i * 4 + 3] = v;
            }
            Ok(out)
        }
        other => Err(AssetError::Unverified(format!(
            "DXGI format {other} ({}) RGBA decode not yet implemented (use DDS export)",
            dxgi_format_name(other)
        ))),
    }
}

/// Convert IEEE-754 binary16 bits into `f32` without `unsafe`.
fn f16_to_f32(bits: u16) -> f32 {
    let sign = if (bits & 0x8000) != 0 {
        -1.0f32
    } else {
        1.0f32
    };
    let exp = (bits >> 10) & 0x1F;
    let mant = bits & 0x3FF;
    match exp {
        0 if mant == 0 => 0.0f32.copysign(sign),
        0 => sign * (mant as f32) * 2.0f32.powi(-24),
        31 if mant == 0 => sign * f32::INFINITY,
        31 => f32::NAN,
        _ => sign * (1.0 + (mant as f32) / 1024.0) * 2.0f32.powi((exp as i32) - 15),
    }
}

fn linear_to_srgb_u8(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let srgb = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Monotonic Reinhard tone-mapping with sRGB encoding for HDR preview buffers.
fn tonemap_hdr_to_u8(v: f32) -> u8 {
    if v.is_nan() {
        return 0;
    }
    if v.is_infinite() {
        return if v.is_sign_positive() { 255 } else { 0 };
    }
    let pos = v.max(0.0);
    linear_to_srgb_u8(pos / (1.0 + pos))
}

fn hdr_alpha_to_u8(a: f32) -> u8 {
    if a.is_nan() {
        return 0;
    }
    if a.is_infinite() {
        return if a.is_sign_positive() { 255 } else { 0 };
    }
    (a.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn expand_rgb565_u8(c: u16) -> [i32; 3] {
    let r5 = ((c >> 11) & 0x1F) as i32;
    let g6 = ((c >> 5) & 0x3F) as i32;
    let b5 = (c & 0x1F) as i32;
    [
        (r5 << 3) | (r5 >> 2),
        (g6 << 2) | (g6 >> 4),
        (b5 << 3) | (b5 >> 2),
    ]
}

/// Pure-Rust BC2 (`DXT3`) decoder: 8-byte explicit 4-bit alpha + 8-byte always-4-color RGB565 block.
fn decode_bc2(blocks: &[u8], w: usize, h: usize) -> AssetResult<Vec<u8>> {
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    let need = bw
        .checked_mul(bh)
        .and_then(|n| n.checked_mul(16))
        .ok_or_else(|| AssetError::InvalidFormat("BC2 buffer size overflow".into()))?;
    if blocks.len() < need {
        return Err(AssetError::Codec("BC2 buffer truncated".into()));
    }
    let mut out = vec![0u8; w * h * 4];
    for by in 0..bh {
        for bx in 0..bw {
            let boff = (by * bw + bx) * 16;
            let blk = &blocks[boff..boff + 16];
            let alpha_bits = u64::from_le_bytes(blk[0..8].try_into().unwrap());
            let c0 = u16::from_le_bytes([blk[8], blk[9]]);
            let c1 = u16::from_le_bytes([blk[10], blk[11]]);
            let idx_bits = u32::from_le_bytes(blk[12..16].try_into().unwrap());

            let p0 = expand_rgb565_u8(c0);
            let p1 = expand_rgb565_u8(c1);
            // BC2 always uses 4-color interpolation regardless of c0 <= c1.
            let palette = [
                p0,
                p1,
                [
                    (2 * p0[0] + p1[0] + 1) / 3,
                    (2 * p0[1] + p1[1] + 1) / 3,
                    (2 * p0[2] + p1[2] + 1) / 3,
                ],
                [
                    (p0[0] + 2 * p1[0] + 1) / 3,
                    (p0[1] + 2 * p1[1] + 1) / 3,
                    (p0[2] + 2 * p1[2] + 1) / 3,
                ],
            ];

            for ty in 0..4 {
                let y = by * 4 + ty;
                if y >= h {
                    continue;
                }
                for tx in 0..4 {
                    let x = bx * 4 + tx;
                    if x >= w {
                        continue;
                    }
                    let pi = ty * 4 + tx;
                    let ci = ((idx_bits >> (pi * 2)) & 0x3) as usize;
                    let a4 = ((alpha_bits >> (pi * 4)) & 0xF) as u8;
                    let col = palette[ci];
                    let doff = (y * w + x) * 4;
                    out[doff] = col[0] as u8;
                    out[doff + 1] = col[1] as u8;
                    out[doff + 2] = col[2] as u8;
                    out[doff + 3] = a4 * 17;
                }
            }
        }
    }
    Ok(out)
}

fn argb_u32_to_rgba(argb: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(argb.len() * 4);
    for &p in argb {
        // texture2ddecoder outputs 0xAARRGGBB on little-endian.
        let r = ((p >> 16) & 0xFF) as u8;
        let g = ((p >> 8) & 0xFF) as u8;
        let b = (p & 0xFF) as u8;
        let a = ((p >> 24) & 0xFF) as u8;
        out.extend_from_slice(&[r, g, b, a]);
    }
    out
}

/// Encode RGBA pixels into PNG.
pub fn encode_png_rgba(rgba: &[u8], w: u32, h: u32) -> AssetResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = Encoder::new(&mut out, w, h);
    enc.set_color(ColorType::Rgba);
    enc.set_depth(BitDepth::Eight);
    let mut wr = enc
        .write_header()
        .map_err(|e| AssetError::Codec(format!("PNG header error: {e}")))?;
    wr.write_image_data(rgba)
        .map_err(|e| AssetError::Codec(format!("PNG write error: {e}")))?;
    drop(wr);
    Ok(out)
}

const MAX_DECODED_PNG_DIM: u32 = 16_384;
const MAX_DECODED_PNG_RGBA_BYTES: usize = 256 * 1024 * 1024;

/// Decode a PNG byte slice into 8-bit RGBA pixels `(rgba, width, height)` with safety bounds.
pub fn decode_png_rgba(bytes: &[u8]) -> AssetResult<(Vec<u8>, u32, u32)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec
        .read_info()
        .map_err(|e| AssetError::Codec(format!("PNG decode error: {e}")))?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || w > MAX_DECODED_PNG_DIM || h > MAX_DECODED_PNG_DIM {
        return Err(AssetError::InvalidFormat(format!(
            "PNG dimensions {w}x{h} outside safe bounds (1..={MAX_DECODED_PNG_DIM})"
        )));
    }
    let rgba_len = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| AssetError::InvalidFormat("PNG pixel buffer overflow".into()))?;
    if rgba_len > MAX_DECODED_PNG_RGBA_BYTES {
        return Err(AssetError::InvalidFormat(
            "Decoded PNG exceeds 256 MiB safety cap".into(),
        ));
    }
    let out_buf_size = reader.output_buffer_size();
    if out_buf_size > MAX_DECODED_PNG_RGBA_BYTES {
        return Err(AssetError::InvalidFormat(
            "Decoded PNG frame exceeds 256 MiB safety cap".into(),
        ));
    }
    let mut raw = vec![0u8; out_buf_size];
    let frame = reader
        .next_frame(&mut raw)
        .map_err(|e| AssetError::Codec(format!("PNG frame error: {e}")))?;
    let slice = &raw[..frame.buffer_size()];
    let rgba = match frame.color_type {
        ColorType::Rgba => slice.to_vec(),
        ColorType::Rgb => {
            let mut out = Vec::with_capacity(rgba_len);
            for px in slice.as_chunks::<3>().0 {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        ColorType::Grayscale => {
            let mut out = Vec::with_capacity(rgba_len);
            for &g in slice {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(rgba_len);
            for px in slice.as_chunks::<2>().0 {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        other => {
            return Err(AssetError::Codec(format!(
                "unsupported expanded PNG color type: {other:?}"
            )));
        }
    };
    if rgba.len() != rgba_len {
        return Err(AssetError::InvalidFormat(
            "decoded PNG byte length mismatch".into(),
        ));
    }
    Ok((rgba, w, h))
}

/// Bilinear RGBA8 resizer used only when the user explicitly opts in to auto-resizing a PNG.
pub fn resize_rgba_bilinear(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u8> {
    if src_w == dst_w && src_h == dst_h {
        return src.to_vec();
    }
    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
    let x_ratio = if dst_w > 1 {
        (src_w - 1) as f32 / (dst_w - 1) as f32
    } else {
        0.0
    };
    let y_ratio = if dst_h > 1 {
        (src_h - 1) as f32 / (dst_h - 1) as f32
    } else {
        0.0
    };

    for y in 0..dst_h {
        let fy = y as f32 * y_ratio;
        let y0 = (fy.floor() as u32).min(src_h - 1);
        let y1 = (y0 + 1).min(src_h - 1);
        let dy = fy - y0 as f32;
        for x in 0..dst_w {
            let fx = x as f32 * x_ratio;
            let x0 = (fx.floor() as u32).min(src_w - 1);
            let x1 = (x0 + 1).min(src_w - 1);
            let dx = fx - x0 as f32;

            let i00 = ((y0 * src_w + x0) * 4) as usize;
            let i10 = ((y0 * src_w + x1) * 4) as usize;
            let i01 = ((y1 * src_w + x0) * 4) as usize;
            let i11 = ((y1 * src_w + x1) * 4) as usize;
            let o = ((y * dst_w + x) * 4) as usize;

            for c in 0..4 {
                let top = src[i00 + c] as f32 * (1.0 - dx) + src[i10 + c] as f32 * dx;
                let bot = src[i01 + c] as f32 * (1.0 - dx) + src[i11 + c] as f32 * dx;
                let val = top * (1.0 - dy) + bot * dy;
                out[o + c] = val.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Extract a single channel view (R/G/B/A or full RGBA) as PNG for texture inspection.
pub fn encode_png_channel(rgba: &[u8], w: u32, h: u32, view: ChannelView) -> AssetResult<Vec<u8>> {
    if view == ChannelView::Rgba {
        return encode_png_rgba(rgba, w, h);
    }
    let mut filtered = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        let v = match view {
            ChannelView::R => px[0],
            ChannelView::G => px[1],
            ChannelView::B => px[2],
            ChannelView::A => px[3],
            ChannelView::Rgba => unreachable!(),
        };
        filtered.extend_from_slice(&[v, v, v, 255]);
    }
    encode_png_rgba(&filtered, w, h)
}

/// Box-filter downsample an RGBA8 image by 2x (clamping minimum dimension to 1x1).
pub fn downsample_box2(src: &[u8], w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    let nw = (w / 2).max(1);
    let nh = (h / 2).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0u32; 4];
            let mut cnt = 0u32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = (x * 2 + dx).min(w - 1);
                    let sy = (y * 2 + dy).min(h - 1);
                    let off = ((sy * w + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += src[off + c] as u32;
                    }
                    cnt += 1;
                }
            }
            let doff = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                out[doff + c] = (sum[c] / cnt) as u8;
            }
        }
    }
    (nw, nh, out)
}

/// Generate a box-filtered RGBA8 mip chain of length `levels` (largest level first).
pub fn generate_rgba_mip_chain(
    rgba: &[u8],
    w: u32,
    h: u32,
    levels: u32,
) -> Vec<(u32, u32, Vec<u8>)> {
    let count = levels.max(1) as usize;
    let mut chain = Vec::with_capacity(count);
    chain.push((w, h, rgba.to_vec()));
    for i in 1..count {
        let (pw, ph, ref prev) = chain[i - 1];
        chain.push(downsample_box2(prev, pw, ph));
    }
    chain
}

/// Pure-Rust PNG/RGBA -> DXGI encoder supporting uncompressed RGBA8/BGRA8/R8G8/R16/R10G10B10A2/R8/A8
/// plus clean-room BC1, BC2, BC3, BC4, BC5, and BC7 block encoders (zero external C/ISPC binaries required).
pub fn encode_rgba_to_bc(rgba: &[u8], w: u32, h: u32, dxgi: u32) -> AssetResult<Vec<u8>> {
    let npx = (w as usize) * (h as usize);
    if rgba.len() != npx * 4 {
        return Err(AssetError::InvalidFormat(
            "RGBA buffer length mismatch".into(),
        ));
    }
    match dxgi {
        24 => {
            let mut out = Vec::with_capacity(npx * 4);
            for px in rgba.as_chunks::<4>().0 {
                let r10 = (px[0] as u32 * 1023 + 127) / 255;
                let g10 = (px[1] as u32 * 1023 + 127) / 255;
                let b10 = (px[2] as u32 * 1023 + 127) / 255;
                let a2 = (px[3] as u32 * 3 + 127) / 255;
                let packed = r10 | (g10 << 10) | (b10 << 20) | (a2 << 30);
                out.extend_from_slice(&packed.to_le_bytes());
            }
            Ok(out)
        }
        27..=32 => Ok(rgba.to_vec()),
        49 => {
            let mut out = Vec::with_capacity(npx * 2);
            for px in rgba.as_chunks::<4>().0 {
                out.extend_from_slice(&[px[0], px[1]]);
            }
            Ok(out)
        }
        56 => {
            let mut out = Vec::with_capacity(npx * 2);
            for px in rgba.as_chunks::<4>().0 {
                out.extend_from_slice(&((px[0] as u16) * 257).to_le_bytes());
            }
            Ok(out)
        }
        87..=93 => {
            let mut out = Vec::with_capacity(npx * 4);
            for px in rgba.as_chunks::<4>().0 {
                out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
            Ok(out)
        }
        61 => Ok(rgba.as_chunks::<4>().0.iter().map(|p| p[0]).collect()),
        65 => Ok(rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect()),
        70..=72 => Ok(encode_bc1(rgba, w as usize, h as usize)),
        73..=75 => Ok(encode_bc2(rgba, w as usize, h as usize)),
        76..=78 => Ok(encode_bc3(rgba, w as usize, h as usize)),
        79..=80 => Ok(crate::texture::bcn::encode_bc4(
            rgba, w as usize, h as usize, false,
        )),
        81 => Ok(crate::texture::bcn::encode_bc4(
            rgba, w as usize, h as usize, true,
        )),
        82..=83 => Ok(crate::texture::bcn::encode_bc5(
            rgba, w as usize, h as usize, false,
        )),
        84 => Ok(crate::texture::bcn::encode_bc5(
            rgba, w as usize, h as usize, true,
        )),
        97..=99 => Ok(crate::texture::bcn::encode_bc7(
            rgba, w as usize, h as usize,
        )),
        other => Err(AssetError::WriteRefused(format!(
            "PNG re-encode to DXGI {other} ({}) is not supported in pure Rust yet; supply a matching DDS file instead",
            dxgi_format_name(other)
        ))),
    }
}

fn encode_bc2(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    let mut out = Vec::with_capacity(bw * bh * 16);
    for by in 0..bh {
        for bx in 0..bw {
            let mut block = [[0u8; 4]; 16];
            let mut alpha_bits = 0u64;
            let mut min_rgb = [255u8; 3];
            let mut max_rgb = [0u8; 3];
            for ty in 0..4 {
                for tx in 0..4 {
                    let x = (bx * 4 + tx).min(w - 1);
                    let y = (by * 4 + ty).min(h - 1);
                    let off = (y * w + x) * 4;
                    let px: [u8; 4] = rgba[off..off + 4].try_into().unwrap();
                    let pi = ty * 4 + tx;
                    let a4 = ((px[3] as u64 * 15 + 127) / 255).min(15);
                    alpha_bits |= a4 << (pi * 4);
                    for c in 0..3 {
                        min_rgb[c] = min_rgb[c].min(px[c]);
                        max_rgb[c] = max_rgb[c].max(px[c]);
                    }
                    block[pi] = px;
                }
            }
            // BC2 always decodes in 4-color RGB565 interpolation mode.
            let c0 = pack_rgb565(max_rgb[0], max_rgb[1], max_rgb[2]);
            let c1 = pack_rgb565(min_rgb[0], min_rgb[1], min_rgb[2]);
            let p0 = expand_rgb565_u8(c0);
            let p1 = expand_rgb565_u8(c1);
            let palette = [
                p0,
                p1,
                [
                    (2 * p0[0] + p1[0] + 1) / 3,
                    (2 * p0[1] + p1[1] + 1) / 3,
                    (2 * p0[2] + p1[2] + 1) / 3,
                ],
                [
                    (p0[0] + 2 * p1[0] + 1) / 3,
                    (p0[1] + 2 * p1[1] + 1) / 3,
                    (p0[2] + 2 * p1[2] + 1) / 3,
                ],
            ];
            let mut idx_bits = 0u32;
            for (i, px) in block.iter().enumerate() {
                let mut best = 0u32;
                let mut best_dist = i64::MAX;
                for (k, pal) in palette.iter().enumerate() {
                    let dr = px[0] as i64 - pal[0] as i64;
                    let dg = px[1] as i64 - pal[1] as i64;
                    let db = px[2] as i64 - pal[2] as i64;
                    let d = dr * dr + dg * dg + db * db;
                    if d < best_dist {
                        best_dist = d;
                        best = k as u32;
                    }
                }
                idx_bits |= best << (i * 2);
            }
            out.extend_from_slice(&alpha_bits.to_le_bytes());
            out.extend_from_slice(&c0.to_le_bytes());
            out.extend_from_slice(&c1.to_le_bytes());
            out.extend_from_slice(&idx_bits.to_le_bytes());
        }
    }
    out
}

fn pack_rgb565(r: u8, g: u8, b: u8) -> u16 {
    let r5 = (r as u16) >> 3;
    let g6 = (g as u16) >> 2;
    let b5 = (b as u16) >> 3;
    (r5 << 11) | (g6 << 5) | b5
}

fn unpack_rgb565(c: u16) -> [i32; 3] {
    let r = (((c >> 11) & 0x1F) * 255 / 31) as i32;
    let g = (((c >> 5) & 0x3F) * 255 / 63) as i32;
    let b = ((c & 0x1F) * 255 / 31) as i32;
    [r, g, b]
}

fn encode_bc1_block(pixels: &[[u8; 4]; 16]) -> [u8; 8] {
    let mut min_rgb = [255u8; 3];
    let mut max_rgb = [0u8; 3];
    for p in pixels {
        for c in 0..3 {
            min_rgb[c] = min_rgb[c].min(p[c]);
            max_rgb[c] = max_rgb[c].max(p[c]);
        }
    }
    let mut c0 = pack_rgb565(max_rgb[0], max_rgb[1], max_rgb[2]);
    let mut c1 = pack_rgb565(min_rgb[0], min_rgb[1], min_rgb[2]);
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    let p0 = unpack_rgb565(c0);
    let p1 = unpack_rgb565(c1);
    let palette: [[i32; 3]; 4] = if c0 > c1 {
        [
            p0,
            p1,
            [
                (2 * p0[0] + p1[0]) / 3,
                (2 * p0[1] + p1[1]) / 3,
                (2 * p0[2] + p1[2]) / 3,
            ],
            [
                (p0[0] + 2 * p1[0]) / 3,
                (p0[1] + 2 * p1[1]) / 3,
                (p0[2] + 2 * p1[2]) / 3,
            ],
        ]
    } else {
        [
            p0,
            p1,
            [
                (p0[0] + p1[0]) / 2,
                (p0[1] + p1[1]) / 2,
                (p0[2] + p1[2]) / 2,
            ],
            [0, 0, 0],
        ]
    };

    let mut idx_bits = 0u32;
    for (i, px) in pixels.iter().enumerate() {
        let mut best = 0u32;
        let mut best_dist = i64::MAX;
        for (k, pal) in palette.iter().enumerate() {
            let dr = px[0] as i64 - pal[0] as i64;
            let dg = px[1] as i64 - pal[1] as i64;
            let db = px[2] as i64 - pal[2] as i64;
            let d = dr * dr + dg * dg + db * db;
            if d < best_dist {
                best_dist = d;
                best = k as u32;
            }
        }
        idx_bits |= best << (i * 2);
    }
    let mut out = [0u8; 8];
    out[0..2].copy_from_slice(&c0.to_le_bytes());
    out[2..4].copy_from_slice(&c1.to_le_bytes());
    out[4..8].copy_from_slice(&idx_bits.to_le_bytes());
    out
}

fn encode_bc1(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    let mut out = Vec::with_capacity(bw * bh * 8);
    for by in 0..bh {
        for bx in 0..bw {
            let mut block = [[0u8; 4]; 16];
            for ty in 0..4 {
                for tx in 0..4 {
                    let x = (bx * 4 + tx).min(w - 1);
                    let y = (by * 4 + ty).min(h - 1);
                    let off = (y * w + x) * 4;
                    block[ty * 4 + tx].copy_from_slice(&rgba[off..off + 4]);
                }
            }
            out.extend_from_slice(&encode_bc1_block(&block));
        }
    }
    out
}

fn encode_bc3(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    let mut out = Vec::with_capacity(bw * bh * 16);
    for by in 0..bh {
        for bx in 0..bw {
            let mut block = [[0u8; 4]; 16];
            let mut a0 = 0u8;
            let mut a1 = 255u8;
            for ty in 0..4 {
                for tx in 0..4 {
                    let x = (bx * 4 + tx).min(w - 1);
                    let y = (by * 4 + ty).min(h - 1);
                    let off = (y * w + x) * 4;
                    let px: [u8; 4] = rgba[off..off + 4].try_into().unwrap();
                    a0 = a0.max(px[3]);
                    a1 = a1.min(px[3]);
                    block[ty * 4 + tx] = px;
                }
            }
            // 8-entry interpolated alpha block
            let mut a_bits = 0u64;
            let ap: [i32; 8] = if a0 > a1 {
                [
                    a0 as i32,
                    a1 as i32,
                    (6 * a0 as i32 + a1 as i32) / 7,
                    (5 * a0 as i32 + 2 * a1 as i32) / 7,
                    (4 * a0 as i32 + 3 * a1 as i32) / 7,
                    (3 * a0 as i32 + 4 * a1 as i32) / 7,
                    (2 * a0 as i32 + 5 * a1 as i32) / 7,
                    (a0 as i32 + 6 * a1 as i32) / 7,
                ]
            } else {
                [a0 as i32; 8]
            };
            for (i, px) in block.iter().enumerate() {
                let mut best = 0u64;
                let mut best_d = i32::MAX;
                for (k, &av) in ap.iter().enumerate() {
                    let d = (px[3] as i32 - av).abs();
                    if d < best_d {
                        best_d = d;
                        best = k as u64;
                    }
                }
                a_bits |= best << (i * 3);
            }
            out.push(a0);
            out.push(a1);
            out.extend_from_slice(&a_bits.to_le_bytes()[0..6]);
            out.extend_from_slice(&encode_bc1_block(&block));
        }
    }
    out
}

/// Write a DX10-header DDS file carrying all supplied mip levels (largest first).
pub fn encode_dds_dx10(levels: &[Vec<u8>], w: u32, h: u32, dxgi: u32) -> AssetResult<Vec<u8>> {
    if levels.is_empty() {
        return Err(AssetError::InvalidFormat(
            "DDS requires at least 1 mip level".into(),
        ));
    }
    let mut out = Vec::with_capacity(148 + levels.iter().map(Vec::len).sum::<usize>());
    let put = |buf: &mut Vec<u8>, v: u32| buf.extend_from_slice(&v.to_le_bytes());

    put(&mut out, 0x2053_4444); // "DDS "
    put(&mut out, 124);
    let flags = 0x1 | 0x2 | 0x4 | 0x1000 | 0x80000 | if levels.len() > 1 { 0x20000 } else { 0 };
    put(&mut out, flags);
    put(&mut out, h);
    put(&mut out, w);
    put(&mut out, levels[0].len() as u32);
    put(&mut out, 0); // depth
    put(&mut out, levels.len() as u32);
    for _ in 0..11 {
        put(&mut out, 0);
    }
    put(&mut out, 32); // ddspf size
    put(&mut out, 0x4); // DDPF_FOURCC
    out.extend_from_slice(b"DX10");
    for _ in 0..5 {
        put(&mut out, 0);
    }
    let caps = 0x1000 | if levels.len() > 1 { 0x8 | 0x400000 } else { 0 };
    put(&mut out, caps);
    for _ in 0..4 {
        put(&mut out, 0);
    }
    // DDS_HEADER_DXT10
    put(&mut out, dxgi);
    put(&mut out, 3); // D3D10_RESOURCE_DIMENSION_TEXTURE2D
    put(&mut out, 0);
    put(&mut out, 1); // arraySize
    put(&mut out, 0);
    for lv in levels {
        out.extend_from_slice(lv);
    }
    Ok(out)
}

/// Parse a DX10 DDS file (or legacy DXT1/DXT3/DXT5 FourCC DDS) for lossless texture replacement.
pub fn parse_dds(bytes: &[u8]) -> AssetResult<DdsImage> {
    if bytes.len() < 128 || &bytes[0..4] != b"DDS " {
        return Err(AssetError::InvalidFormat("not a DDS file".into()));
    }
    let u32le = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
    let h = u32le(12);
    let w = u32le(16);
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return Err(AssetError::InvalidFormat(format!(
            "DDS dimensions {w}x{h} outside allowed range"
        )));
    }
    let mips = u32le(28).max(1);
    if mips > 16 {
        return Err(AssetError::InvalidFormat(format!(
            "DDS mip count {mips} exceeds maximum (16)"
        )));
    }
    let fourcc = &bytes[84..88];
    let (dxgi, mut cursor) = if fourcc == b"DX10" {
        if bytes.len() < 148 {
            return Err(AssetError::InvalidFormat(
                "truncated DX10 DDS header".into(),
            ));
        }
        (u32le(128), 148usize)
    } else if fourcc == b"DXT1" {
        (71, 128)
    } else if fourcc == b"DXT3" {
        (74, 128)
    } else if fourcc == b"DXT5" {
        (77, 128)
    } else {
        return Err(AssetError::Unverified(format!(
            "unsupported DDS FourCC {:?}",
            String::from_utf8_lossy(fourcc)
        )));
    };
    let (block_dim, elem_bytes) = dxgi_block_info(dxgi)
        .ok_or_else(|| AssetError::Unverified(format!("unsupported DDS DXGI format {dxgi}")))?;
    let mut levels = Vec::with_capacity(mips as usize);
    for i in 0..mips {
        let lw = (w >> i).max(1);
        let lh = (h >> i).max(1);
        let len = (lw.div_ceil(block_dim) as usize)
            .checked_mul(lh.div_ceil(block_dim) as usize)
            .and_then(|v| v.checked_mul(elem_bytes))
            .ok_or_else(|| AssetError::InvalidFormat("DDS mip size overflow".into()))?;
        let end = cursor
            .checked_add(len)
            .ok_or_else(|| AssetError::InvalidFormat("DDS mip overflow".into()))?;
        if end > bytes.len() {
            return Err(AssetError::InvalidFormat("DDS payload truncated".into()));
        }
        levels.push(bytes[cursor..end].to_vec());
        cursor = end;
    }
    Ok(DdsImage {
        width: w,
        height: h,
        mips,
        dxgi,
        levels,
    })
}

pub(crate) fn decompress_zlib_exact(src: &[u8], expected: usize) -> AssetResult<Vec<u8>> {
    const MAX_ZLIB_BYTES: usize = 256 * 1024 * 1024;
    if expected > MAX_ZLIB_BYTES {
        return Err(AssetError::Codec(format!(
            "zlib expected size {expected} exceeds safety limit ({MAX_ZLIB_BYTES})"
        )));
    }
    let dec = ZlibDecoder::new(src);
    let mut out = Vec::with_capacity(expected.min(16 * 1024 * 1024));
    dec.take((expected as u64).saturating_add(1))
        .read_to_end(&mut out)
        .map_err(|e| AssetError::Codec(format!("zlib inflate error: {e}")))?;
    if out.len() != expected {
        return Err(AssetError::Codec(format!(
            "zlib size mismatch: got {}, expected {expected}",
            out.len()
        )));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_roundtrip_and_bilinear_resize() {
        let mut rgba = Vec::with_capacity(4 * 4 * 4);
        for y in 0..4u8 {
            for x in 0..4u8 {
                rgba.extend_from_slice(&[x * 60, y * 60, 128, 255]);
            }
        }
        let png_bytes = encode_png_rgba(&rgba, 4, 4).unwrap();
        let (decoded, w, h) = decode_png_rgba(&png_bytes).unwrap();
        assert_eq!((w, h), (4, 4));
        assert_eq!(decoded, rgba);

        let resized = resize_rgba_bilinear(&decoded, 4, 4, 8, 8);
        assert_eq!(resized.len(), 8 * 8 * 4);
        assert_eq!(resized[0..4], rgba[0..4]);
        assert_eq!(resized[(8 * 8 - 1) * 4..], rgba[(4 * 4 - 1) * 4..]);
    }

    #[test]
    fn decompress_zlib_exact_rejects_bomb_and_excess_dims() {
        use flate2::write::ZlibEncoder;
        use flate2::Compression;
        use std::io::Write;
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
        enc.write_all(&vec![0u8; 64 * 1024]).unwrap();
        let compressed = enc.finish().unwrap();
        assert!(decompress_zlib_exact(&compressed, 1024).is_err());
        assert!(decode_blocks_to_rgba(&[], 0, 16, 28).is_err());
        assert!(decode_blocks_to_rgba(&[], 32768, 32768, 28).is_err());
    }

    fn f32_to_f16_bits(val: f32) -> u16 {
        if val.is_nan() {
            return 0x7E00;
        }
        let bits = val.to_bits();
        let sign = ((bits >> 16) & 0x8000) as u16;
        let exp = ((bits >> 23) & 0xFF) as i32;
        let mant = bits & 0x7FFFFF;
        if exp == 255 {
            return sign | 0x7C00;
        }
        let new_exp = exp - 127 + 15;
        if new_exp >= 31 {
            return sign | 0x7C00;
        }
        if new_exp <= 0 {
            if new_exp < -10 {
                return sign;
            }
            let m = (mant | 0x800000) >> (1 - new_exp + 13);
            return sign | (m as u16);
        }
        sign | ((new_exp as u16) << 10) | ((mant >> 13) as u16)
    }

    #[test]
    fn bc2_roundtrip_and_c0_le_c1_four_color_mode() {
        let mut rgba = Vec::with_capacity(4 * 4 * 4);
        for i in 0..16u8 {
            rgba.extend_from_slice(&[240, i * 16, 255 - i * 16, i * 17]);
        }
        let enc = encode_rgba_to_bc(&rgba, 4, 4, 74).unwrap();
        assert_eq!(enc.len(), 16);
        let dec = decode_blocks_to_rgba(&enc, 4, 4, 74).unwrap();
        assert_eq!(dec.len(), 4 * 4 * 4);
        for i in 0..16 {
            assert_eq!(dec[i * 4 + 3], i as u8 * 17);
        }

        // Verify c0 <= c1 still uses 4-color interpolation (not BC1 transparent mode).
        let mut raw = [0u8; 16];
        raw[0..8].copy_from_slice(&0xFFFF_FFFF_FFFF_FFFFu64.to_le_bytes());
        raw[8..10].copy_from_slice(&0x0000u16.to_le_bytes()); // c0 = black
        raw[10..12].copy_from_slice(&0xFFFFu16.to_le_bytes()); // c1 = white
        raw[12..16].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // index 3 everywhere
        let dec4 = decode_blocks_to_rgba(&raw, 4, 4, 74).unwrap();
        assert_eq!(&dec4[0..4], &[170, 170, 170, 255]);
    }

    #[test]
    fn bc6h_typeless_decodes_as_unsigned() {
        let block = [0u8; 16];
        let dec = decode_blocks_to_rgba(&block, 4, 4, 94).unwrap();
        assert_eq!(dec.len(), 4 * 4 * 4);
    }

    #[test]
    fn hdr_float_formats_decode_safely_with_nan_inf_subnormal() {
        // R16G16B16A16_FLOAT (DXGI 10): 4 pixels
        let mut rgba16f = Vec::with_capacity(4 * 8);
        let pixels: [(u16, u16, u16, u16); 4] = [
            (
                f32_to_f16_bits(4.0),
                f32_to_f16_bits(1.0),
                f32_to_f16_bits(0.0),
                f32_to_f16_bits(0.5),
            ),
            (0x0001, 0x7E00, 0x7C00, 0xFC00), // subnormal, NaN, +Inf, -Inf
            (
                f32_to_f16_bits(-2.0),
                f32_to_f16_bits(0.25),
                f32_to_f16_bits(2.0),
                f32_to_f16_bits(1.0),
            ),
            (
                f32_to_f16_bits(0.0),
                f32_to_f16_bits(0.0),
                f32_to_f16_bits(0.0),
                f32_to_f16_bits(0.0),
            ),
        ];
        for (r, g, b, a) in pixels {
            rgba16f.extend_from_slice(&r.to_le_bytes());
            rgba16f.extend_from_slice(&g.to_le_bytes());
            rgba16f.extend_from_slice(&b.to_le_bytes());
            rgba16f.extend_from_slice(&a.to_le_bytes());
        }
        let dec10 = decode_blocks_to_rgba(&rgba16f, 2, 2, 10).unwrap();
        assert_eq!(dec10.len(), 16);
        assert!(dec10[0] > dec10[1]); // 4.0 > 1.0 monotonically after Reinhard
        assert_eq!(dec10[2], 0);
        assert_eq!(dec10[3], 128);
        assert_eq!(dec10[5], 0); // NaN -> 0
        assert_eq!(dec10[6], 255); // +Inf -> 255
        assert_eq!(dec10[7], 0); // -Inf alpha -> 0
        assert_eq!(dec10[8], 0); // negative -> 0

        // R16G16_FLOAT (DXGI 34)
        let mut rg16f = Vec::new();
        rg16f.extend_from_slice(&f32_to_f16_bits(1.0).to_le_bytes());
        rg16f.extend_from_slice(&f32_to_f16_bits(0.0).to_le_bytes());
        let dec34 = decode_blocks_to_rgba(&rg16f, 1, 1, 34).unwrap();
        assert!(dec34[0] > 180);
        assert_eq!(dec34[1..4], [0, 0, 255]);

        // R32_FLOAT (DXGI 41)
        let mut r32f = Vec::new();
        for v in [0.0f32, 1.0, f32::NAN, f32::INFINITY] {
            r32f.extend_from_slice(&v.to_le_bytes());
        }
        let dec41 = decode_blocks_to_rgba(&r32f, 2, 2, 41).unwrap();
        assert_eq!(dec41[0], 0);
        assert!(dec41[4] > 180);
        assert_eq!(dec41[8], 0);
        assert_eq!(dec41[12], 255);
    }

    #[test]
    fn r10g10b10a2_r8g8_and_r16_family_roundtrip() {
        // R10G10B10A2_UNORM (DXGI 24)
        let rgba24 = [255u8, 128, 0, 170];
        let enc24 = encode_rgba_to_bc(&rgba24, 1, 1, 24).unwrap();
        let dec24 = decode_blocks_to_rgba(&enc24, 1, 1, 24).unwrap();
        assert_eq!(dec24, [255, 128, 0, 170]);

        // R8G8_UNORM (DXGI 49)
        let rgba49 = [42u8, 200, 99, 10];
        let enc49 = encode_rgba_to_bc(&rgba49, 1, 1, 49).unwrap();
        let dec49 = decode_blocks_to_rgba(&enc49, 1, 1, 49).unwrap();
        assert_eq!(dec49, [42, 200, 0, 255]);

        // R16_UNORM (DXGI 56) & siblings 53, 55, 57
        let enc56 = encode_rgba_to_bc(&[128, 0, 0, 255], 1, 1, 56).unwrap();
        for dxgi in [53u32, 55, 56, 57] {
            let dec = decode_blocks_to_rgba(&enc56, 1, 1, dxgi).unwrap();
            assert_eq!(dec, [128, 128, 128, 255]);
        }

        // R16_FLOAT (DXGI 54)
        let enc54 = f32_to_f16_bits(1.0).to_le_bytes();
        let dec54 = decode_blocks_to_rgba(&enc54, 1, 1, 54).unwrap();
        assert!(dec54[0] > 180 && dec54[0] == dec54[1] && dec54[1] == dec54[2] && dec54[3] == 255);
    }

    #[test]
    fn parse_dds_accepts_dxt3_and_decoders_reject_truncation() {
        let mut dds = vec![0u8; 128 + 16];
        dds[0..4].copy_from_slice(b"DDS ");
        dds[4..8].copy_from_slice(&124u32.to_le_bytes());
        dds[12..16].copy_from_slice(&4u32.to_le_bytes());
        dds[16..20].copy_from_slice(&4u32.to_le_bytes());
        dds[28..32].copy_from_slice(&1u32.to_le_bytes());
        dds[84..88].copy_from_slice(b"DXT3");
        let parsed = parse_dds(&dds).unwrap();
        assert_eq!(parsed.dxgi, 74);
        assert_eq!(parsed.levels[0].len(), 16);

        for dxgi in [10u32, 24, 34, 41, 49, 53, 54, 55, 56, 57, 74] {
            assert!(decode_blocks_to_rgba(&[0u8; 1], 4, 4, dxgi).is_err());
        }
    }
}
