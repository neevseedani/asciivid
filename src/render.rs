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
        self.buf
            .extend_from_slice(c.ch.encode_utf8(&mut tmp).as_bytes());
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
        g.cells[4] = Cell {
            ch: 'x',
            fg: Color::Rgb(1, 2, 3),
            bg: Color::Default,
        };
        assert_eq!(s(r.render_diff(&g)), "\x1b[2;2H\x1b[38;2;1;2;3mx");
        // pen is remembered across frames: same color again needs no SGR
        g.cells[5] = Cell {
            ch: 'y',
            fg: Color::Rgb(1, 2, 3),
            bg: Color::Default,
        };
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

    /// Minimal terminal: CUP, CUF, SGR (ignored) and printable chars on a fixed screen.
    pub(crate) struct Screen {
        pub w: usize,
        pub h: usize,
        pub chars: Vec<char>,
        x: usize,
        y: usize,
    }

    impl Screen {
        pub fn new(w: usize, h: usize) -> Self {
            Screen {
                w,
                h,
                chars: vec![' '; w * h],
                x: 0,
                y: 0,
            }
        }
        pub fn feed(&mut self, bytes: &[u8]) {
            let text = std::str::from_utf8(bytes).unwrap();
            let mut it = text.chars().peekable();
            while let Some(c) = it.next() {
                if c != '\x1b' {
                    assert!(
                        self.x < self.w && self.y < self.h,
                        "write outside screen at {},{}",
                        self.x,
                        self.y
                    );
                    self.chars[self.y * self.w + self.x] = c;
                    self.x += 1;
                    continue;
                }
                assert_eq!(it.next(), Some('['));
                let mut params = String::new();
                let fin = loop {
                    let c = it.next().unwrap();
                    if c.is_ascii_alphabetic() {
                        break c;
                    }
                    params.push(c);
                };
                let nums: Vec<usize> = params.split(';').map(|p| p.parse().unwrap_or(1)).collect();
                match fin {
                    'H' => {
                        self.y = nums[0] - 1;
                        self.x = nums.get(1).copied().unwrap_or(1) - 1;
                    }
                    'C' => self.x += nums[0],
                    'm' | 'h' | 'l' | 'K' | 'J' => {}
                    other => panic!("unexpected sequence {other}"),
                }
            }
        }
        pub fn region(&self, ox: usize, oy: usize, w: usize, h: usize) -> String {
            let mut s = String::new();
            for y in oy..oy + h {
                s.extend(&self.chars[y * self.w + ox..y * self.w + ox + w]);
                s.push('\n');
            }
            s
        }
    }

    #[test]
    fn diff_stream_reproduces_every_frame_on_a_screen() {
        let (w, h, ox, oy) = (23, 7, 5, 2);
        let mut screen = Screen::new(w + 2 * ox, h + 2 * oy);
        let mut r = Renderer::new();
        r.set_origin(ox, oy);
        let mut seed = 7u32;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        let glyphs = [' ', '.', '#', '\u{2588}', '\u{2847}'];
        let mut g = CellGrid::new(w, h);
        for _ in 0..300 {
            for _ in 0..(rnd() % 40) {
                let i = rnd() as usize % (w * h);
                g.cells[i] = Cell {
                    ch: glyphs[rnd() as usize % glyphs.len()],
                    fg: [Color::Default, Color::Idx(3), Color::Rgb(1, 2, 3)][rnd() as usize % 3],
                    bg: [Color::Default, Color::Idx(200)][rnd() as usize % 2],
                };
            }
            screen.feed(r.render_diff(&g));
            assert_eq!(screen.region(ox, oy, w, h), g.to_text());
            assert!(screen
                .region(0, 0, ox, h + 2 * oy)
                .chars()
                .all(|c| c == ' ' || c == '\n'));
        }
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
