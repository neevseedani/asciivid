//! The cell grid the mapper produces and the renderer diffs.

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Hash)]
pub enum Color {
    /// The terminal's default color.
    #[default]
    Default,
    /// Palette index: 0-15 are the ANSI colors, 16-255 the xterm cube and grays.
    Idx(u8),
    Rgb(u8, u8, u8),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
}

impl Default for Cell {
    fn default() -> Self {
        Cell {
            ch: ' ',
            fg: Color::Default,
            bg: Color::Default,
        }
    }
}

impl Cell {
    /// Two cells look the same on screen. A space shows only its background.
    pub fn looks_like(&self, o: &Cell) -> bool {
        self.ch == o.ch && self.bg == o.bg && (self.fg == o.fg || self.ch == ' ')
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CellGrid {
    pub w: usize,
    pub h: usize,
    pub cells: Vec<Cell>,
}

impl CellGrid {
    pub fn new(w: usize, h: usize) -> Self {
        CellGrid {
            w,
            h,
            cells: vec![Cell::default(); w * h],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> &Cell {
        &self.cells[y * self.w + x]
    }

    pub fn row(&self, y: usize) -> &[Cell] {
        &self.cells[y * self.w..(y + 1) * self.w]
    }

    /// Glyphs only, rows joined by newlines, trailing spaces kept so frames line up.
    pub fn to_text(&self) -> String {
        let mut s = String::with_capacity((self.w + 1) * self.h);
        for y in 0..self.h {
            s.extend(self.row(y).iter().map(|c| c.ch));
            s.push('\n');
        }
        s
    }
}
