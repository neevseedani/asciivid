# Handoff: remaining work on asciivid

State at handoff (commit afb9142 plus this file): Tasks 1-5 of
`docs/superpowers/plans/2026-12-06-asciivid.md` are done. 59 unit tests pass,
`cargo clippy --all-targets -- -D warnings` is clean, `cargo fmt` applied.
Spec: `docs/superpowers/specs/2026-12-06-asciivid-design.md`.

Already working and verified by hand in a pty: playback at 30 and 60 fps with
0-1 dropped frames (1080p60 source, 200x56 grid) in every mode, keybindings,
resize, pause, seek, audio via ffplay, terminal restore on exit and panic.
Export (`-o out.txt|out.html|out.gif`) is implemented in `src/export.rs`.

## Hard rules (from the owner)

- Never use the em dash character anywhere. Use a plain `-`.
- README: no emojis, no marketing language, and only benchmark numbers from
  real runs. Never invent numbers.
- Commits: no co-author / agent attribution lines.
- Do not create the GitHub repo or push without asking the owner.
- Personal videos (for example in ~/Downloads) may be used only for local
  playback checks. Never commit them or use them in the README, demo or bench.

## Remaining work

### 1. Golden tests (`tests/golden.rs`, `tests/golden/*.txt`)

- Synthetic in-process frames (gradients, a circle, diagonal lines) run through
  `Pipeline::new(cols, rows, Kernel::Scalar).process(&rgb, &settings)` for each
  mode: ramp (standard, dense, blocks), braille, edges, shape, plus fs and
  ordered dither. Compare `CellGrid::to_text()` against `tests/golden/<name>.txt`.
  `UPDATE_GOLDEN=1 cargo test --test golden` rewrites them.
  Frame size per grid is `Pipeline::frame_size()` (4x8 source pixels per cell).
- An ffmpeg end-to-end golden: generate a lossless clip
  (`ffmpeg -f lavfi -i testsrc=size=128x96:rate=10 -t 1 -c:v rawvideo x.nut`)
  in a temp dir, run the binary (`env!("CARGO_BIN_EXE_asciivid")`) with
  `-o out.txt -W 32 -c mono`, and compare. Skip with a printed note when
  `ffmpeg` is not on PATH.

### 2. Benchmark (`src/bin/bench.rs`, currently a stub)

- Take a clip path argument, or generate one with ffmpeg testsrc2 or mandelbrot.
- Decode N frames into memory at a fixed grid of 160x45 (use `ffmpeg::Decoder`
  or a direct ffmpeg rawvideo pipe sized via `Pipeline::frame_size()`).
- Measure, for mono and truecolor:
  - naive: `Kernel::Scalar` + `Renderer::render_full` on every frame
  - diffed: `Kernel::Scalar` + `Renderer::render_diff`
  - diffed + SIMD: `Kernel::detect()` + `render_diff`
  Report frames per second (pipeline + render, no terminal I/O) and average
  bytes per frame.
- A microbench of `simd::luma` + `simd::downsample` for scalar vs detected kernel.
- Print a markdown table. Run with `cargo run --release --bin asciivid-bench`
  and paste the real output into the README with the machine noted
  (dev machine is an Apple M4, NEON; AVX2 runs only on x86 CI).

### 3. CI (`.github/workflows/ci.yml`)

ubuntu-latest and macos-latest: install ffmpeg (`apt-get install -y ffmpeg`,
`brew install ffmpeg`), then `cargo fmt --check`,
`cargo clippy --all-targets -- -D warnings`, `cargo test`. Running the bench on
ubuntu once is a good way to exercise the AVX2 path (the SIMD vs scalar tests
already cover correctness there).

### 4. Demo and README

- Demo GIF from a generated clip only, via our own exporter, e.g.
  `ffmpeg -f lavfi -i mandelbrot=size=640x360:rate=30 -t 8 mandel.mp4` then
  `asciivid mandel.mp4 -o docs/demo.gif -W 80`. Keep the file small.
- README sections: one-line summary, demo, benchmark table (real numbers),
  install (`brew install ffmpeg`, `cargo install --path .`), usage examples
  (file, URL, webcam `asciivid webcam` / device index), flag reference (from
  `Options` in `src/config.rs`), keybindings (`KEYS_HELP` in `src/config.rs`),
  config file example (`~/.config/asciivid/config.toml`, kebab-case keys),
  repo layout (one line per `src/*.rs`), license.

### 5. Final checks

`cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`,
play a real clip once in a terminal, commit. Then ask the owner about creating
the GitHub repo and pushing.

## Notes and decisions so far

- Single sub-cell resolution of 4x8 source pixels per cell for every mode, so
  modes switch live without restarting ffmpeg (spec said per-mode resolutions).
- AVX2 code is only exercised on x86_64 CI; Rosetta on the dev machine reports
  no AVX2.
- The Claude app terminal panel sometimes showed stray characters in margins;
  byte captures and a VT model replay showed asciivid never writes there, so it
  was a panel replay artifact, not a bug.
- macOS build quirk on the dev machine: the linker failed against the
  MacOSX27 SDK; building with
  `SDKROOT=/Library/Developer/CommandLineTools/SDKs/MacOSX26.sdk` fixed it.
- Disk space was very low during development; `brew cleanup` was run, which
  also removed old kegs and autoremoved icu4c@77.
