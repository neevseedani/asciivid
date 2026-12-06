# asciivid design

## Intent

A fast, visual Rust project for a portfolio of systems work: play any video
(file, URL, webcam) as text in the terminal in real time, with deep
customization and measured performance work (diff rendering, SIMD).

## Goals

- Real-time playback at the source frame rate, dropping frames to hold the clock.
- Diff rendering: double buffered cell grids, only changed cells rewritten, one
  `write` per frame.
- Customization via CLI flags, an optional TOML config, and live keybindings.
- SIMD (NEON on aarch64, AVX2 on x86_64 with runtime detection) for luminance
  and downsampling, with a scalar fallback that is the reference in tests.
- A benchmark binary reporting fps and bytes per frame for naive vs diffed vs
  SIMD. Only real numbers go in the README.
- Export: text frames, a self-contained HTML player, GIF.

## Non-goals

- Decoding video in Rust. ffmpeg does all decoding and scaling of the source.
- A GUI, or Windows webcam support (Windows can still play files).

## Approaches considered

1. ffmpeg subprocess piping `rawvideo rgb24` (picked). No native linking, every
   codec and protocol ffmpeg supports, scaling done once by ffmpeg.
2. `ffmpeg-next` bindings. Tighter control but heavy native build and version
   pinning; bad for CI and for users.
3. Pure-Rust decoders. Narrow format support.

## Architecture

```
ffmpeg (decode, scale to W*sx x H*sy, rgb24) --pipe--> decoder thread
  -> bounded channel of Frame{pts, rgb}
  -> player loop (clock, drop late frames, keys)
       -> pipeline: adjust (brightness/contrast/gamma/saturation)
                    -> luma (SIMD) -> mapper (ramp | braille | edges | shape)
                    -> dither (none | floyd-steinberg | ordered)
                    -> CellGrid {ch, fg, bg}
       -> Renderer: diff against previous grid, emit minimal ANSI, one write
```

- ffmpeg scales to a sub-cell resolution: 2x4 pixels per cell for braille, 2x2
  for edges and shape matching, 1x2 (two rows averaged) otherwise. Aspect
  correction uses a configurable cell aspect (default 0.5 width/height).
- Seek restarts ffmpeg with `-ss`. Speed changes the clock rate. Loop restarts
  at end of input.
- Color modes: mono, 16, 256, truecolor, grayscale; fg-only or background fill.
- Shape matching: rasterize glyphs from a built-in 1-bit 8x8 font for printable
  ASCII, downsample to the patch size, pick the glyph with minimum squared error
  against the normalized cell patch.
- Edge mode: Sobel gradient; magnitude above threshold picks `- / | \` by
  angle, otherwise the ramp glyph.
- Audio (stretch): a second ffmpeg/ffplay process for audio started with the
  same `-ss` offset, restarted on seek, paused by suspending it.
- Config precedence: defaults < TOML file (`--config` or
  `~/.config/asciivid/config.toml`) < CLI flags.

## Crates

clap (derive), crossterm, serde + toml, anyhow, signal-free. No image crate:
GIF export pipes RGB frames rendered from cells with the built-in font into
ffmpeg's GIF encoder (palettegen).

## Testing

Unit tests for ramp mapping, dithering, diffing, SIMD vs scalar equality,
config merging. Golden tests: generate a tiny clip with ffmpeg `testsrc`
(skipped if ffmpeg is absent) and compare text-frame output to checked-in
goldens. Clippy with `-D warnings`. CI on ubuntu and macos.

## Left to the builder

Exact keybindings, default values, HTML player look.
