//! Luminance and box downsampling, with NEON and AVX2 kernels.

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kernel {
    Scalar,
    Neon,
    Avx2,
}

impl Kernel {
    /// The fastest kernel this CPU supports.
    pub fn detect() -> Self {
        #[cfg(target_arch = "aarch64")]
        {
            if std::arch::is_aarch64_feature_detected!("neon") {
                return Kernel::Neon;
            }
        }
        #[cfg(target_arch = "x86_64")]
        {
            if std::arch::is_x86_feature_detected!("avx2") {
                return Kernel::Avx2;
            }
        }
        Kernel::Scalar
    }

    pub fn name(self) -> &'static str {
        match self {
            Kernel::Scalar => "scalar",
            Kernel::Neon => "neon",
            Kernel::Avx2 => "avx2",
        }
    }
}

/// Rec. 601 weights in 8-bit fixed point. They sum to 256, so white maps to 255.
const WR: u16 = 77;
const WG: u16 = 150;
const WB: u16 = 29;

/// `out[i]` = luminance of pixel `i` of packed RGB24 `rgb`.
pub fn luma_scalar(rgb: &[u8], out: &mut [u8]) {
    for (px, o) in rgb.chunks_exact(3).zip(out.iter_mut()) {
        *o = ((WR * px[0] as u16 + WG * px[1] as u16 + WB * px[2] as u16) >> 8) as u8;
    }
}

pub fn luma(k: Kernel, rgb: &[u8], out: &mut [u8]) {
    assert!(rgb.len() >= out.len() * 3);
    match k {
        #[cfg(target_arch = "aarch64")]
        // SAFETY: Kernel::Neon is only constructed after runtime detection, and lengths are checked above.
        Kernel::Neon => unsafe { neon::luma(rgb, out) },
        #[cfg(target_arch = "x86_64")]
        // SAFETY: Kernel::Avx2 is only constructed after runtime detection, and lengths are checked above.
        Kernel::Avx2 => unsafe { avx2::luma(rgb, out) },
        _ => luma_scalar(rgb, out),
    }
}

/// `acc[i] += row[i]`, widening to u16.
fn accumulate(k: Kernel, acc: &mut [u16], row: &[u8]) {
    assert_eq!(acc.len(), row.len());
    match k {
        #[cfg(target_arch = "aarch64")]
        // SAFETY: as in `luma`; lengths are equal.
        Kernel::Neon => unsafe { neon::accumulate(acc, row) },
        #[cfg(target_arch = "x86_64")]
        // SAFETY: as in `luma`; lengths are equal.
        Kernel::Avx2 => unsafe { avx2::accumulate(acc, row) },
        _ => {
            for (a, r) in acc.iter_mut().zip(row) {
                *a += *r as u16;
            }
        }
    }
}

/// Box-average a `w` x `h` image with `ch` interleaved channels by `fx` x `fy`.
/// `w` and `h` must be multiples of `fx` and `fy`. Rounds to nearest.
/// The vertical pass (most of the work) uses SIMD; the horizontal pass runs on
/// the `fy` times smaller accumulator row.
#[allow(clippy::too_many_arguments)]
pub fn downsample(
    k: Kernel,
    src: &[u8],
    w: usize,
    h: usize,
    ch: usize,
    fx: usize,
    fy: usize,
    out: &mut [u8],
) {
    assert!(fx > 0 && fy > 0 && w % fx == 0 && h % fy == 0 && fy <= 257);
    let (ow, oh) = (w / fx, h / fy);
    let stride = w * ch;
    assert!(src.len() >= stride * h && out.len() >= ow * oh * ch);
    let n = (fx * fy) as u32;
    let mut acc = vec![0u16; stride];
    for oy in 0..oh {
        acc.fill(0);
        for r in 0..fy {
            let y = oy * fy + r;
            accumulate(k, &mut acc, &src[y * stride..(y + 1) * stride]);
        }
        let orow = &mut out[oy * ow * ch..(oy + 1) * ow * ch];
        for ox in 0..ow {
            for c in 0..ch {
                let mut sum = 0u32;
                for j in 0..fx {
                    sum += acc[(ox * fx + j) * ch + c] as u32;
                }
                orow[ox * ch + c] = ((sum + n / 2) / n) as u8;
            }
        }
    }
}

#[cfg(target_arch = "aarch64")]
mod neon {
    use std::arch::aarch64::*;

    pub unsafe fn luma(rgb: &[u8], out: &mut [u8]) {
        let n = out.len();
        let (kr, kg, kb) = (vdup_n_u8(77), vdup_n_u8(150), vdup_n_u8(29));
        let mut i = 0;
        while i + 16 <= n {
            let px = vld3q_u8(rgb.as_ptr().add(i * 3));
            let mut lo = vmull_u8(vget_low_u8(px.0), kr);
            lo = vmlal_u8(lo, vget_low_u8(px.1), kg);
            lo = vmlal_u8(lo, vget_low_u8(px.2), kb);
            let mut hi = vmull_u8(vget_high_u8(px.0), kr);
            hi = vmlal_u8(hi, vget_high_u8(px.1), kg);
            hi = vmlal_u8(hi, vget_high_u8(px.2), kb);
            let y = vcombine_u8(vshrn_n_u16::<8>(lo), vshrn_n_u16::<8>(hi));
            vst1q_u8(out.as_mut_ptr().add(i), y);
            i += 16;
        }
        super::luma_scalar(&rgb[i * 3..], &mut out[i..]);
    }

    pub unsafe fn accumulate(acc: &mut [u16], row: &[u8]) {
        let n = row.len();
        let mut i = 0;
        while i + 16 <= n {
            let v = vld1q_u8(row.as_ptr().add(i));
            let a = acc.as_mut_ptr().add(i);
            vst1q_u16(a, vaddw_u8(vld1q_u16(a), vget_low_u8(v)));
            vst1q_u16(a.add(8), vaddw_high_u8(vld1q_u16(a.add(8)), v));
            i += 16;
        }
        for j in i..n {
            acc[j] += row[j] as u16;
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use std::arch::x86_64::*;

    /// pshufb masks that gather the R, G and B bytes of 16 packed RGB24 pixels
    /// from three 16-byte loads (a, b, c). -1 lanes produce zero.
    const R: [[i8; 16]; 3] = [
        [0, 3, 6, 9, 12, 15, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1],
        [-1, -1, -1, -1, -1, -1, 2, 5, 8, 11, 14, -1, -1, -1, -1, -1],
        [-1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, 1, 4, 7, 10, 13],
    ];
    const G: [[i8; 16]; 3] = [
        [1, 4, 7, 10, 13, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1],
        [-1, -1, -1, -1, -1, 0, 3, 6, 9, 12, 15, -1, -1, -1, -1, -1],
        [-1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, 2, 5, 8, 11, 14],
    ];
    const B: [[i8; 16]; 3] = [
        [2, 5, 8, 11, 14, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1],
        [-1, -1, -1, -1, -1, 1, 4, 7, 10, 13, -1, -1, -1, -1, -1, -1],
        [-1, -1, -1, -1, -1, -1, -1, -1, -1, -1, 0, 3, 6, 9, 12, 15],
    ];

    #[target_feature(enable = "avx2")]
    unsafe fn gather(a: __m128i, b: __m128i, c: __m128i, m: &[[i8; 16]; 3]) -> __m128i {
        let m0 = _mm_loadu_si128(m[0].as_ptr() as *const __m128i);
        let m1 = _mm_loadu_si128(m[1].as_ptr() as *const __m128i);
        let m2 = _mm_loadu_si128(m[2].as_ptr() as *const __m128i);
        _mm_or_si128(
            _mm_or_si128(_mm_shuffle_epi8(a, m0), _mm_shuffle_epi8(b, m1)),
            _mm_shuffle_epi8(c, m2),
        )
    }

    #[target_feature(enable = "avx2")]
    pub unsafe fn luma(rgb: &[u8], out: &mut [u8]) {
        let n = out.len();
        let (kr, kg, kb) = (
            _mm256_set1_epi16(77),
            _mm256_set1_epi16(150),
            _mm256_set1_epi16(29),
        );
        let mut i = 0;
        while i + 16 <= n {
            let p = rgb.as_ptr().add(i * 3);
            let a = _mm_loadu_si128(p as *const __m128i);
            let b = _mm_loadu_si128(p.add(16) as *const __m128i);
            let c = _mm_loadu_si128(p.add(32) as *const __m128i);
            let r = _mm256_cvtepu8_epi16(gather(a, b, c, &R));
            let g = _mm256_cvtepu8_epi16(gather(a, b, c, &G));
            let bl = _mm256_cvtepu8_epi16(gather(a, b, c, &B));
            // Max 256 * 255 = 65280 fits in u16, and mullo/add wrap as unsigned.
            let sum = _mm256_add_epi16(
                _mm256_add_epi16(_mm256_mullo_epi16(r, kr), _mm256_mullo_epi16(g, kg)),
                _mm256_mullo_epi16(bl, kb),
            );
            let y = _mm256_srli_epi16::<8>(sum);
            let packed =
                _mm_packus_epi16(_mm256_castsi256_si128(y), _mm256_extracti128_si256::<1>(y));
            _mm_storeu_si128(out.as_mut_ptr().add(i) as *mut __m128i, packed);
            i += 16;
        }
        super::luma_scalar(&rgb[i * 3..], &mut out[i..]);
    }

    #[target_feature(enable = "avx2")]
    pub unsafe fn accumulate(acc: &mut [u16], row: &[u8]) {
        let n = row.len();
        let mut i = 0;
        while i + 16 <= n {
            let v = _mm256_cvtepu8_epi16(_mm_loadu_si128(row.as_ptr().add(i) as *const __m128i));
            let a = acc.as_mut_ptr().add(i) as *mut __m256i;
            _mm256_storeu_si256(a, _mm256_add_epi16(_mm256_loadu_si256(a), v));
            i += 16;
        }
        for j in i..n {
            acc[j] += row[j] as u16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize, seed: u32) -> Vec<u8> {
        let mut x = seed.wrapping_mul(2654435761).max(1);
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 24) as u8
            })
            .collect()
    }

    #[test]
    fn luma_scalar_known_values() {
        let rgb = [0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        let mut out = [0u8; 5];
        luma_scalar(&rgb, &mut out);
        assert_eq!(out, [0, 255, 76, 149, 28]);
    }

    #[test]
    fn luma_matches_scalar_odd_widths() {
        let k = Kernel::detect();
        for n in [0, 1, 15, 16, 17, 31, 33, 100, 1023] {
            let rgb = noise(n * 3, n as u32 + 1);
            let (mut a, mut b) = (vec![0; n], vec![0; n]);
            luma_scalar(&rgb, &mut a);
            luma(k, &rgb, &mut b);
            assert_eq!(a, b, "n={n} kernel={k:?}");
        }
    }

    #[test]
    fn downsample_averages_with_rounding() {
        // 4x2 single channel, 2x2 boxes -> 2x1
        let src = [0, 1, 10, 10, 1, 1, 10, 11];
        let mut out = [0u8; 2];
        downsample(Kernel::Scalar, &src, 4, 2, 1, 2, 2, &mut out);
        assert_eq!(out, [1, 10]); // 3/4 rounds to 1, 41/4 rounds to 10
    }

    #[test]
    fn downsample_rgb_keeps_channels_apart() {
        let src = [255, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255];
        let mut out = [0u8; 6];
        downsample(Kernel::detect(), &src, 2, 2, 3, 1, 2, &mut out);
        assert_eq!(out, [128, 0, 128, 128, 0, 128]);
    }

    #[test]
    fn downsample_matches_scalar_odd_widths() {
        let k = Kernel::detect();
        for (w, h, ch, fx, fy) in [
            (4, 8, 1, 4, 8),
            (68, 16, 1, 4, 8),
            (36, 8, 3, 4, 8),
            (130, 12, 1, 2, 2),
            (6, 4, 3, 2, 4),
            (1, 1, 1, 1, 1),
        ] {
            let src = noise(w * h * ch, (w * h) as u32);
            let n = (w / fx) * (h / fy) * ch;
            let (mut a, mut b) = (vec![0; n], vec![0; n]);
            downsample(Kernel::Scalar, &src, w, h, ch, fx, fy, &mut a);
            downsample(k, &src, w, h, ch, fx, fy, &mut b);
            assert_eq!(a, b, "{w}x{h}x{ch} /{fx}x{fy} kernel={k:?}");
        }
    }
}
