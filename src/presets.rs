//! Built-in look presets for quick A/B while playing.

use crate::config::{ColorMode, Dither, Mode, RampKind, Settings};

/// Apply look preset `n` (1..=5). Returns false if `n` is out of range.
/// Leaves brightness / contrast / gamma / speed / mute / size alone.
pub fn apply(n: u8, s: &mut Settings) -> bool {
    let Some(p) = PRESETS.get(n.wrapping_sub(1) as usize) else {
        return false;
    };
    s.color = p.color;
    s.fill = p.fill;
    s.mode = p.mode;
    s.ramp = p.ramp;
    s.dither = p.dither;
    s.invert = p.invert;
    true
}

/// Seek target for Ctrl+0..=9: `n * 10%` of duration. None if live or bad `n`.
pub fn percent_seek(n: u8, duration: Option<f64>) -> Option<f64> {
    if n > 9 {
        return None;
    }
    let d = duration?;
    Some(d * f64::from(n) * 0.1)
}

struct Preset {
    color: ColorMode,
    fill: bool,
    mode: Mode,
    ramp: RampKind,
    dither: Dither,
    invert: bool,
}

const PRESETS: [Preset; 5] = [
    // 1 mosaic
    Preset {
        color: ColorMode::Truecolor,
        fill: true,
        mode: Mode::Ramp,
        ramp: RampKind::Standard,
        dither: Dither::None,
        invert: false,
    },
    // 2 glyphs
    Preset {
        color: ColorMode::Truecolor,
        fill: false,
        mode: Mode::Ramp,
        ramp: RampKind::Standard,
        dither: Dither::None,
        invert: false,
    },
    // 3 mono-dense
    Preset {
        color: ColorMode::Mono,
        fill: false,
        mode: Mode::Ramp,
        ramp: RampKind::Dense,
        dither: Dither::None,
        invert: false,
    },
    // 4 braille
    Preset {
        color: ColorMode::Truecolor,
        fill: false,
        mode: Mode::Ramp,
        ramp: RampKind::Braille,
        dither: Dither::None,
        invert: false,
    },
    // 5 edges-fill
    Preset {
        color: ColorMode::Truecolor,
        fill: true,
        mode: Mode::Edges,
        ramp: RampKind::Standard,
        dither: Dither::None,
        invert: false,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ColorMode, Mode, RampKind, Settings};

    #[test]
    fn preset_1_is_mosaic() {
        let mut s = Settings::default();
        assert!(apply(1, &mut s));
        assert_eq!(s.color, ColorMode::Truecolor);
        assert!(s.fill);
        assert_eq!(s.mode, Mode::Ramp);
        assert_eq!(s.ramp, RampKind::Standard);
        assert!(!s.invert);
    }

    #[test]
    fn preset_3_is_mono_dense() {
        let mut s = Settings::default();
        assert!(apply(3, &mut s));
        assert_eq!(s.color, ColorMode::Mono);
        assert!(!s.fill);
        assert_eq!(s.ramp, RampKind::Dense);
    }

    #[test]
    fn preset_5_is_edges_fill() {
        let mut s = Settings::default();
        assert!(apply(5, &mut s));
        assert_eq!(s.mode, Mode::Edges);
        assert!(s.fill);
    }

    #[test]
    fn apply_out_of_range_is_false() {
        let mut s = Settings::default();
        assert!(!apply(0, &mut s));
        assert!(!apply(6, &mut s));
    }

    #[test]
    fn percent_seek_halfway() {
        assert_eq!(percent_seek(5, Some(100.0)), Some(50.0));
        assert_eq!(percent_seek(0, Some(100.0)), Some(0.0));
        assert_eq!(percent_seek(9, Some(80.0)), Some(72.0));
        assert_eq!(percent_seek(9, None), None);
        assert_eq!(percent_seek(10, Some(100.0)), None);
    }
}
