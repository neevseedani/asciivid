//! Frame pipeline: RGB24 at 4x8 pixels per cell in, cell grid out.

use crate::adjust::{build_lut, saturate};
use crate::color::quantize;
use crate::config::{ColorMode, Mode, RampKind, Settings};
use crate::grid::{Cell, CellGrid, Color};
use crate::map::{map_braille, map_ramp, map_shape, overlay_edges, ShapeTable};
use crate::simd::{downsample, luma, Kernel};

/// Pixels per cell that ffmpeg is asked to produce. One resolution serves every mode,
/// so modes can change live without restarting the decoder.
pub const SUB_W: usize = 4;
pub const SUB_H: usize = 8;

pub struct Pipeline {
    pub cols: usize,
    pub rows: usize,
    pub kernel: Kernel,
    /// Brightness at 4x8 per cell.
    full: Vec<u8>,
    /// Brightness at 2x4 per cell.
    half: Vec<u8>,
    /// Brightness per cell.
    cell_l: Vec<u8>,
    /// Average RGB per cell.
    cell_rgb: Vec<u8>,
    levels: Vec<u8>,
    glyphs: Vec<char>,
    shapes: ShapeTable,
    lut_key: (f32, f32, f32),
    lut: [u8; 256],
    grid: CellGrid,
}

impl Pipeline {
    pub fn new(cols: usize, rows: usize, kernel: Kernel) -> Self {
        let n = cols * rows;
        Pipeline {
            cols,
            rows,
            kernel,
            full: vec![0; n * SUB_W * SUB_H],
            half: vec![0; n * 8],
            cell_l: vec![0; n],
            cell_rgb: vec![0; n * 3],
            levels: Vec::new(),
            glyphs: vec![' '; n],
            shapes: ShapeTable::ascii(),
            lut_key: (0.0, 1.0, 1.0),
            lut: build_lut(0.0, 1.0, 1.0),
            grid: CellGrid::new(cols, rows),
        }
    }

    /// Size in pixels of the RGB24 frames `process` expects.
    pub fn frame_size(&self) -> (usize, usize) {
        (self.cols * SUB_W, self.rows * SUB_H)
    }

    pub fn process(&mut self, rgb: &[u8], s: &Settings) -> &CellGrid {
        let (w, h) = self.frame_size();
        let (cols, rows, k) = (self.cols, self.rows, self.kernel);
        assert!(
            rgb.len() >= w * h * 3,
            "frame is {} bytes, expected {}",
            rgb.len(),
            w * h * 3
        );

        luma(k, rgb, &mut self.full);
        downsample(k, &self.full, w, h, 1, 2, 2, &mut self.half);
        downsample(k, &self.half, cols * 2, rows * 4, 1, 2, 4, &mut self.cell_l);
        downsample(k, rgb, w, h, 3, SUB_W, SUB_H, &mut self.cell_rgb);

        let key = (s.brightness, s.contrast, s.gamma);
        if key != self.lut_key {
            self.lut = build_lut(key.0, key.1, key.2);
            self.lut_key = key;
        }
        let lut = &self.lut;
        let identity = key == (0.0, 1.0, 1.0);
        if !identity {
            self.half
                .iter_mut()
                .chain(self.cell_l.iter_mut())
                .for_each(|v| *v = lut[*v as usize]);
        }

        match s.mode {
            Mode::Shape => {
                if !identity {
                    self.full.iter_mut().for_each(|v| *v = lut[*v as usize]);
                }
                map_shape(
                    &self.full,
                    cols,
                    rows,
                    s.invert,
                    &self.shapes,
                    &mut self.glyphs,
                );
            }
            Mode::Ramp | Mode::Edges => {
                if s.ramp == RampKind::Braille && s.mode == Mode::Ramp {
                    map_braille(
                        &self.half,
                        cols,
                        rows,
                        s.invert,
                        s.dither,
                        &mut self.levels,
                        &mut self.glyphs,
                    );
                } else {
                    let ramp = s.ramp_glyphs();
                    map_ramp(
                        &self.cell_l,
                        cols,
                        rows,
                        &ramp,
                        s.invert,
                        s.dither,
                        &mut self.levels,
                        &mut self.glyphs,
                    );
                }
                if s.mode == Mode::Edges {
                    overlay_edges(&self.half, cols, rows, s.edge_threshold, &mut self.glyphs);
                }
            }
        }

        for i in 0..cols * rows {
            let mut c = [
                self.cell_rgb[i * 3],
                self.cell_rgb[i * 3 + 1],
                self.cell_rgb[i * 3 + 2],
            ];
            if !identity {
                c = c.map(|v| lut[v as usize]);
            }
            c = saturate(c, s.saturation);
            self.grid.cells[i] = colorize(self.glyphs[i], c, self.cell_l[i], s);
        }
        &self.grid
    }
}

fn lighten(v: u8) -> u8 {
    (v as u16 + (255 - v as u16) * 3 / 5) as u8
}

/// Pick the cell's colors. With `fill`, the background carries the color and the glyph
/// is drawn in a darker or lighter shade of it so it stays visible.
fn colorize(ch: char, c: [u8; 3], l: u8, s: &Settings) -> Cell {
    if s.color == ColorMode::Mono {
        return Cell {
            ch,
            fg: Color::Default,
            bg: Color::Default,
        };
    }
    let q = quantize(c, l, s.color);
    if s.fill {
        let (sc, sl) = if l >= 128 {
            (
                c.map(|v| (v as u16 * 2 / 5) as u8),
                (l as u16 * 2 / 5) as u8,
            )
        } else {
            (c.map(lighten), lighten(l))
        };
        Cell {
            ch,
            fg: quantize(sc, sl, s.color),
            bg: q,
        }
    } else if ch == ' ' {
        Cell {
            ch,
            fg: Color::Default,
            bg: Color::Default,
        }
    } else {
        Cell {
            ch,
            fg: q,
            bg: Color::Default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ColorMode, Mode, RampKind};
    use crate::grid::Color;

    fn solid(p: &Pipeline, c: [u8; 3]) -> Vec<u8> {
        let (w, h) = p.frame_size();
        c.repeat(w * h)
    }

    #[test]
    fn white_frame_is_densest_glyph_in_white() {
        let mut p = Pipeline::new(3, 2, Kernel::detect());
        let rgb = solid(&p, [255, 255, 255]);
        let g = p.process(&rgb, &Settings::default());
        assert!(g
            .cells
            .iter()
            .all(|c| c.ch == '@' && c.fg == Color::Rgb(255, 255, 255)));
    }

    #[test]
    fn black_frame_is_blank_with_default_colors() {
        let mut p = Pipeline::new(3, 2, Kernel::detect());
        let rgb = solid(&p, [0, 0, 0]);
        let g = p.process(&rgb, &Settings::default());
        assert!(g
            .cells
            .iter()
            .all(|c| c.ch == ' ' && c.fg == Color::Default));
    }

    #[test]
    fn fill_paints_background_and_contrasts_glyph() {
        let mut p = Pipeline::new(2, 2, Kernel::detect());
        let rgb = solid(&p, [200, 40, 40]);
        let s = Settings {
            fill: true,
            ..Settings::default()
        };
        let c = p.process(&rgb, &s).cells[0];
        assert_eq!(c.bg, Color::Rgb(200, 40, 40));
        assert_ne!(c.fg, c.bg);
    }

    #[test]
    fn brightness_setting_changes_glyphs() {
        let mut p = Pipeline::new(2, 1, Kernel::detect());
        let rgb = solid(&p, [100, 100, 100]);
        let dim = p.process(&rgb, &Settings::default()).cells[0].ch;
        let s = Settings {
            brightness: 0.5,
            ..Settings::default()
        };
        let bright = p.process(&rgb, &s).cells[0].ch;
        assert_ne!(dim, bright);
    }

    #[test]
    fn scalar_and_simd_kernels_agree_in_every_mode() {
        let (cols, rows) = (13, 5);
        let mut a = Pipeline::new(cols, rows, Kernel::Scalar);
        let mut b = Pipeline::new(cols, rows, Kernel::detect());
        let (w, h) = a.frame_size();
        let rgb: Vec<u8> = (0..w * h * 3).map(|i| ((i * 7919) % 251) as u8).collect();
        for mode in [Mode::Ramp, Mode::Edges, Mode::Shape] {
            for ramp in [RampKind::Standard, RampKind::Braille] {
                let s = Settings {
                    mode,
                    ramp,
                    color: ColorMode::Ansi256,
                    ..Settings::default()
                };
                assert_eq!(
                    a.process(&rgb, &s),
                    b.process(&rgb, &s),
                    "{mode:?} {ramp:?}"
                );
            }
        }
    }
}
