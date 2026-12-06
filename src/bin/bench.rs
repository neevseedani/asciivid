//! Throughput bench for the pixel pipeline and terminal renderer.
//!
//! Usage:
//!   cargo run --release --bin asciivid-bench [-- CLIP]
//!
//! Without CLIP, generates a short lavfi clip with ffmpeg (testsrc2).

use anyhow::{bail, Context, Result};
use asciivid::config::{ColorMode, Settings};
use asciivid::ffmpeg::{Decoder, Source};
use asciivid::pipeline::{Pipeline, SUB_H, SUB_W};
use asciivid::render::Renderer;
use asciivid::simd::{downsample, luma, Kernel};
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

const COLS: usize = 160;
const ROWS: usize = 45;
const TARGET_FRAMES: usize = 120;

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let clip = resolve_clip()?;
    let frames = decode_frames(&clip, TARGET_FRAMES)?;
    if frames.is_empty() {
        bail!("no frames decoded from {}", clip.display());
    }
    let n = frames.len();
    let kernel = Kernel::detect();
    println!(
        "asciivid-bench: {} frames at {COLS}x{ROWS} cells, kernel={}",
        n,
        kernel.name()
    );
    println!("source: {}", clip.display());
    println!();

    println!("| mode | path | fps | avg bytes/frame |");
    println!("| --- | --- | ---: | ---: |");

    for color in [ColorMode::Mono, ColorMode::Truecolor] {
        let label = match color {
            ColorMode::Mono => "mono",
            ColorMode::Truecolor => "truecolor",
            _ => unreachable!(),
        };
        let settings = Settings {
            color,
            ..Settings::default()
        };

        let (fps, bytes) = measure_path(&frames, &settings, Kernel::Scalar, false);
        println!("| {label} | naive | {fps:.1} | {bytes:.0} |");

        let (fps, bytes) = measure_path(&frames, &settings, Kernel::Scalar, true);
        println!("| {label} | diffed | {fps:.1} | {bytes:.0} |");

        let (fps, bytes) = measure_path(&frames, &settings, kernel, true);
        println!(
            "| {label} | diffed+{} | {fps:.1} | {bytes:.0} |",
            kernel.name()
        );
    }

    println!();
    microbench_simd(kernel, &frames[0]);
    Ok(())
}

fn resolve_clip() -> Result<PathBuf> {
    let mut args = env::args().skip(1);
    if let Some(p) = args.next() {
        return Ok(PathBuf::from(p));
    }
    let dir = env::temp_dir().join(format!("asciivid-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("bench.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=30",
            "-t",
            "4",
            "-pix_fmt",
            "yuv420p",
            path.to_str().unwrap(),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .context("spawning ffmpeg to generate bench clip")?;
    if !status.success() {
        bail!("ffmpeg failed to generate bench clip; pass a file path instead");
    }
    Ok(path)
}

fn decode_frames(path: &Path, limit: usize) -> Result<Vec<Vec<u8>>> {
    let probe = Pipeline::new(COLS, ROWS, Kernel::Scalar);
    let (w, h) = probe.frame_size();
    let src = Source::File(path.display().to_string());
    let dec = Decoder::spawn(&src, 0.0, w, h, 30.0, Some(limit as f64 / 30.0 + 0.5))?;
    let mut frames = Vec::with_capacity(limit);
    while frames.len() < limit {
        match dec.rx.recv() {
            Ok(f) => frames.push(f.rgb),
            Err(_) => break,
        }
    }
    Ok(frames)
}

fn measure_path(frames: &[Vec<u8>], settings: &Settings, kernel: Kernel, diff: bool) -> (f64, f64) {
    let mut pipeline = Pipeline::new(COLS, ROWS, kernel);
    let mut renderer = Renderer::new();
    // Warmup so the first full redraw is not counted in the hot path for diff mode.
    let warm = pipeline.process(&frames[0], settings);
    let _ = if diff {
        renderer.render_diff(warm)
    } else {
        renderer.render_full(warm)
    };

    let mut total_bytes = 0usize;
    let start = Instant::now();
    for rgb in frames {
        let grid = pipeline.process(rgb, settings);
        let out = if diff {
            renderer.render_diff(grid)
        } else {
            renderer.render_full(grid)
        };
        total_bytes += out.len();
    }
    let elapsed = start.elapsed().as_secs_f64().max(1e-9);
    let n = frames.len() as f64;
    (n / elapsed, total_bytes as f64 / n)
}

fn microbench_simd(detected: Kernel, sample: &[u8]) {
    let (w, h) = Pipeline::new(COLS, ROWS, Kernel::Scalar).frame_size();
    assert!(sample.len() >= w * h * 3);
    let rgb = &sample[..w * h * 3];
    let mut luma_out = vec![0u8; w * h];
    let mut down_out = vec![0u8; COLS * ROWS];

    println!("| kernel | luma fps-eq | downsample fps-eq |");
    println!("| --- | ---: | ---: |");

    for k in [Kernel::Scalar, detected] {
        // Warm
        luma(k, rgb, &mut luma_out);
        downsample(k, &luma_out, w, h, 1, SUB_W, SUB_H, &mut down_out);

        let iters = 200usize;
        let start = Instant::now();
        for _ in 0..iters {
            luma(k, rgb, &mut luma_out);
        }
        let luma_secs = start.elapsed().as_secs_f64().max(1e-9);
        let luma_fps = iters as f64 / luma_secs;

        let start = Instant::now();
        for _ in 0..iters {
            downsample(k, &luma_out, w, h, 1, SUB_W, SUB_H, &mut down_out);
        }
        let down_secs = start.elapsed().as_secs_f64().max(1e-9);
        let down_fps = iters as f64 / down_secs;

        println!("| {} | {luma_fps:.0} | {down_fps:.0} |", k.name());
        if k == Kernel::Scalar && detected == Kernel::Scalar {
            break;
        }
    }
}
