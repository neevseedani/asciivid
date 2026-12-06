//! Choosing a glyph per cell: brightness ramp, braille dots, Sobel edges, shape matching.

use crate::config::Dither;

use crate::dither::quantize;
use crate::font::coverage_4x8;

/// Ramp mapping. `cell_l` is one brightness per cell; `levels` is scratch space.
#[allow(clippy::too_many_arguments)]
pub fn map_ramp(
    cell_l: &[u8],
    w: usize,
    h: usize,
    glyphs: &[char],
    invert: bool,
    dither: Dither,
    levels: &mut Vec<u8>,
    out: &mut [char],
) {
    let n = glyphs.len();
    levels.resize(w * h, 0);
    quantize(cell_l, w, h, n, dither, levels);
    for (o, l) in out.iter_mut().zip(levels.iter()) {
        let i = *l as usize;
        *o = glyphs[if invert { n - 1 - i } else { i }];
    }
}

/// Braille dot bit for the subpixel at (sx, sy) of a 2x4 cell.
const BRAILLE_BIT: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

/// Braille mapping. `half` is the 2x4-per-cell brightness plane; `levels` is scratch space.
pub fn map_braille(
    half: &[u8],
    w: usize,
    h: usize,
    invert: bool,
    dither: Dither,
    levels: &mut Vec<u8>,
    out: &mut [char],
) {
    let (hw, hh) = (w * 2, h * 4);
    levels.resize(hw * hh, 0);
    quantize(half, hw, hh, 2, dither, levels);
    for cy in 0..h {
        for cx in 0..w {
            let mut bits = 0u8;
            for (sy, row) in BRAILLE_BIT.iter().enumerate() {
                for (sx, bit) in row.iter().enumerate() {
                    let on = levels[(cy * 4 + sy) * hw + cx * 2 + sx] == 1;
                    if on != invert {
                        bits |= bit;
                    }
                }
            }
            out[cy * w + cx] = char::from_u32(0x2800 + bits as u32).unwrap_or(' ');
        }
    }
}

/// Replace cells that sit on a strong edge with `| / - \` by gradient direction.
/// Sobel runs on the 2x4-per-cell plane, whose subpixels are square for a 1:2 cell.
/// Per cell, the structure tensor of its 8 gradients gives an orientation that does not
/// cancel out on thin lines (where gradients on either side point opposite ways).
/// `threshold` is the RMS gradient as a fraction of the largest possible Sobel response.
pub fn overlay_edges(half: &[u8], w: usize, h: usize, threshold: f32, out: &mut [char]) {
    let (hw, hh) = (w * 2, h * 4);
    let px = |x: isize, y: isize| -> f32 {
        let x = x.clamp(0, hw as isize - 1) as usize;
        let y = y.clamp(0, hh as isize - 1) as usize;
        half[y * hw + x] as f32
    };
    const MAX: f32 = 4.0 * 255.0;
    for cy in 0..h {
        for cx in 0..w {
            let (mut sxx, mut syy, mut sxy) = (0f32, 0f32, 0f32);
            for sy in 0..4 {
                for sx in 0..2 {
                    let x = (cx * 2 + sx) as isize;
                    let y = (cy * 4 + sy) as isize;
                    let gx = px(x + 1, y - 1) + 2.0 * px(x + 1, y) + px(x + 1, y + 1)
                        - px(x - 1, y - 1)
                        - 2.0 * px(x - 1, y)
                        - px(x - 1, y + 1);
                    let gy = px(x - 1, y + 1) + 2.0 * px(x, y + 1) + px(x + 1, y + 1)
                        - px(x - 1, y - 1)
                        - 2.0 * px(x, y - 1)
                        - px(x + 1, y - 1);
                    sxx += gx * gx;
                    syy += gy * gy;
                    sxy += gx * gy;
                }
            }
            let rms = ((sxx + syy) / 8.0).sqrt() / MAX;
            if rms <= threshold {
                continue;
            }
            // Dominant gradient orientation in degrees, -90..90, y pointing down.
            let deg = (0.5 * (2.0 * sxy).atan2(sxx - syy)).to_degrees();
            out[cy * w + cx] = if deg.abs() < 22.5 {
                '|'
            } else if deg.abs() > 67.5 {
                '-'
            } else if deg > 0.0 {
                '/'
            } else {
                '\\'
            };
        }
    }
}

pub struct ShapeTable {
    pub glyphs: Vec<char>,
    pub cov: Vec<[u8; 32]>,
}

impl ShapeTable {
    /// Printable ASCII, dropping glyphs whose 4x8 coverage duplicates an earlier one.
    pub fn ascii() -> Self {
        let mut t = ShapeTable {
            glyphs: Vec::new(),
            cov: Vec::new(),
        };
        for c in (0x20u8..0x7F).map(char::from) {
            let cov = coverage_4x8(c);
            if !t.cov.contains(&cov) {
                t.glyphs.push(c);
                t.cov.push(cov);
            }
        }
        t
    }
}

/// Shape matching: each cell takes the glyph whose ink coverage has the smallest sum of
/// absolute differences from the cell's 4x8 brightness patch. `full` is that plane.
pub fn map_shape(
    full: &[u8],
    w: usize,
    h: usize,
    invert: bool,
    table: &ShapeTable,
    out: &mut [char],
) {
    let fw = w * 4;
    let mut patch = [0u8; 32];
    for cy in 0..h {
        for cx in 0..w {
            for y in 0..8 {
                let src = &full[(cy * 8 + y) * fw + cx * 4..][..4];
                for x in 0..4 {
                    patch[y * 4 + x] = if invert { 255 - src[x] } else { src[x] };
                }
            }
            let mut best = (u32::MAX, ' ');
            for (cov, g) in table.cov.iter().zip(&table.glyphs) {
                let d: u32 = cov
                    .iter()
                    .zip(&patch)
                    .map(|(a, b)| a.abs_diff(*b) as u32)
                    .sum();
                if d < best.0 {
                    best = (d, *g);
                }
            }
            out[cy * w + cx] = best.1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::coverage_4x8;

    const STD: &[char] = &[' ', '.', ':', '-', '=', '+', '*', '#', '%', '@'];

    fn ramp(l: &[u8], invert: bool) -> Vec<char> {
        let mut out = vec![' '; l.len()];
        map_ramp(
            l,
            l.len(),
            1,
            STD,
            invert,
            Dither::None,
            &mut Vec::new(),
            &mut out,
        );
        out
    }

    #[test]
    fn ramp_endpoints_and_invert() {
        assert_eq!(ramp(&[0, 255, 128], false), vec![' ', '@', '+']);
        assert_eq!(ramp(&[0, 255], true), vec!['@', ' ']);
    }

    #[test]
    fn braille_dots_follow_bright_subpixels() {
        // one cell: 2 wide x 4 tall; light top-left and bottom-right
        let half = [255, 0, 0, 0, 0, 0, 0, 255];
        let mut out = [' '];
        map_braille(&half, 1, 1, false, Dither::None, &mut Vec::new(), &mut out);
        assert_eq!(out[0], char::from_u32(0x2800 | 0x01 | 0x80).unwrap());
        map_braille(&half, 1, 1, true, Dither::None, &mut Vec::new(), &mut out);
        assert_eq!(out[0], char::from_u32(0x2800 | 0x7E).unwrap());
    }

    /// 3x3 cells (6x12 half plane) where `f(x, y)` says which subpixels are bright.
    fn edges(f: impl Fn(usize, usize) -> bool) -> char {
        let (w, h) = (3, 3);
        let half: Vec<u8> = (0..h * 4)
            .flat_map(|y| (0..w * 2).map(move |x| (x, y)))
            .map(|(x, y)| if f(x, y) { 255 } else { 0 })
            .collect();
        let mut out = vec!['x'; w * h];
        overlay_edges(&half, w, h, 0.1, &mut out);
        out[w + 1]
    }

    #[test]
    fn edge_direction_picks_line_glyph() {
        assert_eq!(edges(|x, _| x >= 3), '|');
        assert_eq!(edges(|_, y| y >= 6), '-');
        // brighter toward bottom right: the boundary rises to the right
        assert_eq!(edges(|x, y| x + y >= 7), '/');
        assert_eq!(edges(|x, y| x + 3 >= y), '\\');
    }

    #[test]
    fn flat_areas_keep_their_glyph() {
        assert_eq!(edges(|_, _| true), 'x');
    }

    fn shape(patch: [u8; 32], invert: bool) -> char {
        let mut out = [' '];
        map_shape(&patch, 1, 1, invert, &ShapeTable::ascii(), &mut out);
        out[0]
    }

    #[test]
    fn shape_matches_glyph_patterns() {
        for c in ['/', '\\', '-', '_', '#', 'O'] {
            assert_eq!(shape(coverage_4x8(c), false), c);
        }
        assert_eq!(shape([0; 32], false), ' ');
        assert_eq!(shape([255; 32], true), ' ');
    }
}
