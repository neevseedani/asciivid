//! Settings: defaults, optional TOML config file, CLI flags, in that order of precedence.

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, ValueEnum};
use serde::Deserialize;
use std::path::{Path, PathBuf};

pub const KEYS_HELP: &str = "\
Keys while playing:
  q / Esc / Ctrl-C   quit
  space              pause / resume
  left / right       seek -5s / +5s (down / up: -30s / +30s)
  Ctrl+0 .. Ctrl+9   jump to 0% .. 90% of the clip
  l                  toggle loop
  1 .. 5             look presets (mosaic, glyphs, mono-dense, braille, edges-fill)
  , / .              speed down / up
  r                  cycle glyph ramp
  c                  cycle color mode
  e                  cycle mode (ramp, edges, shape)
  d                  cycle dithering
  i                  toggle invert
  f                  toggle background fill
  - / +              contrast down / up
  [ / ]              brightness down / up
  g / G              gamma down / up
  m                  mute / unmute audio
  s                  toggle status line
  ?                  toggle key help";

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RampKind {
    Standard,
    Dense,
    Blocks,
    Braille,
    Custom,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ColorMode {
    Mono,
    #[value(name = "16")]
    #[serde(rename = "16")]
    Ansi16,
    #[value(name = "256")]
    #[serde(rename = "256")]
    Ansi256,
    Truecolor,
    Grayscale,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Dither {
    None,
    #[value(name = "fs", alias = "floyd-steinberg")]
    #[serde(rename = "fs", alias = "floyd-steinberg")]
    FloydSteinberg,
    Ordered,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// Brightness picks a glyph from the ramp.
    Ramp,
    /// Sobel edges drawn with / \ | -, ramp elsewhere.
    Edges,
    /// Each cell picks the ASCII glyph whose shape best matches the pixels.
    Shape,
}

macro_rules! cycle {
    ($t:ty, [$($v:ident),+]) => {
        impl $t {
            const ALL: &'static [$t] = &[$(<$t>::$v),+];
            pub fn next(self) -> Self {
                let i = Self::ALL.iter().position(|v| *v == self).unwrap_or(0);
                Self::ALL[(i + 1) % Self::ALL.len()]
            }
            pub fn name(self) -> String {
                self.to_possible_value().map(|v| v.get_name().to_string()).unwrap_or_default()
            }
        }
    };
}
cycle!(RampKind, [Standard, Dense, Blocks, Braille, Custom]);
cycle!(ColorMode, [Mono, Ansi16, Ansi256, Truecolor, Grayscale]);
cycle!(Dither, [None, FloydSteinberg, Ordered]);
cycle!(Mode, [Ramp, Edges, Shape]);

#[derive(Parser, Debug, Clone)]
#[command(name = "asciivid", version, about = "Play video as text in the terminal", after_help = KEYS_HELP)]
pub struct Cli {
    /// File path, URL, or `webcam` / `webcam:N` (avfoundation on macOS, /dev/videoN on Linux)
    pub input: String,
    /// TOML config file. Default: ~/.config/asciivid/config.toml when it exists
    #[arg(long, value_name = "PATH")]
    pub config: Option<PathBuf>,
    /// Render to a file instead of the terminal: .txt (text frames), .html (player) or .gif
    #[arg(long, short = 'o', value_name = "PATH")]
    pub export: Option<PathBuf>,
    #[command(flatten)]
    pub opts: Options,
}

/// Every knob, all optional, shared by the CLI and the TOML file so one merge handles both.
#[derive(Args, Deserialize, Debug, Default, Clone, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Options {
    /// Glyph ramp preset
    #[arg(long, short = 'r', value_enum)]
    pub ramp: Option<RampKind>,
    /// Custom ramp, darkest to brightest (implies --ramp custom)
    #[arg(long, value_name = "STRING", allow_hyphen_values = true)]
    pub chars: Option<String>,
    /// Swap dark and bright glyphs (for light terminal backgrounds)
    #[arg(long, num_args = 0..=1, default_missing_value = "true", value_name = "BOOL")]
    pub invert: Option<bool>,
    /// Color mode
    #[arg(long, short = 'c', value_enum)]
    pub color: Option<ColorMode>,
    /// Paint the cell background with the color instead of only the glyph
    #[arg(long, num_args = 0..=1, default_missing_value = "true", value_name = "BOOL")]
    pub fill: Option<bool>,
    /// Glyph selection mode
    #[arg(long, short = 'm', value_enum)]
    pub mode: Option<Mode>,
    /// Dithering applied when quantizing brightness to glyphs
    #[arg(long, short = 'd', value_enum)]
    pub dither: Option<Dither>,
    /// Edge strength (0..1) above which edges mode draws a line glyph
    #[arg(long, value_name = "F")]
    pub edge_threshold: Option<f32>,
    /// Output width in cells (default: fit the terminal)
    #[arg(long, short = 'W', value_name = "COLS")]
    pub width: Option<u16>,
    /// Output height in cells (default: from width and aspect)
    #[arg(long, short = 'H', value_name = "ROWS")]
    pub height: Option<u16>,
    /// Cell width divided by cell height, used for aspect correction
    #[arg(long, value_name = "F")]
    pub cell_aspect: Option<f32>,
    /// Added to brightness, -1..1
    #[arg(long, short = 'b', allow_hyphen_values = true, value_name = "F")]
    pub brightness: Option<f32>,
    /// Contrast multiplier around mid gray
    #[arg(long, value_name = "F")]
    pub contrast: Option<f32>,
    /// Gamma; above 1 brightens midtones
    #[arg(long, value_name = "F")]
    pub gamma: Option<f32>,
    /// Color saturation multiplier; 0 is gray
    #[arg(long, value_name = "F")]
    pub saturation: Option<f32>,
    /// Playback speed multiplier
    #[arg(long, value_name = "F")]
    pub speed: Option<f32>,
    /// Restart from the beginning at the end of input
    #[arg(long = "loop", num_args = 0..=1, default_missing_value = "true", value_name = "BOOL")]
    #[serde(rename = "loop")]
    pub looping: Option<bool>,
    /// Start position: seconds, mm:ss or hh:mm:ss
    #[arg(long, value_parser = parse_time, value_name = "TIME")]
    pub seek: Option<f64>,
    /// Stop after this much input time: seconds, mm:ss or hh:mm:ss
    #[arg(long, short = 't', value_parser = parse_time, value_name = "TIME")]
    pub duration: Option<f64>,
    /// Override the frame rate (default: the source rate)
    #[arg(long, value_name = "F")]
    pub fps: Option<f32>,
    /// Do not play audio
    #[arg(long, num_args = 0..=1, default_missing_value = "true", value_name = "BOOL")]
    pub mute: Option<bool>,
    /// Show the status line
    #[arg(long, num_args = 0..=1, default_missing_value = "true", value_name = "BOOL")]
    pub status: Option<bool>,
}

/// Fully resolved settings. The player mutates these live from keybindings.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub ramp: RampKind,
    pub chars: String,
    pub invert: bool,
    pub color: ColorMode,
    pub fill: bool,
    pub mode: Mode,
    pub dither: Dither,
    pub edge_threshold: f32,
    pub width: Option<u16>,
    pub height: Option<u16>,
    pub cell_aspect: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub gamma: f32,
    pub saturation: f32,
    pub speed: f32,
    pub looping: bool,
    pub seek: f64,
    pub duration: Option<f64>,
    pub fps: Option<f32>,
    pub mute: bool,
    pub status: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ramp: RampKind::Standard,
            chars: " .oO@".to_string(),
            invert: false,
            color: ColorMode::Truecolor,
            fill: false,
            mode: Mode::Ramp,
            dither: Dither::None,
            edge_threshold: 0.12,
            width: None,
            height: None,
            cell_aspect: 0.5,
            brightness: 0.0,
            contrast: 1.0,
            gamma: 1.0,
            saturation: 1.0,
            speed: 1.0,
            looping: true,
            seek: 0.0,
            duration: None,
            fps: None,
            mute: false,
            status: true,
        }
    }
}

pub const RAMP_STANDARD: &str = " .:-=+*#%@";
pub const RAMP_DENSE: &str =
    " .'`^\",:;Il!i><~+_-?][}{1)(|\\/tfjrxnuvczXYUJCLQ0OZmwqpdbkhao*#MW&8%B@$";
pub const RAMP_BLOCKS: &str = " \u{2591}\u{2592}\u{2593}\u{2588}";
/// Used for cells that need a ramp glyph while the braille preset is active (edges mode).
pub const RAMP_BRAILLE_FALLBACK: &str =
    " \u{2802}\u{2806}\u{2816}\u{2836}\u{2837}\u{283f}\u{287f}\u{28ff}";

impl Settings {
    /// Overlay every option that is set.
    pub fn apply(&mut self, o: &Options) {
        if let Some(c) = &o.chars {
            self.chars = c.clone();
            self.ramp = RampKind::Custom;
        }
        macro_rules! set {
            ($($f:ident),*) => { $( if let Some(v) = o.$f { self.$f = v; } )* };
        }
        set!(
            ramp,
            invert,
            color,
            fill,
            mode,
            dither,
            edge_threshold,
            cell_aspect,
            brightness
        );
        set!(contrast, gamma, saturation, speed, looping, seek, mute, status);
        if o.width.is_some() {
            self.width = o.width;
        }
        if o.height.is_some() {
            self.height = o.height;
        }
        if o.duration.is_some() {
            self.duration = o.duration;
        }
        if o.fps.is_some() {
            self.fps = o.fps;
        }
    }

    /// Defaults, then the config file, then CLI flags.
    pub fn resolve(cli: &Cli) -> Result<Self> {
        let mut s = Settings::default();
        let path = match &cli.config {
            Some(p) => Some(p.clone()),
            None => default_config_path().filter(|p| p.exists()),
        };
        if let Some(p) = path {
            s.apply(&load_toml(&p)?);
        }
        s.apply(&cli.opts);
        s.validate()?;
        Ok(s)
    }

    pub fn validate(&self) -> Result<()> {
        if self.chars.chars().count() < 2 {
            bail!("--chars needs at least 2 characters");
        }
        let ok = |v: f32, min: f32, inclusive: bool| {
            v.is_finite() && (v > min || (inclusive && v == min))
        };
        if !ok(self.contrast, 0.0, true)
            || !ok(self.gamma, 0.0, false)
            || !ok(self.saturation, 0.0, true)
        {
            bail!("contrast and saturation must be >= 0 and gamma > 0");
        }
        if !(0.05..=16.0).contains(&self.speed) {
            bail!("--speed must be between 0.05 and 16");
        }
        if !(0.1..=4.0).contains(&self.cell_aspect) {
            bail!("--cell-aspect must be between 0.1 and 4");
        }
        if !(-1.0..=1.0).contains(&self.brightness) {
            bail!("--brightness must be between -1 and 1");
        }
        if matches!(self.fps, Some(f) if !ok(f, 0.0, false)) {
            bail!("--fps must be positive");
        }
        Ok(())
    }

    /// Glyphs for brightness mapping, darkest first.
    pub fn ramp_glyphs(&self) -> Vec<char> {
        match self.ramp {
            RampKind::Standard => RAMP_STANDARD.chars().collect(),
            RampKind::Dense => RAMP_DENSE.chars().collect(),
            RampKind::Blocks => RAMP_BLOCKS.chars().collect(),
            RampKind::Braille => RAMP_BRAILLE_FALLBACK.chars().collect(),
            RampKind::Custom => self.chars.chars().collect(),
        }
    }
}

pub fn load_toml(path: &Path) -> Result<Options> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading config {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("parsing config {}", path.display()))
}

fn default_config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("asciivid").join("config.toml"))
}

/// Parse `90`, `1.5`, `1:30` or `1:02:03.5` into seconds.
pub fn parse_time(s: &str) -> Result<f64, String> {
    let mut total = 0.0;
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() > 3 {
        return Err(format!("invalid time {s:?}"));
    }
    for p in &parts {
        let v: f64 = p
            .trim()
            .parse()
            .map_err(|_| format!("invalid time {s:?}"))?;
        if v < 0.0 {
            return Err(format!("invalid time {s:?}"));
        }
        total = total * 60.0 + v;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(std::iter::once("asciivid").chain(args.iter().copied())).unwrap()
    }

    fn toml_file(text: &str) -> tempfile_lite::TempFile {
        tempfile_lite::TempFile::new("config.toml", text)
    }

    #[test]
    fn defaults_loop_and_status_on() {
        let s = Settings::default();
        assert!(s.looping);
        assert!(s.status);
    }

    #[test]
    fn toml_overrides_defaults() {
        let f = toml_file("ramp = \"dense\"\ncontrast = 1.5\ncolor = \"256\"\nloop = true\n");
        let s = Settings::resolve(&cli(&["in.mp4", "--config", f.path_str()])).unwrap();
        assert_eq!(s.ramp, RampKind::Dense);
        assert_eq!(s.contrast, 1.5);
        assert_eq!(s.color, ColorMode::Ansi256);
        assert!(s.looping);
        assert_eq!(s.gamma, 1.0);
    }

    #[test]
    fn cli_overrides_toml() {
        let f = toml_file("ramp = \"dense\"\ncontrast = 1.5\ninvert = true\n");
        let s = Settings::resolve(&cli(&[
            "in.mp4",
            "--config",
            f.path_str(),
            "--ramp",
            "blocks",
            "--contrast",
            "0.8",
            "--invert=false",
        ]))
        .unwrap();
        assert_eq!(s.ramp, RampKind::Blocks);
        assert_eq!(s.contrast, 0.8);
        assert!(!s.invert);
    }

    #[test]
    fn chars_selects_custom_ramp() {
        let s = Settings::resolve(&cli(&["in.mp4", "--chars", " .xX"])).unwrap();
        assert_eq!(s.ramp, RampKind::Custom);
        assert_eq!(s.ramp_glyphs(), vec![' ', '.', 'x', 'X']);
    }

    #[test]
    fn bare_bool_flag_means_true() {
        let s = Settings::resolve(&cli(&["in.mp4", "--invert", "--fill", "--loop"])).unwrap();
        assert!(s.invert && s.fill && s.looping);
    }

    #[test]
    fn unknown_toml_key_is_an_error() {
        let f = toml_file("rampp = \"dense\"\n");
        assert!(Settings::resolve(&cli(&["in.mp4", "--config", f.path_str()])).is_err());
    }

    #[test]
    fn rejects_one_char_ramp() {
        assert!(Settings::resolve(&cli(&["in.mp4", "--chars", "x"])).is_err());
    }

    #[test]
    fn parses_times() {
        assert_eq!(parse_time("90"), Ok(90.0));
        assert_eq!(parse_time("1:30"), Ok(90.0));
        assert_eq!(parse_time("1:02:03.5"), Ok(3723.5));
        assert!(parse_time("a:b").is_err());
    }

    #[test]
    fn cycling_wraps() {
        assert_eq!(Mode::Shape.next(), Mode::Ramp);
        assert_eq!(ColorMode::Mono.next(), ColorMode::Ansi16);
        assert_eq!(ColorMode::Ansi16.name(), "16");
    }

    /// Minimal temp file helper so tests need no extra crate.
    mod tempfile_lite {
        use std::path::PathBuf;
        pub struct TempFile(PathBuf);
        impl TempFile {
            pub fn new(name: &str, text: &str) -> Self {
                static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let dir =
                    std::env::temp_dir().join(format!("asciivid-test-{}-{n}", std::process::id()));
                std::fs::create_dir_all(&dir).unwrap();
                let p = dir.join(name);
                std::fs::write(&p, text).unwrap();
                TempFile(p)
            }
            pub fn path_str(&self) -> &str {
                self.0.to_str().unwrap()
            }
        }
        impl Drop for TempFile {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
            }
        }
    }
}
