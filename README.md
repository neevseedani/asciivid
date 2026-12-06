# asciivid

Play video as text in the terminal. ffmpeg decodes and scales; a pixel pipeline maps
frames to glyphs; a diff renderer writes only the cells that changed.

Playback loops by default. The status HUD stays on so you can see the current look
and jump between presets while the clip runs.

![demo](docs/demo.gif)

## Quick start

```bash
brew install ffmpeg   # or: sudo apt install ffmpeg
cargo install --path .
asciivid clip.mp4 -c truecolor --fill
```

`--fill` paints each cell's background with the sampled color and draws the glyph
on top (mosaic look). While playing, press `1` for that preset, or `2`..`5` for
others. Press `?` for the full key list.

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

### Looks gallery

Same looks as in-player presets `1`..`5`:

```bash
# 1 mosaic - colored cell backgrounds + glyphs
asciivid clip.mp4 -c truecolor --fill

# 2 glyphs - colored glyphs on the default background
asciivid clip.mp4 -c truecolor

# 3 mono dense - high-detail grayscale ramp
asciivid clip.mp4 -c mono -r dense

# 4 braille - 2x4 dots per cell
asciivid clip.mp4 -c truecolor -r braille

# 5 edges + fill - Sobel lines over a filled ramp
asciivid clip.mp4 -c truecolor --fill -m edges
```

Other useful combinations:

```bash
asciivid clip.mp4 -c 256 --fill -r blocks
asciivid clip.mp4 -c mono -d fs
asciivid clip.mp4 -c truecolor -m shape
asciivid clip.mp4 --invert          # for light terminal backgrounds
asciivid clip.mp4 --loop=false      # play once (loop is on by default)
asciivid clip.mp4 --status=false    # hide the HUD
```

### Playback

- Loop and status HUD are on by default.
- HUD example: `> 1:12/3:40 loop* 1.00x | ramp:standard color:truecolor fill* mode:ramp | 1-5 presets ^0-9 seek% ?:help`
- `l` toggles loop; `s` toggles the HUD; `1`..`5` apply look presets without restarting.
- Arrows seek by 5s / 30s. `Ctrl+0` .. `Ctrl+9` jump to 0% .. 90% of the clip.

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
| `--loop` | Loop playback (`true` by default; use `--loop=false` to disable) |
| `--seek TIME` | Start position (`90`, `1:30`, `1:02:03.5`) |
| `-t`, `--duration TIME` | Stop after this much input time |
| `--fps F` | Override frame rate |
| `--mute` | Do not play audio |
| `--status` | Status HUD (`true` by default; use `--status=false` to hide) |
| `--config PATH` | TOML config file |

### Keybindings

```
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
  ?                  toggle key help
```

### Config file

Optional `~/.config/asciivid/config.toml` (kebab-case keys). CLI flags override the file.

```toml
ramp = "standard"
color = "truecolor"
fill = true
loop = true
status = true
mute = false
contrast = 1.0
```

## Layout

| Path | Role |
| --- | --- |
| `src/main.rs` | CLI entry |
| `src/config.rs` | Settings, flags, key help |
| `src/presets.rs` | Look presets and percent-seek helper |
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
