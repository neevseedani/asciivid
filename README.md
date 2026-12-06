# asciivid

Play video as text in the terminal. ffmpeg decodes and scales; a pixel pipeline maps
frames to glyphs; a diff renderer writes only the cells that changed.

![demo](docs/demo.gif)

## Benchmark

Measured on Apple M4 (arm64, NEON) with `cargo run --release --bin asciivid-bench`
(120 frames of lavfi `testsrc2` at 160x45 cells; pipeline + render only, no terminal I/O):

| mode | path | fps | avg bytes/frame |
| --- | --- | ---: | ---: |
| mono | naive | 4815.4 | 7510 |
| mono | diffed | 6699.4 | 867 |
| mono | diffed+neon | 6470.3 | 867 |
| truecolor | naive | 4030.5 | 36184 |
| truecolor | diffed | 4642.0 | 19397 |
| truecolor | diffed+neon | 4747.0 | 19397 |

Microbench of `simd::luma` and `simd::downsample` on the same frame size:

| kernel | luma fps-eq | downsample fps-eq |
| --- | ---: | ---: |
| scalar | 98686 | 54783 |
| neon | 100019 | 58063 |

AVX2 is exercised on x86_64 CI (`ubuntu-latest` bench job).

## Install

Requires [ffmpeg](https://ffmpeg.org/) on `PATH`.

```bash
brew install ffmpeg   # or: sudo apt install ffmpeg
cargo install --path .
```

## Usage

```bash
asciivid clip.mp4
asciivid https://example.com/clip.mp4
asciivid webcam          # default camera
asciivid webcam:1        # camera index
asciivid clip.mp4 -o out.txt
asciivid clip.mp4 -o out.html
asciivid clip.mp4 -o out.gif -W 80
```

### Flags

| Flag | Description |
| --- | --- |
| `-o`, `--export PATH` | Write `.txt`, `.html`, or `.gif` instead of playing |
| `-r`, `--ramp` | Glyph ramp: `standard`, `dense`, `blocks`, `braille`, `custom` |
| `--chars STRING` | Custom ramp, darkest to brightest (implies `--ramp custom`) |
| `--invert` | Swap dark and bright glyphs |
| `-c`, `--color` | `mono`, `16`, `256`, `truecolor`, `grayscale` |
| `--fill` | Paint cell backgrounds with color |
| `-m`, `--mode` | `ramp`, `edges`, `shape` |
| `-d`, `--dither` | `none`, `fs`, `ordered` |
| `--edge-threshold F` | Edge strength threshold (0..1) |
| `-W`, `--width COLS` | Output width in cells |
| `-H`, `--height ROWS` | Output height in cells |
| `--cell-aspect F` | Cell width / height for aspect correction (default 0.5) |
| `-b`, `--brightness F` | Brightness offset, -1..1 |
| `--contrast F` | Contrast multiplier around mid gray |
| `--gamma F` | Gamma; above 1 brightens midtones |
| `--saturation F` | Color saturation; 0 is gray |
| `--speed F` | Playback speed multiplier |
| `--loop` | Restart at end of input |
| `--seek TIME` | Start position (`90`, `1:30`, `1:02:03.5`) |
| `-t`, `--duration TIME` | Stop after this much input time |
| `--fps F` | Override frame rate |
| `--mute` | Do not play audio |
| `--status` | Show the status line |
| `--config PATH` | TOML config file |

### Keybindings

```
Keys while playing:
  q / Esc / Ctrl-C   quit
  space              pause / resume
  left / right       seek -5s / +5s (down / up: -30s / +30s)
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
  ?                  toggle key help
```

### Config file

Optional `~/.config/asciivid/config.toml` (kebab-case keys). CLI flags override the file.

```toml
ramp = "dense"
color = "256"
contrast = 1.2
loop = true
mute = false
status = true
```

## Layout

| Path | Role |
| --- | --- |
| `src/main.rs` | CLI entry |
| `src/config.rs` | Settings, flags, key help |
| `src/ffmpeg.rs` | ffmpeg / ffprobe / ffplay |
| `src/pipeline.rs` | RGB24 frame to cell grid |
| `src/simd.rs` | Luma and downsample (scalar, NEON, AVX2) |
| `src/adjust.rs` | Brightness / contrast / gamma LUT |
| `src/map.rs` | Ramp, braille, edges, shape mappers |
| `src/dither.rs` | Floyd-Steinberg and ordered dither |
| `src/font.rs` | 8x8 glyphs for shape mode and GIF |
| `src/grid.rs` | Cell grid |
| `src/color.rs` | Color quantization and SGR |
| `src/render.rs` | Full and diff terminal renderers |
| `src/layout.rs` | Fit grid to terminal / aspect |
| `src/player.rs` | Real-time playback loop |
| `src/export.rs` | `.txt` / `.html` / `.gif` export |
| `src/bin/bench.rs` | Throughput bench |

## License

MIT. See [LICENSE](LICENSE).
