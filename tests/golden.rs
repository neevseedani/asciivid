//! Golden output for the pipeline: synthetic frames plus one ffmpeg end-to-end export.
//!
//! Rewrite fixtures with `UPDATE_GOLDEN=1 cargo test --test golden`.

use asciivid::config::{ColorMode, Dither, Mode, RampKind, Settings};
use asciivid::pipeline::{Pipeline, SUB_H, SUB_W};
use asciivid::simd::Kernel;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn update_mode() -> bool {
    matches!(
        std::env::var("UPDATE_GOLDEN").as_deref(),
        Ok("1") | Ok("true")
    )
}

fn assert_golden(name: &str, got: &str) {
    let path = golden_dir().join(format!("{name}.txt"));
    if update_mode() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, got).unwrap();
        return;
    }
    let want = fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "missing golden {}: {e}; run UPDATE_GOLDEN=1 cargo test --test golden",
            path.display()
        )
    });
    assert_eq!(
        got, want,
        "golden mismatch for {name}; run UPDATE_GOLDEN=1 cargo test --test golden to rewrite"
    );
}

fn settings(mode: Mode, ramp: RampKind, dither: Dither) -> Settings {
    Settings {
        mode,
        ramp,
        dither,
        color: ColorMode::Mono,
        ..Settings::default()
    }
}

/// Horizontal left-to-right gray ramp, full height.
fn gradient_h(w: usize, h: usize) -> Vec<u8> {
    let mut rgb = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let v = if w <= 1 {
                128
            } else {
                ((x * 255) / (w - 1)) as u8
            };
            let i = (y * w + x) * 3;
            rgb[i] = v;
            rgb[i + 1] = v;
            rgb[i + 2] = v;
        }
    }
    rgb
}

/// Filled circle centered in the frame.
fn circle(w: usize, h: usize) -> Vec<u8> {
    let mut rgb = vec![0u8; w * h * 3];
    let cx = (w as f32 - 1.0) / 2.0;
    let cy = (h as f32 - 1.0) / 2.0;
    let r = (w.min(h) as f32) * 0.35;
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let v = if dx * dx + dy * dy <= r * r { 255 } else { 0 };
            let i = (y * w + x) * 3;
            rgb[i] = v;
            rgb[i + 1] = v;
            rgb[i + 2] = v;
        }
    }
    rgb
}

/// Bright diagonal band from top-left to bottom-right.
fn diagonal(w: usize, h: usize) -> Vec<u8> {
    let mut rgb = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let t = if h <= 1 {
                0
            } else {
                (y * (w.saturating_sub(1))) / (h - 1)
            };
            let v = if x.abs_diff(t) <= 1 { 255 } else { 0 };
            let i = (y * w + x) * 3;
            rgb[i] = v;
            rgb[i + 1] = v;
            rgb[i + 2] = v;
        }
    }
    rgb
}

fn run_case(name: &str, cols: usize, rows: usize, rgb: &[u8], s: &Settings) {
    let mut p = Pipeline::new(cols, rows, Kernel::Scalar);
    let (fw, fh) = p.frame_size();
    assert_eq!(rgb.len(), fw * fh * 3);
    let text = p.process(rgb, s).to_text();
    assert_golden(name, &text);
}

#[test]
fn golden_ramp_standard_gradient() {
    let cols = 24;
    let rows = 8;
    let rgb = gradient_h(cols * SUB_W, rows * SUB_H);
    run_case(
        "ramp_standard_gradient",
        cols,
        rows,
        &rgb,
        &settings(Mode::Ramp, RampKind::Standard, Dither::None),
    );
}

#[test]
fn golden_ramp_dense_gradient() {
    let cols = 24;
    let rows = 8;
    let rgb = gradient_h(cols * SUB_W, rows * SUB_H);
    run_case(
        "ramp_dense_gradient",
        cols,
        rows,
        &rgb,
        &settings(Mode::Ramp, RampKind::Dense, Dither::None),
    );
}

#[test]
fn golden_ramp_blocks_gradient() {
    let cols = 24;
    let rows = 8;
    let rgb = gradient_h(cols * SUB_W, rows * SUB_H);
    run_case(
        "ramp_blocks_gradient",
        cols,
        rows,
        &rgb,
        &settings(Mode::Ramp, RampKind::Blocks, Dither::None),
    );
}

#[test]
fn golden_braille_circle() {
    let cols = 16;
    let rows = 8;
    let rgb = circle(cols * SUB_W, rows * SUB_H);
    run_case(
        "braille_circle",
        cols,
        rows,
        &rgb,
        &settings(Mode::Ramp, RampKind::Braille, Dither::None),
    );
}

#[test]
fn golden_edges_diagonal() {
    let cols = 20;
    let rows = 10;
    let rgb = diagonal(cols * SUB_W, rows * SUB_H);
    run_case(
        "edges_diagonal",
        cols,
        rows,
        &rgb,
        &settings(Mode::Edges, RampKind::Standard, Dither::None),
    );
}

#[test]
fn golden_shape_circle() {
    let cols = 16;
    let rows = 8;
    let rgb = circle(cols * SUB_W, rows * SUB_H);
    run_case(
        "shape_circle",
        cols,
        rows,
        &rgb,
        &settings(Mode::Shape, RampKind::Standard, Dither::None),
    );
}

#[test]
fn golden_fs_dither_gradient() {
    let cols = 24;
    let rows = 8;
    let rgb = gradient_h(cols * SUB_W, rows * SUB_H);
    run_case(
        "fs_dither_gradient",
        cols,
        rows,
        &rgb,
        &settings(Mode::Ramp, RampKind::Standard, Dither::FloydSteinberg),
    );
}

#[test]
fn golden_ordered_dither_gradient() {
    let cols = 24;
    let rows = 8;
    let rgb = gradient_h(cols * SUB_W, rows * SUB_H);
    run_case(
        "ordered_dither_gradient",
        cols,
        rows,
        &rgb,
        &settings(Mode::Ramp, RampKind::Standard, Dither::Ordered),
    );
}

fn ffmpeg_on_path() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[test]
fn golden_ffmpeg_export_txt() {
    if !ffmpeg_on_path() {
        eprintln!("skipping golden_ffmpeg_export_txt: ffmpeg not on PATH");
        return;
    }

    let dir = std::env::temp_dir().join(format!(
        "asciivid-golden-e2e-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let clip = dir.join("x.nut");
    let out = dir.join("out.txt");

    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=128x96:rate=10",
            "-t",
            "1",
            "-c:v",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            clip.to_str().unwrap(),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("spawn ffmpeg");
    assert!(status.success(), "ffmpeg failed to generate test clip");

    let bin = env!("CARGO_BIN_EXE_asciivid");
    let status = Command::new(bin)
        .args([
            clip.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "-W",
            "32",
            "-c",
            "mono",
        ])
        .status()
        .expect("spawn asciivid");
    assert!(status.success(), "asciivid export failed");

    let got = fs::read_to_string(&out).expect("read export");
    assert_golden("ffmpeg_export", &got);

    let _ = fs::remove_dir_all(&dir);
}
