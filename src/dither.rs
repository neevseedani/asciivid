//! Quantizing a brightness plane to N levels, with optional dithering.

use crate::config::Dither;

const BAYER4: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Write the level index (0..levels) of each pixel of the `w` x `h` plane into `out`.
/// Level `k` stands for brightness `k * 255 / (levels - 1)`.
pub fn quantize(src: &[u8], w: usize, h: usize, levels: usize, mode: Dither, out: &mut [u8]) {
    assert!(levels >= 2 && src.len() >= w * h && out.len() >= w * h);
    let top = (levels - 1) as u32;
    let step = 255.0 / top as f32;
    match mode {
        Dither::None => {
            for (o, v) in out[..w * h].iter_mut().zip(src) {
                *o = ((*v as u32 * top + 127) / 255) as u8;
            }
        }
        Dither::Ordered => {
            for y in 0..h {
                for x in 0..w {
                    let bias = 0.5 - (BAYER4[y % 4][x % 4] as f32 + 0.5) / 16.0;
                    let l = (src[y * w + x] as f32 / step + 0.5 + bias).floor();
                    out[y * w + x] = l.clamp(0.0, top as f32) as u8;
                }
            }
        }
        Dither::FloydSteinberg => {
            let mut buf: Vec<f32> = src[..w * h].iter().map(|v| *v as f32).collect();
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let l = (buf[i] / step).round().clamp(0.0, top as f32);
                    out[i] = l as u8;
                    let err = buf[i] - l * step;
                    let mut spread = |dx: isize, dy: usize, f: f32| {
                        let nx = x as isize + dx;
                        if nx >= 0 && (nx as usize) < w && y + dy < h {
                            buf[(y + dy) * w + nx as usize] += err * f;
                        }
                    };
                    spread(1, 0, 7.0 / 16.0);
                    spread(-1, 1, 3.0 / 16.0);
                    spread(0, 1, 5.0 / 16.0);
                    spread(1, 1, 1.0 / 16.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &[u8], w: usize, h: usize, levels: usize, mode: Dither) -> Vec<u8> {
        let mut out = vec![0; w * h];
        quantize(src, w, h, levels, mode, &mut out);
        out
    }

    #[test]
    fn none_maps_endpoints_and_rounds() {
        assert_eq!(
            run(&[0, 255, 127, 128], 4, 1, 3, Dither::None),
            vec![0, 2, 1, 1]
        );
        assert_eq!(
            run(&[0, 63, 64, 255], 4, 1, 2, Dither::None),
            vec![0, 0, 0, 1]
        );
    }

    #[test]
    fn floyd_steinberg_preserves_mean() {
        let (w, h) = (32, 32);
        let src = vec![100u8; w * h];
        let ones = run(&src, w, h, 2, Dither::FloydSteinberg)
            .iter()
            .filter(|v| **v == 1)
            .count();
        let mean = ones as f32 / (w * h) as f32;
        assert!((mean - 100.0 / 255.0).abs() < 0.02, "mean {mean}");
    }

    #[test]
    fn ordered_is_bayer_4x4() {
        let out = run(&[128u8; 16], 4, 4, 2, Dither::Ordered);
        assert_eq!(out.iter().filter(|v| **v == 1).count(), 8);
        // Bayer threshold 0 cell (top-left) turns on first, threshold 15 cell last.
        assert_eq!(run(&[10u8; 16], 4, 4, 2, Dither::Ordered)[0], 1);
        assert!(run(&[0u8; 16], 4, 4, 2, Dither::Ordered)
            .iter()
            .all(|v| *v == 0));
        assert!(run(&[255u8; 16], 4, 4, 2, Dither::Ordered)
            .iter()
            .all(|v| *v == 1));
    }

    #[test]
    fn dithering_never_leaves_level_range() {
        let src: Vec<u8> = (0..=255).collect();
        for m in [Dither::None, Dither::FloydSteinberg, Dither::Ordered] {
            assert!(run(&src, 16, 16, 5, m).iter().all(|v| *v < 5));
        }
    }
}
