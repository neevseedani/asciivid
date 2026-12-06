# Playback UX and README depth

## Intent

Make it easier to compare looks and control transport while playing, without a
second UI mode. Deepen the GitHub README so examples show fill, ramps, modes,
loop/seek, config, and export clearly.

## Goals

- Always-on status HUD by default with labeled look state and key hints.
- Numbered look presets (`1`..`5`) that switch instantly at the current position.
- Clearer seek/loop: toggle loop live, jump by percentage, keep existing arrows.
- Default `loop = true` and `status = true` (CLI / config / keys can still turn them off).
- README sections with concrete command examples for common looks and features.
- No em dash characters. README stays free of emojis and marketing language;
  bench numbers remain measured only.

## Non-goals

- Mid-session file open / path prompt.
- Multi-line control panel or a separate TUI "lab" mode.
- Mouse / clickable progress bar.
- Changing the export formats or pipeline algorithms.

## Approaches considered

1. Enhance the existing single status line (picked). Fits current player layout,
   small surface area, keyboard-native.
2. Multi-line overlay chrome. Clearer but costs rows and more redraw logic.
3. Separate ratatui-style lab. Too heavy for the chosen scope.

## Defaults

| Setting | Old default | New default |
| --- | --- | --- |
| `loop` / `looping` | `false` | `true` |
| `status` | `false` | `true` |

`--loop=false`, `--status=false`, TOML, and the `l` / `s` keys still override.
Webcam / live sources ignore looping (unchanged).

## HUD

When `status` is on (default), the bottom line shows transport + look + hints,
truncated to the terminal width, dimmed as today:

```
> 1:12/3:40 loop* 1.00x | ramp:standard color:truecolor fill* mode:ramp | 1-5 presets ^0-9 seek% ?:help
```

Rules:

- ASCII markers only: `>` playing, `||` paused, `loop*` / `loop-`, `fill*` when fill is on.
- Look fields update immediately when ramp / color / fill / mode / dither /
  invert / speed change.
- Technical extras (dropped frames, B/frame, kernel) move behind `?` help or a
  compact tail when width allows; the labeled look state takes priority.
- `s` still hides the HUD; `?` swaps the line for the full key list (include new
  keys: `l`, `1`-`5`, `Ctrl+0`..`Ctrl+9`).

## Presets

Keys `1`..`5` apply a fixed look. Seek position, pause state, speed, mute, and
grid size are unchanged. After apply, force a redraw (invalidate if needed).

| Key | Name | Settings |
| --- | --- | --- |
| `1` | mosaic | `color=truecolor`, `fill=true`, `mode=ramp`, `ramp=standard`, `dither=none`, `invert=false` |
| `2` | glyphs | `color=truecolor`, `fill=false`, `mode=ramp`, `ramp=standard`, `dither=none`, `invert=false` |
| `3` | mono-dense | `color=mono`, `fill=false`, `mode=ramp`, `ramp=dense`, `dither=none`, `invert=false` |
| `4` | braille | `color=truecolor`, `fill=false`, `mode=ramp`, `ramp=braille`, `dither=none`, `invert=false` |
| `5` | edges-fill | `color=truecolor`, `fill=true`, `mode=edges`, `ramp=standard`, `dither=none`, `invert=false` |

Brightness / contrast / gamma are left as the user left them (not reset).
Presets live in code as a small table (e.g. `presets::PRESETS`) so tests can
assert each key maps to the expected `Settings` fields.

## Transport keys

| Key | Action |
| --- | --- |
| `l` | Toggle `looping`; HUD reflects `loop*` / `loop-` |
| `Ctrl+0` .. `Ctrl+9` | Seek to 0% .. 90% of duration (files/URLs with known duration only; no-op for live) |
| arrows / `,` `.` / space / `m` | Unchanged |

Digit keys without Ctrl are reserved for presets (`1`..`5`); bare `0`/`6`/`7`/`8`/`9`
do nothing (avoid accidental seeks while learning presets).

Seek percentage: `pos = duration * (n as f64) * 0.1`, clamped like existing
`seek()`, then `restart` + optional paused-frame draw.

## README

Expand `README.md` (still no emojis / marketing / invented benches):

1. Keep one-line summary, demo GIF, measured bench table.
2. **Quick start** with fill mosaic as the featured look.
3. **Looks gallery** - command blocks for presets 1-5 equivalents (CLI flags).
4. **Playback** - loop default, `l`, arrows, `Ctrl+0`..`9`, status HUD, key table
   updated.
5. **Config file** example covering loop/status/fill/color.
6. **Export / webcam / URL** short examples (existing coverage, tightened).
7. Layout + license unchanged in spirit.

## Files to touch

- `src/config.rs` - defaults, `KEYS_HELP`, maybe preset docs in after_help
- `src/presets.rs` (new) - preset table + `apply(n, &mut Settings)`
- `src/player.rs` - HUD text, `l`, Ctrl+digit seek, digit presets
- `src/lib.rs` - export `presets` module
- tests: unit tests for presets; player key behavior if easy to unit-test via
  a pure helper for "digit + modifiers -> action"
- `README.md`

## Testing

- `presets::tests` - each index 1..=5 sets the documented fields.
- Config defaults test: `Settings::default()` has `looping` and `status` true.
- Seek percent helper: `0 -> 0.0`, `5 -> 0.5 * duration`, live/None duration -> None.
- Manual: play a file, hit `1`..`5`, `l`, `Ctrl+5`, confirm HUD and loop at EOF.
- `cargo test`, `clippy --all-targets -- -D warnings`, `fmt`.

## Out of scope follow-ups

- Saving user presets to the config file.
- Opening another file without quitting.
