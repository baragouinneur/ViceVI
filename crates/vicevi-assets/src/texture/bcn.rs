//! Pure-Rust zero-`unsafe` BC4, BC5, and BC7 block encoders.
//!
//! Matches Direct3D / DXGI block specifications for round-trip encoding with `texture2ddecoder`:
//! - BC4 (`79..=80` UNORM, `81` SNORM): 8 bytes per 4x4 block (R channel).
//! - BC5 (`82..=83` UNORM, `84` SNORM): 16 bytes per 4x4 block (R + G channels).
//! - BC7 (`97..=99` TYPELESS/UNORM/UNORM_SRGB): 16 bytes per 4x4 block, selecting the lower
//!   exact-SSE encoding between Mode 6 (7-bit RGBA + unique P-bits, 4-bit indices) and Mode 5
//!   (rotation 0, 7-bit RGB + 8-bit A, separate 2-bit color & alpha indices).

const BC7_WEIGHTS_4: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];
const BC7_WEIGHTS_2: [i32; 4] = [0, 21, 43, 64];

#[inline]
fn lerp_bc7(e0: i32, e1: i32, w: i32) -> i32 {
    ((64 - w) * e0 + w * e1 + 32) >> 6
}

/// MSB-LSB bit writer producing a 128-bit BC7 block with zero `unsafe`.
struct BitWriter128 {
    bits: u128,
    pos: u32,
}

impl BitWriter128 {
    fn new() -> Self {
        Self { bits: 0, pos: 0 }
    }

    #[inline]
    fn write(&mut self, value: u64, count: u32) {
        let mask = if count == 64 {
            u64::MAX
        } else {
            (1u64 << count) - 1
        };
        self.bits |= ((value & mask) as u128) << self.pos;
        self.pos += count;
    }

    fn finish(self) -> [u8; 16] {
        debug_assert_eq!(self.pos, 128, "BC7 block must be exactly 128 bits");
        self.bits.to_le_bytes()
    }
}

fn gather_block_rgba(rgba: &[u8], w: usize, h: usize, bx: usize, by: usize) -> [[u8; 4]; 16] {
    let mut block = [[0u8; 4]; 16];
    for ty in 0..4 {
        let y = (by * 4 + ty).min(h - 1);
        for tx in 0..4 {
            let x = (bx * 4 + tx).min(w - 1);
            let off = (y * w + x) * 4;
            block[ty * 4 + tx].copy_from_slice(&rgba[off..off + 4]);
        }
    }
    block
}

fn pack_bc4_block(e0: u8, e1: u8, indices: &[u8; 16]) -> [u8; 8] {
    let mut idx_bits = 0u64;
    for (i, &idx) in indices.iter().enumerate() {
        idx_bits |= (idx as u64 & 0x7) << (i * 3);
    }
    let mut out = [0u8; 8];
    out[0] = e0;
    out[1] = e1;
    out[2..8].copy_from_slice(&idx_bits.to_le_bytes()[0..6]);
    out
}

fn eval_scalar_palette_u8(vals: &[u8; 16], palette: &[i32; 8]) -> ([u8; 16], u64) {
    let mut indices = [0u8; 16];
    let mut sse = 0u64;
    for (i, &v) in vals.iter().enumerate() {
        let vi = v as i32;
        let mut best_idx = 0u8;
        let mut best_err = i32::MAX;
        for (k, &pv) in palette.iter().enumerate() {
            let d = vi - pv;
            let err = d * d;
            if err < best_err {
                best_err = err;
                best_idx = k as u8;
            }
        }
        indices[i] = best_idx;
        sse += best_err as u64;
    }
    (indices, sse)
}

/// Encode 16 scalar `u8` samples into an 8-byte BC4 UNORM block.
pub fn encode_bc4_channel_unorm(vals: &[u8; 16]) -> [u8; 8] {
    let mut min_v = 255u8;
    let mut max_v = 0u8;
    let mut has_extreme = false;
    let mut has_interior = false;
    let mut in_min = 255u8;
    let mut in_max = 0u8;

    for &v in vals {
        min_v = min_v.min(v);
        max_v = max_v.max(v);
        if v == 0 || v == 255 {
            has_extreme = true;
        } else {
            has_interior = true;
            in_min = in_min.min(v);
            in_max = in_max.max(v);
        }
    }

    if max_v == min_v {
        return [max_v, min_v, 0, 0, 0, 0, 0, 0];
    }

    // Mode A: 8-entry interpolated palette (e0 > e1).
    let (e0_a, e1_a) = (max_v, min_v);
    let pal_a = [
        e0_a as i32,
        e1_a as i32,
        (6 * e0_a as i32 + e1_a as i32) / 7,
        (5 * e0_a as i32 + 2 * e1_a as i32) / 7,
        (4 * e0_a as i32 + 3 * e1_a as i32) / 7,
        (3 * e0_a as i32 + 4 * e1_a as i32) / 7,
        (2 * e0_a as i32 + 5 * e1_a as i32) / 7,
        (e0_a as i32 + 6 * e1_a as i32) / 7,
    ];
    let (mut best_idx, best_sse) = eval_scalar_palette_u8(vals, &pal_a);
    let mut best_e0 = e0_a;
    let mut best_e1 = e1_a;

    // Mode B: 6-entry interpolated + literal 0 & 255 (e0 <= e1).
    if has_extreme && has_interior {
        let (e0_b, e1_b) = (in_min, in_max);
        let pal_b = [
            e0_b as i32,
            e1_b as i32,
            (4 * e0_b as i32 + e1_b as i32) / 5,
            (3 * e0_b as i32 + 2 * e1_b as i32) / 5,
            (2 * e0_b as i32 + 3 * e1_b as i32) / 5,
            (e0_b as i32 + 4 * e1_b as i32) / 5,
            0,
            255,
        ];
        let (idx_b, sse_b) = eval_scalar_palette_u8(vals, &pal_b);
        if sse_b < best_sse {
            best_idx = idx_b;
            best_e0 = e0_b;
            best_e1 = e1_b;
        }
    }

    pack_bc4_block(best_e0, best_e1, &best_idx)
}

/// Encode 16 scalar `u8` samples mapped to `[-127..=127]` into an 8-byte BC4 SNORM block.
pub fn encode_bc4_channel_snorm(vals: &[u8; 16]) -> [u8; 8] {
    let mut svals = [0i8; 16];
    let mut min_s = 127i8;
    let mut max_s = -127i8;
    for (i, &v) in vals.iter().enumerate() {
        let s = (((v as i32 * 254 + 127) / 255) - 127).clamp(-127, 127) as i8;
        svals[i] = s;
        min_s = min_s.min(s);
        max_s = max_s.max(s);
    }
    if max_s == min_s {
        return [max_s as u8, min_s as u8, 0, 0, 0, 0, 0, 0];
    }

    // 8-entry signed interpolated palette (e0 > e1 in signed i8).
    let (e0, e1) = (max_s as i32, min_s as i32);
    let pal = [
        e0,
        e1,
        (6 * e0 + e1) / 7,
        (5 * e0 + 2 * e1) / 7,
        (4 * e0 + 3 * e1) / 7,
        (3 * e0 + 4 * e1) / 7,
        (2 * e0 + 5 * e1) / 7,
        (e0 + 6 * e1) / 7,
    ];
    let mut indices = [0u8; 16];
    for (i, &sv) in svals.iter().enumerate() {
        let svi = sv as i32;
        let mut best_k = 0u8;
        let mut best_err = i32::MAX;
        for (k, &pv) in pal.iter().enumerate() {
            let d = svi - pv;
            let err = d * d;
            if err < best_err {
                best_err = err;
                best_k = k as u8;
            }
        }
        indices[i] = best_k;
    }
    pack_bc4_block(max_s as u8, min_s as u8, &indices)
}

/// Encode RGBA8 pixels to linear BC4 (`R` channel only, 8 bytes per 4x4 block).
pub fn encode_bc4(rgba: &[u8], w: usize, h: usize, signed: bool) -> Vec<u8> {
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    let mut out = Vec::with_capacity(bw * bh * 8);
    for by in 0..bh {
        for bx in 0..bw {
            let block = gather_block_rgba(rgba, w, h, bx, by);
            let mut r = [0u8; 16];
            for (i, px) in block.iter().enumerate() {
                r[i] = px[0];
            }
            let encoded = if signed {
                encode_bc4_channel_snorm(&r)
            } else {
                encode_bc4_channel_unorm(&r)
            };
            out.extend_from_slice(&encoded);
        }
    }
    out
}

/// Encode RGBA8 pixels to linear BC5 (`R` + `G` channels, 16 bytes per 4x4 block).
pub fn encode_bc5(rgba: &[u8], w: usize, h: usize, signed: bool) -> Vec<u8> {
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    let mut out = Vec::with_capacity(bw * bh * 16);
    for by in 0..bh {
        for bx in 0..bw {
            let block = gather_block_rgba(rgba, w, h, bx, by);
            let mut r = [0u8; 16];
            let mut g = [0u8; 16];
            for (i, px) in block.iter().enumerate() {
                r[i] = px[0];
                g[i] = px[1];
            }
            if signed {
                out.extend_from_slice(&encode_bc4_channel_snorm(&r));
                out.extend_from_slice(&encode_bc4_channel_snorm(&g));
            } else {
                out.extend_from_slice(&encode_bc4_channel_unorm(&r));
                out.extend_from_slice(&encode_bc4_channel_unorm(&g));
            }
        }
    }
    out
}

/// Compute initial endpoint pair `[e0, e1]` in `N` dimensions (`N = 3` or `4`) via principal axis.
fn principal_axis_endpoints<const N: usize>(pixels: &[[f32; N]; 16]) -> ([f32; N], [f32; N]) {
    let mut mean = [0.0f32; N];
    let mut min_c = [f32::MAX; N];
    let mut max_c = [f32::MIN; N];
    for px in pixels {
        for c in 0..N {
            mean[c] += px[c];
            min_c[c] = min_c[c].min(px[c]);
            max_c[c] = max_c[c].max(px[c]);
        }
    }
    for m in &mut mean {
        *m /= 16.0;
    }

    // Build symmetric N x N covariance matrix.
    let mut cov = [[0.0f32; N]; N];
    for px in pixels {
        let mut d = [0.0f32; N];
        for c in 0..N {
            d[c] = px[c] - mean[c];
        }
        for i in 0..N {
            for j in 0..N {
                cov[i][j] += d[i] * d[j];
            }
        }
    }

    // Start power iteration from the axis with largest range.
    let mut axis = [0.0f32; N];
    let mut best_span = -1.0f32;
    let mut best_c = 0usize;
    for c in 0..N {
        let span = max_c[c] - min_c[c];
        if span > best_span {
            best_span = span;
            best_c = c;
        }
    }
    if best_span <= 1e-4 {
        return (min_c, max_c);
    }
    axis[best_c] = 1.0;

    for _ in 0..4 {
        let mut next = [0.0f32; N];
        for i in 0..N {
            let mut sum = 0.0f32;
            for j in 0..N {
                sum += cov[i][j] * axis[j];
            }
            next[i] = sum;
        }
        let norm_sq: f32 = next.iter().map(|v| v * v).sum();
        if norm_sq <= 1e-8 {
            return (min_c, max_c);
        }
        let inv = norm_sq.sqrt().recip();
        for i in 0..N {
            axis[i] = next[i] * inv;
        }
    }

    let mut min_proj = f32::MAX;
    let mut max_proj = f32::MIN;
    let mut e0 = pixels[0];
    let mut e1 = pixels[0];
    for px in pixels {
        let mut dot = 0.0f32;
        for c in 0..N {
            dot += (px[c] - mean[c]) * axis[c];
        }
        if dot < min_proj {
            min_proj = dot;
            e0 = *px;
        }
        if dot > max_proj {
            max_proj = dot;
            e1 = *px;
        }
    }
    (e0, e1)
}

/// Weighted least-squares endpoint refinement for `N`-channel BC7 interpolation.
fn refine_endpoints_wls<const N: usize>(
    pixels: &[[f32; N]; 16],
    indices: &[u8; 16],
    weights: &[i32],
    fallback: ([f32; N], [f32; N]),
) -> ([f32; N], [f32; N]) {
    let mut a00 = 0.0f32;
    let mut a01 = 0.0f32;
    let mut a11 = 0.0f32;
    let mut b0 = [0.0f32; N];
    let mut b1 = [0.0f32; N];

    for (i, px) in pixels.iter().enumerate() {
        let w = weights[indices[i] as usize] as f32 / 64.0;
        let iw = 1.0 - w;
        a00 += iw * iw;
        a01 += iw * w;
        a11 += w * w;
        for c in 0..N {
            b0[c] += iw * px[c];
            b1[c] += w * px[c];
        }
    }
    let det = a00 * a11 - a01 * a01;
    if det.abs() < 1e-5 {
        return fallback;
    }
    let inv_det = det.recip();
    let mut e0 = [0.0f32; N];
    let mut e1 = [0.0f32; N];
    for c in 0..N {
        e0[c] = ((a11 * b0[c] - a01 * b1[c]) * inv_det).clamp(0.0, 255.0);
        e1[c] = ((a00 * b1[c] - a01 * b0[c]) * inv_det).clamp(0.0, 255.0);
    }
    (e0, e1)
}

#[inline]
fn quantize_7bit_with_p(v: f32, p: u8) -> u8 {
    (((v.round() as i32) - (p as i32) + 1) >> 1).clamp(0, 127) as u8
}

#[inline]
fn quantize_7bit_mode5(v: f32) -> u8 {
    ((v * (127.0 / 255.0)).round() as i32).clamp(0, 127) as u8
}

#[inline]
fn unquantize_7bit_mode5(q: u8) -> i32 {
    ((q as i32) << 1) | ((q as i32) >> 6)
}

struct Mode6Candidate {
    ep0: [u8; 4], // 7-bit RGBA
    ep1: [u8; 4], // 7-bit RGBA
    p0: u8,
    p1: u8,
    indices: [u8; 16],
    sse: u64,
}

fn eval_mode6_pair(
    block: &[[u8; 4]; 16],
    ep0: [u8; 4],
    ep1: [u8; 4],
    p0: u8,
    p1: u8,
) -> ([u8; 16], u64) {
    let e0 = [
        ((ep0[0] as i32) << 1) | p0 as i32,
        ((ep0[1] as i32) << 1) | p0 as i32,
        ((ep0[2] as i32) << 1) | p0 as i32,
        ((ep0[3] as i32) << 1) | p0 as i32,
    ];
    let e1 = [
        ((ep1[0] as i32) << 1) | p1 as i32,
        ((ep1[1] as i32) << 1) | p1 as i32,
        ((ep1[2] as i32) << 1) | p1 as i32,
        ((ep1[3] as i32) << 1) | p1 as i32,
    ];
    let mut palette = [[0i32; 4]; 16];
    for (k, &w) in BC7_WEIGHTS_4.iter().enumerate() {
        for c in 0..4 {
            palette[k][c] = lerp_bc7(e0[c], e1[c], w);
        }
    }
    let mut indices = [0u8; 16];
    let mut sse = 0u64;
    for (i, px) in block.iter().enumerate() {
        let mut best_k = 0u8;
        let mut best_err = i32::MAX;
        for (k, pal) in palette.iter().enumerate() {
            let dr = px[0] as i32 - pal[0];
            let dg = px[1] as i32 - pal[1];
            let db = px[2] as i32 - pal[2];
            let da = px[3] as i32 - pal[3];
            let err = dr * dr + dg * dg + db * db + da * da;
            if err < best_err {
                best_err = err;
                best_k = k as u8;
            }
        }
        indices[i] = best_k;
        sse += best_err as u64;
    }
    (indices, sse)
}

fn encode_bc7_mode6(block: &[[u8; 4]; 16]) -> ([u8; 16], u64) {
    let fpx: [[f32; 4]; 16] = std::array::from_fn(|i| std::array::from_fn(|c| block[i][c] as f32));
    let (init0, init1) = principal_axis_endpoints(&fpx);

    let mut best: Option<Mode6Candidate> = None;
    for (p0, p1) in [(0u8, 0u8), (0, 1), (1, 0), (1, 1)] {
        let mut f0 = init0;
        let mut f1 = init1;
        let mut ep0 = std::array::from_fn(|c| quantize_7bit_with_p(f0[c], p0));
        let mut ep1 = std::array::from_fn(|c| quantize_7bit_with_p(f1[c], p1));
        let (mut indices, mut sse) = eval_mode6_pair(block, ep0, ep1, p0, p1);

        // Two rounds of weighted least-squares refinement.
        for _ in 0..2 {
            let (rf0, rf1) = refine_endpoints_wls(&fpx, &indices, &BC7_WEIGHTS_4, (f0, f1));
            let rep0 = std::array::from_fn(|c| quantize_7bit_with_p(rf0[c], p0));
            let rep1 = std::array::from_fn(|c| quantize_7bit_with_p(rf1[c], p1));
            let (ridx, rsse) = eval_mode6_pair(block, rep0, rep1, p0, p1);
            if rsse < sse {
                f0 = rf0;
                f1 = rf1;
                ep0 = rep0;
                ep1 = rep1;
                indices = ridx;
                sse = rsse;
            } else {
                break;
            }
        }

        if best.as_ref().is_none_or(|b| sse < b.sse) {
            best = Some(Mode6Candidate {
                ep0,
                ep1,
                p0,
                p1,
                indices,
                sse,
            });
        }
    }

    let mut cand = best.unwrap();
    // Anchor rule for Mode 6: index 0 must have MSB == 0 (value in 0..=7).
    if cand.indices[0] >= 8 {
        std::mem::swap(&mut cand.ep0, &mut cand.ep1);
        std::mem::swap(&mut cand.p0, &mut cand.p1);
        for idx in &mut cand.indices {
            *idx = 15 - *idx;
        }
    }

    let mut bw = BitWriter128::new();
    bw.write(1u64 << 6, 7); // Mode 6
    for c in 0..4 {
        bw.write(cand.ep0[c] as u64, 7);
        bw.write(cand.ep1[c] as u64, 7);
    }
    bw.write(cand.p0 as u64, 1);
    bw.write(cand.p1 as u64, 1);
    bw.write(cand.indices[0] as u64, 3);
    for &idx in &cand.indices[1..] {
        bw.write(idx as u64, 4);
    }
    (bw.finish(), cand.sse)
}

fn eval_mode5_rgb(block: &[[u8; 4]; 16], ep0: [u8; 3], ep1: [u8; 3]) -> ([u8; 16], u64) {
    let e0 = std::array::from_fn::<i32, 3, _>(|c| unquantize_7bit_mode5(ep0[c]));
    let e1 = std::array::from_fn::<i32, 3, _>(|c| unquantize_7bit_mode5(ep1[c]));
    let mut palette = [[0i32; 3]; 4];
    for (k, &w) in BC7_WEIGHTS_2.iter().enumerate() {
        for c in 0..3 {
            palette[k][c] = lerp_bc7(e0[c], e1[c], w);
        }
    }
    let mut indices = [0u8; 16];
    let mut sse = 0u64;
    for (i, px) in block.iter().enumerate() {
        let mut best_k = 0u8;
        let mut best_err = i32::MAX;
        for (k, pal) in palette.iter().enumerate() {
            let dr = px[0] as i32 - pal[0];
            let dg = px[1] as i32 - pal[1];
            let db = px[2] as i32 - pal[2];
            let err = dr * dr + dg * dg + db * db;
            if err < best_err {
                best_err = err;
                best_k = k as u8;
            }
        }
        indices[i] = best_k;
        sse += best_err as u64;
    }
    (indices, sse)
}

fn encode_bc7_mode5(block: &[[u8; 4]; 16]) -> ([u8; 16], u64) {
    let fpx3: [[f32; 3]; 16] =
        std::array::from_fn(|i| [block[i][0] as f32, block[i][1] as f32, block[i][2] as f32]);
    let (mut f0, mut f1) = principal_axis_endpoints(&fpx3);
    let mut rgb0 = std::array::from_fn(|c| quantize_7bit_mode5(f0[c]));
    let mut rgb1 = std::array::from_fn(|c| quantize_7bit_mode5(f1[c]));
    let (mut c_idx, mut rgb_sse) = eval_mode5_rgb(block, rgb0, rgb1);

    for _ in 0..2 {
        let (rf0, rf1) = refine_endpoints_wls(&fpx3, &c_idx, &BC7_WEIGHTS_2, (f0, f1));
        let rrgb0 = std::array::from_fn(|c| quantize_7bit_mode5(rf0[c]));
        let rrgb1 = std::array::from_fn(|c| quantize_7bit_mode5(rf1[c]));
        let (ridx, rsse) = eval_mode5_rgb(block, rrgb0, rrgb1);
        if rsse < rgb_sse {
            f0 = rf0;
            f1 = rf1;
            rgb0 = rrgb0;
            rgb1 = rrgb1;
            c_idx = ridx;
            rgb_sse = rsse;
        } else {
            break;
        }
    }

    // Independent 8-bit alpha endpoints with 2-bit weights.
    let mut a0 = 255u8;
    let mut a1 = 0u8;
    for px in block {
        a0 = a0.min(px[3]);
        a1 = a1.max(px[3]);
    }
    let a_pal = [
        lerp_bc7(a0 as i32, a1 as i32, BC7_WEIGHTS_2[0]),
        lerp_bc7(a0 as i32, a1 as i32, BC7_WEIGHTS_2[1]),
        lerp_bc7(a0 as i32, a1 as i32, BC7_WEIGHTS_2[2]),
        lerp_bc7(a0 as i32, a1 as i32, BC7_WEIGHTS_2[3]),
    ];
    let mut a_idx = [0u8; 16];
    let mut a_sse = 0u64;
    for (i, px) in block.iter().enumerate() {
        let av = px[3] as i32;
        let mut best_k = 0u8;
        let mut best_err = i32::MAX;
        for (k, &pv) in a_pal.iter().enumerate() {
            let d = av - pv;
            let err = d * d;
            if err < best_err {
                best_err = err;
                best_k = k as u8;
            }
        }
        a_idx[i] = best_k;
        a_sse += best_err as u64;
    }

    // Independent anchor rules for Mode 5 (color & alpha index 0 MSB == 0 -> 0 or 1).
    if c_idx[0] >= 2 {
        std::mem::swap(&mut rgb0, &mut rgb1);
        for idx in &mut c_idx {
            *idx = 3 - *idx;
        }
    }
    if a_idx[0] >= 2 {
        std::mem::swap(&mut a0, &mut a1);
        for idx in &mut a_idx {
            *idx = 3 - *idx;
        }
    }

    let mut bw = BitWriter128::new();
    bw.write(1u64 << 5, 6); // Mode 5
    bw.write(0, 2); // Rotation 0 (no channel swap)
    for c in 0..3 {
        bw.write(rgb0[c] as u64, 7);
        bw.write(rgb1[c] as u64, 7);
    }
    bw.write(a0 as u64, 8);
    bw.write(a1 as u64, 8);
    bw.write(c_idx[0] as u64, 1);
    for &idx in &c_idx[1..] {
        bw.write(idx as u64, 2);
    }
    bw.write(a_idx[0] as u64, 1);
    for &idx in &a_idx[1..] {
        bw.write(idx as u64, 2);
    }
    (bw.finish(), rgb_sse + a_sse)
}

/// Encode RGBA8 pixels to linear BC7 (16 bytes per 4x4 block), selecting the lower-SSE
/// encoding between Mode 6 and Mode 5 for each block.
pub fn encode_bc7(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    let mut out = Vec::with_capacity(bw * bh * 16);
    for by in 0..bh {
        for bx in 0..bw {
            let block = gather_block_rgba(rgba, w, h, bx, by);
            let (m6, sse6) = encode_bc7_mode6(&block);
            let (m5, sse5) = encode_bc7_mode5(&block);
            if sse5 < sse6 {
                out.extend_from_slice(&m5);
            } else {
                out.extend_from_slice(&m6);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texture::codec::decode_blocks_to_rgba;
    use crate::texture::ztd::ZtdDictionary;

    fn psnr_channels(orig: &[u8], dec: &[u8], channels: &[usize]) -> f64 {
        assert_eq!(orig.len(), dec.len());
        let mut sse = 0.0f64;
        let mut count = 0usize;
        for (a, b) in orig.as_chunks::<4>().0.iter().zip(dec.as_chunks::<4>().0) {
            for &c in channels {
                let d = a[c] as f64 - b[c] as f64;
                sse += d * d;
                count += 1;
            }
        }
        let mse = sse / count.max(1) as f64;
        if mse <= 1e-12 {
            return 99.0;
        }
        10.0 * (255.0f64 * 255.0 / mse).log10()
    }

    #[test]
    fn bc4_unorm_solid_gradient_and_odd_dims() {
        // Solid block should be exact.
        let solid: Vec<u8> = (0..16).flat_map(|_| [173u8, 0, 0, 255]).collect();
        let enc_s = encode_bc4(&solid, 4, 4, false);
        let dec_s = decode_blocks_to_rgba(&enc_s, 4, 4, 80).unwrap();
        assert!(psnr_channels(&solid, &dec_s, &[0]) > 90.0);

        // Smooth non-wrapping ramp on odd dimensions 13x11.
        let (w, h) = (13usize, 11usize);
        let mut ramp = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let r = (x * 14 + y * 8) as u8;
                ramp.extend_from_slice(&[r, r, r, 255]);
            }
        }
        let enc = encode_bc4(&ramp, w, h, false);
        assert_eq!(enc.len(), w.div_ceil(4) * h.div_ceil(4) * 8);
        let dec = decode_blocks_to_rgba(&enc, w as u32, h as u32, 80).unwrap();
        let psnr = psnr_channels(&ramp, &dec, &[0]);
        assert!(psnr > 40.0, "BC4 UNORM ramp PSNR too low: {psnr:.2} dB");
    }

    #[test]
    fn bc4_snorm_and_bc5_snorm_endpoint_ordering() {
        let mut vals = [0u8; 16];
        for (i, v) in vals.iter_mut().enumerate() {
            *v = (i * 17) as u8;
        }
        let blk = encode_bc4_channel_snorm(&vals);
        let e0 = blk[0] as i8;
        let e1 = blk[1] as i8;
        assert!(e0 > e1, "expected signed e0 ({e0}) > e1 ({e1})");

        let rgba: Vec<u8> = vals.iter().flat_map(|&v| [v, 255 - v, 0, 255]).collect();
        let bc5s = encode_bc5(&rgba, 4, 4, true);
        assert_eq!(bc5s.len(), 16);
        assert!((bc5s[0] as i8) > (bc5s[1] as i8));
        assert!((bc5s[8] as i8) > (bc5s[9] as i8));
    }

    #[test]
    fn bc5_unorm_normal_map_round_trip() {
        let (w, h) = (16usize, 16usize);
        let mut img = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let r = (x * 16) as u8;
                let g = (y * 16) as u8;
                img.extend_from_slice(&[r, g, 255, 255]);
            }
        }
        let enc = encode_bc5(&img, w, h, false);
        assert_eq!(enc.len(), 16 * 16);
        let dec = decode_blocks_to_rgba(&enc, w as u32, h as u32, 83).unwrap();
        let psnr = psnr_channels(&img, &dec, &[0, 1]);
        assert!(psnr > 40.0, "BC5 UNORM PSNR too low: {psnr:.2} dB");
    }

    #[test]
    fn bc7_mode6_and_mode5_round_trip_quality() {
        // Solid RGBA (even values -> exact in Mode 6).
        let solid: Vec<u8> = (0..16).flat_map(|_| [120u8, 64, 200, 180]).collect();
        let enc_solid = encode_bc7(&solid, 4, 4);
        let dec_solid = decode_blocks_to_rgba(&enc_solid, 4, 4, 98).unwrap();
        assert!(
            psnr_channels(&solid, &dec_solid, &[0, 1, 2, 3]) > 48.0,
            "solid BC7 PSNR should be near-exact"
        );

        // Diagonal RGB gradient (red -> blue).
        let (w, h) = (16usize, 16usize);
        let mut grad = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let t = ((x + y) * 255 / (w + h - 2)) as u8;
                grad.extend_from_slice(&[255 - t, 64, t, 255]);
            }
        }
        let enc_grad = encode_bc7(&grad, w, h);
        let dec_grad = decode_blocks_to_rgba(&enc_grad, w as u32, h as u32, 98).unwrap();
        let grad_psnr = psnr_channels(&grad, &dec_grad, &[0, 1, 2, 3]);
        assert!(
            grad_psnr > 38.0,
            "BC7 gradient PSNR too low: {grad_psnr:.2} dB"
        );

        // Independent RGB (horizontal) + Alpha (vertical) pattern exercises Mode 5 vs Mode 6.
        let mut indep = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let r = (x * 17) as u8;
                let g = (255 - x * 17) as u8;
                let a = (y * 17) as u8;
                indep.extend_from_slice(&[r, g, 128, a]);
            }
        }
        let enc_indep = encode_bc7(&indep, w, h);
        let dec_indep = decode_blocks_to_rgba(&enc_indep, w as u32, h as u32, 99).unwrap();
        let indep_psnr = psnr_channels(&indep, &dec_indep, &[0, 1, 2, 3]);
        assert!(
            indep_psnr > 35.0,
            "BC7 independent RGB+A PSNR too low: {indep_psnr:.2} dB"
        );

        // Odd & tiny mip tail dimensions (13x11, 2x2, 1x1).
        for (tw, th) in [(13u32, 11u32), (2, 2), (1, 1)] {
            let px: Vec<u8> = (0..(tw * th))
                .flat_map(|i| [(i * 37) as u8, (i * 53) as u8, (i * 91) as u8, 255])
                .collect();
            let enc = encode_bc7(&px, tw as usize, th as usize);
            let dec = decode_blocks_to_rgba(&enc, tw, th, 98).unwrap();
            assert_eq!(dec.len(), px.len());
        }
    }

    #[test]
    fn ztd_round_trip_bc4_bc5_bc7() {
        let (w, h) = (8u16, 8u16);
        let img1: Vec<u8> = (0..(w as usize * h as usize))
            .flat_map(|i| [(i * 3) as u8, (255 - i * 3) as u8, 128, 255])
            .collect();
        let img2: Vec<u8> = (0..(w as usize * h as usize))
            .flat_map(|_| [220u8, 40, 100, 255])
            .collect();

        for (dxgi, channels) in [
            (80u8, &[0usize][..]),
            (83u8, &[0, 1]),
            (98u8, &[0, 1, 2, 3]),
        ] {
            let (virt, phys) =
                ZtdDictionary::build_synthetic("bcn_test", w, h, dxgi, &img1).unwrap();
            let mut data = Vec::with_capacity(virt.len() + phys.len());
            data.extend_from_slice(&virt);
            data.extend_from_slice(&phys);
            let dict = ZtdDictionary::parse(&data, virt.len()).unwrap();
            dict.replace_from_rgba(&mut data, 0, &img2, w as u32, h as u32)
                .unwrap();
            let decoded = dict.decode_rgba(&data, 0).unwrap();
            let psnr = psnr_channels(&img2, &decoded, channels);
            assert!(
                psnr > 40.0,
                "ztd DXGI {dxgi} replace round-trip PSNR too low: {psnr:.2} dB"
            );
        }
    }
}
