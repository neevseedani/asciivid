//! Palette quantization and SGR escape emission.

use crate::config::ColorMode;
use crate::grid::Color;

/// xterm's default values for the 16 ANSI colors.
pub const ANSI16: [[u8; 3]; 16] = [
    [0, 0, 0],
    [205, 0, 0],
    [0, 205, 0],
    [205, 205, 0],
    [0, 0, 238],
    [205, 0, 205],
    [0, 205, 205],
    [229, 229, 229],
    [127, 127, 127],
    [255, 0, 0],
    [0, 255, 0],
    [255, 255, 0],
    [92, 92, 255],
    [255, 0, 255],
    [0, 255, 255],
    [255, 255, 255],
];
const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];

fn dist(a: [u8; 3], b: [u8; 3]) -> u32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (*x as i32 - y as i32).pow(2) as u32)
        .sum()
}

pub fn ansi16(c: [u8; 3]) -> u8 {
    (0..16)
        .min_by_key(|i| dist(c, ANSI16[*i as usize]))
        .unwrap()
}

fn cube_level(v: u8) -> usize {
    (0..6)
        .min_by_key(|i| (CUBE[*i] as i32 - v as i32).abs())
        .unwrap()
}

fn gray_level(l: u8) -> usize {
    ((l as i32 - 8 + 5) / 10).clamp(0, 23) as usize
}

pub fn ansi256(c: [u8; 3]) -> u8 {
    let (r, g, b) = (cube_level(c[0]), cube_level(c[1]), cube_level(c[2]));
    let cube = [CUBE[r], CUBE[g], CUBE[b]];
    let avg = ((c[0] as u32 + c[1] as u32 + c[2] as u32) / 3) as u8;
    let gi = gray_level(avg);
    let gv = (8 + 10 * gi) as u8;
    if dist(c, [gv; 3]) < dist(c, cube) {
        232 + gi as u8
    } else {
        16 + (36 * r + 6 * g + b) as u8
    }
}

/// Nearest palette gray for brightness `l`, including the cube's black and white.
pub fn gray256(l: u8) -> u8 {
    let gi = gray_level(l);
    let gv = 8 + 10 * gi as i32;
    let l = l as i32;
    if l < gv && l < gv - l {
        16
    } else if l > gv && 255 - l < l - gv {
        231
    } else {
        232 + gi as u8
    }
}

/// The RGB a terminal with xterm defaults shows for `c`.
pub fn to_rgb(c: Color, default: [u8; 3]) -> [u8; 3] {
    match c {
        Color::Default => default,
        Color::Rgb(r, g, b) => [r, g, b],
        Color::Idx(i) if i < 16 => ANSI16[i as usize],
        Color::Idx(i) if i < 232 => {
            let i = (i - 16) as usize;
            [CUBE[i / 36], CUBE[i / 6 % 6], CUBE[i % 6]]
        }
        Color::Idx(i) => [8 + 10 * (i - 232); 3],
    }
}

/// Map an RGB color (with precomputed brightness `l`) into `mode`'s palette.
pub fn quantize(c: [u8; 3], l: u8, mode: ColorMode) -> Color {
    match mode {
        ColorMode::Mono => Color::Default,
        ColorMode::Ansi16 => Color::Idx(ansi16(c)),
        ColorMode::Ansi256 => Color::Idx(ansi256(c)),
        ColorMode::Truecolor => Color::Rgb(c[0], c[1], c[2]),
        ColorMode::Grayscale => Color::Idx(gray256(l)),
    }
}

fn push_color(out: &mut Vec<u8>, c: Color, bg: bool) {
    use std::io::Write;
    let base = if bg { 40 } else { 30 };
    let _ = match c {
        Color::Default => write!(out, "{}", base + 9),
        Color::Idx(i) if i < 8 => write!(out, "{}", base + i as u32),
        Color::Idx(i) if i < 16 => write!(out, "{}", base + 60 + i as u32 - 8),
        Color::Idx(i) => write!(out, "{};5;{i}", base + 8),
        Color::Rgb(r, g, b) => write!(out, "{};2;{r};{g};{b}", base + 8),
    };
}

/// Emit one SGR sequence setting whichever of `fg` / `bg` is given.
pub fn push_sgr(out: &mut Vec<u8>, fg: Option<Color>, bg: Option<Color>) {
    if fg.is_none() && bg.is_none() {
        return;
    }
    out.extend_from_slice(b"\x1b[");
    if let Some(f) = fg {
        push_color(out, f, false);
    }
    if let Some(b) = bg {
        if fg.is_some() {
            out.push(b';');
        }
        push_color(out, b, true);
    }
    out.push(b'm');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi16_picks_nearest() {
        assert_eq!(ansi16([250, 10, 10]), 9);
        assert_eq!(ansi16([0, 0, 0]), 0);
        assert_eq!(ansi16([250, 250, 250]), 15);
    }

    #[test]
    fn ansi256_uses_cube_and_gray_ramp() {
        assert_eq!(ansi256([255, 0, 0]), 196);
        assert_eq!(ansi256([0, 0, 0]), 16);
        assert_eq!(ansi256([128, 128, 128]), 244); // gray ramp 8 + 10 * 12 = 128
        assert_eq!(to_rgb(Color::Idx(196), [0; 3]), [255, 0, 0]);
        assert_eq!(to_rgb(Color::Idx(244), [0; 3]), [128, 128, 128]);
    }

    #[test]
    fn quantize_by_mode() {
        let c = [200, 100, 50];
        assert_eq!(quantize(c, 120, ColorMode::Mono), Color::Default);
        assert_eq!(
            quantize(c, 120, ColorMode::Truecolor),
            Color::Rgb(200, 100, 50)
        );
        assert_eq!(quantize(c, 128, ColorMode::Grayscale), Color::Idx(244));
        assert!(matches!(quantize(c, 120, ColorMode::Ansi16), Color::Idx(i) if i < 16));
    }

    #[test]
    fn sgr_encodings() {
        let mut v = Vec::new();
        push_sgr(&mut v, Some(Color::Idx(9)), Some(Color::Default));
        push_sgr(&mut v, Some(Color::Idx(3)), Some(Color::Idx(200)));
        push_sgr(&mut v, Some(Color::Rgb(1, 2, 3)), Some(Color::Rgb(4, 5, 6)));
        push_sgr(&mut v, None, Some(Color::Idx(1)));
        push_sgr(&mut v, None, None);
        assert_eq!(
            String::from_utf8(v).unwrap(),
            "\x1b[91;49m\x1b[33;48;5;200m\x1b[38;2;1;2;3;48;2;4;5;6m\x1b[41m"
        );
    }
}
