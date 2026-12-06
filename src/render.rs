//! Turning cell grids into terminal bytes: a naive full redraw, and a diff against the
//! previous frame (double buffered) that only rewrites changed cells.

use crate::color::push_sgr;
use crate::grid::{Cell, CellGrid, Color};
use std::io::Write;

/// Gaps of up to this many unchanged cells are rewritten rather than jumped over,
/// because a cursor-forward sequence costs at least 4 bytes.
const MAX_REWRITE_GAP: usize = 3;

#[derive(Default)]
pub struct Renderer {
    /// The last frame written to the terminal (the front buffer).
    prev: Option<CellGrid>,
    buf: Vec<u8>,
    ox: usize,
    oy: usize,
    /// Current terminal colors; `None` means unknown.
    pen: (Option<Color>, Option<Color>),
}

impl Renderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Place the grid's top-left corner at terminal cell (`ox`, `oy`), zero based.
    pub fn set_origin(&mut self, ox: usize, oy: usize) {
        if (ox, oy) != (self.ox, self.oy) {
            self.ox = ox;
            self.oy = oy;
            self.invalidate();
        }
    }

    /// Forget what is on screen; the next frame is drawn in full.
    pub fn invalidate(&mut self) {
        self.prev = None;
        self.pen = (None, None);
    }

    /// Something else wrote to the terminal and may have changed the colors.
    pub fn forget_pen(&mut self) {
        self.pen = (None, None);
    }

    fn move_to(&mut self, x: usize, y: usize) {
        let _ = write!(self.buf, "\x1b[{};{}H", self.oy + y + 1, self.ox + x + 1);
    }

    fn put(&mut self, c: &Cell) {
        let fg = (c.ch != ' ' && self.pen.0 != Some(c.fg)).then_some(c.fg);
        let bg = (self.pen.1 != Some(c.bg)).then_some(c.bg);
        push_sgr(&mut self.buf, fg, bg);
        if fg.is_some() {
            self.pen.0 = fg;
        }
        if bg.is_some() {
            self.pen.1 = bg;
        }
        let mut tmp = [0u8; 4];
        self.buf.extend_from_slice(c.ch.encode_utf8(&mut tmp).as_bytes());
    }

    /// Writing `c` needs no color change and takes one byte.
    fn cheap(&self, c: &Cell) -> bool {
        c.ch.is_ascii() && self.pen.1 == Some(c.bg) && (c.ch == ' ' || self.pen.0 == Some(c.fg))
    }

    /// Naive renderer: reposition at each row and write every cell.
    pub fn render_full(&mut self, g: &CellGrid) -> &[u8] {
        self.buf.clear();
        self.buf.extend_from_slice(b"\x1b[0m");
        self.pen = (Some(Color::Default), Some(Color::Default));
        for y in 0..g.h {
            self.move_to(0, y);
            for c in g.row(y) {
                self.put(c);
            }
        }
        self.store(g);
        &self.buf
    }

    /// Diff renderer: write only cells that look different from the previous frame.
    /// Falls back to a full redraw after a resize or `invalidate`.
    pub fn render_diff(&mut self, g: &CellGrid) -> &[u8] {
        let prev = match self.prev.take() {
            Some(p) if p.w == g.w && p.h == g.h => p,
            _ => return self.render_full(g),
        };
        self.buf.clear();
        let mut cur: Option<(usize, usize)> = None;
        for y in 0..g.h {
            for x in 0..g.w {
                let c = g.get(x, y);
                if c.looks_like(prev.get(x, y)) {
                    continue;
                }
                match cur {
                    Some((cx, cy)) if cy == y && cx == x => {}
                    Some((cx, cy)) if cy == y && cx < x => {
                        let gap = x - cx;
                        if gap <= MAX_REWRITE_GAP && (cx..x).all(|i| self.cheap(g.get(i, y))) {
                            for i in cx..x {
                                self.put(g.get(i, y));
                            }
                        } else {
                            let _ = write!(self.buf, "\x1b[{gap}C");
                        }
                    }
                    _ => self.move_to(x, y),
                }
                self.put(c);
                cur = Some((x + 1, y));
            }
        }
        self.prev = Some(prev);
        self.store(g);
        &self.buf
    }

    /// Swap buffers: `g` becomes the front buffer, reusing the old allocation.
    fn store(&mut self, g: &CellGrid) {
        match &mut self.prev {
            Some(p) => p.clone_from(g),
            None => self.prev = Some(g.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{Cell, Color};

    fn s(b: &[u8]) -> String {
        String::from_utf8(b.to_vec()).unwrap()
    }

    #[test]
    fn identical_frames_write_nothing() {
        let g = CellGrid::new(4, 3);
        let mut r = Renderer::new();
        assert!(!r.render_diff(&g).is_empty());
        assert!(r.render_diff(&g).is_empty());
    }

    #[test]
    fn one_changed_cell_is_one_move_and_one_glyph() {
        let mut g = CellGrid::new(3, 2);
        let mut r = Renderer::new();
        r.render_diff(&g);
        g.cells[4] = Cell { ch: 'x', fg: Color::Rgb(1, 2, 3), bg: Color::Default };
        assert_eq!(s(r.render_diff(&g)), "\x1b[2;2H\x1b[38;2;1;2;3mx");
        // pen is remembered across frames: same color again needs no SGR
        g.cells[5] = Cell { ch: 'y', fg: Color::Rgb(1, 2, 3), bg: Color::Default };
        assert_eq!(s(r.render_diff(&g)), "\x1b[2;3Hy");
    }

    #[test]
    fn origin_offsets_moves() {
        let mut g = CellGrid::new(2, 1);
        let mut r = Renderer::new();
        r.set_origin(10, 5);
        let full = s(r.render_diff(&g));
        assert!(full.starts_with("\x1b[0m\x1b[6;11H"), "{full:?}");
        g.cells[1].ch = 'z';
        assert_eq!(s(r.render_diff(&g)), "\x1b[6;12Hz");
    }

    #[test]
    fn short_gaps_are_rewritten_long_gaps_are_skipped() {
        let mut g = CellGrid::new(12, 1);
        let mut r = Renderer::new();
        r.render_diff(&g);
        g.cells[0].ch = 'a';
        g.cells[2].ch = 'b';
        g.cells[11].ch = 'c';
        assert_eq!(s(r.render_diff(&g)), "\x1b[1;1Ha b\x1b[8Cc");
    }

    #[test]
    fn space_color_change_is_invisible() {
        let mut g = CellGrid::new(2, 1);
        let mut r = Renderer::new();
        r.render_diff(&g);
        g.cells[0].fg = Color::Rgb(9, 9, 9);
        assert!(r.render_diff(&g).is_empty());
    }

    #[test]
    fn resize_forces_full_redraw() {
        let mut r = Renderer::new();
        r.render_diff(&CellGrid::new(2, 2));
        let mut big = CellGrid::new(3, 2);
        big.cells.iter_mut().for_each(|c| c.ch = 'q');
        let out = s(r.render_diff(&big));
        assert_eq!(out.matches('q').count(), 6);
        assert!(out.contains("\x1b[1;1H") && out.contains("\x1b[2;1H"));
        r.invalidate();
        assert_eq!(s(r.render_diff(&big)).matches('q').count(), 6);
    }

    #[test]
    fn full_render_draws_every_cell_every_time() {
        let g = CellGrid::new(5, 2);
        let mut r = Renderer::new();
        let a = r.render_full(&g).len();
        assert_eq!(r.render_full(&g).len(), a);
        assert!(a >= 10);
    }
}
