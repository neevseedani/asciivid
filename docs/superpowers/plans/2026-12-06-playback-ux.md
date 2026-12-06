# Playback UX Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Always-on HUD, look presets 1-5, loop/status defaults on, Ctrl+digit seek, deeper README.

**Architecture:** Small `presets` module applies look fields onto `Settings`; player HUD and keys consume it; defaults change in `Settings::default`; README documents the gallery.

**Tech Stack:** Existing Rust crate (clap, crossterm). No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-06-playback-ux-design.md`

## Global Constraints

- No em dash; plain `-`.
- README: no emojis, no marketing, only measured bench numbers.
- `cargo test` and `cargo clippy --all-targets -- -D warnings` pass.
- Do not invent bench numbers.

---

### Task 1: Presets module + default loop/status

**Files:**
- Create: `src/presets.rs`
- Modify: `src/lib.rs`, `src/config.rs` (`Settings::default`, `KEYS_HELP`)
- Test: unit tests inside `src/presets.rs` and `src/config.rs`

**Interfaces:**
- Produces: `presets::apply(n: u8, s: &mut Settings) -> bool` where `n` is 1..=5; returns false if out of range
- Produces: `presets::percent_seek(n: u8, duration: Option<f64>) -> Option<f64>` for Ctrl+0..=9

- [ ] **Step 1: Add failing tests for presets and defaults**

In `src/presets.rs`:

```rust
pub fn apply(n: u8, s: &mut Settings) -> bool { false }
pub fn percent_seek(n: u8, duration: Option<f64>) -> Option<f64> { None }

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
    }

    #[test]
    fn percent_seek_halfway() {
        assert_eq!(percent_seek(5, Some(100.0)), Some(50.0));
        assert_eq!(percent_seek(0, Some(100.0)), Some(0.0));
        assert_eq!(percent_seek(9, None), None);
    }
}
```

In `config::tests`, assert `Settings::default().looping` and `.status` are true.

- [ ] **Step 2: Implement presets + flip defaults**

Preset table per spec. `apply` sets color/fill/mode/ramp/dither/invert only. `percent_seek`: if `n > 9` or duration missing, `None`; else `Some(duration * n as f64 * 0.1)`.

Default `looping: true`, `status: true`. Update `KEYS_HELP` with `l`, `1-5`, `Ctrl+0-9`.

- [ ] **Step 3: `cargo test` presets + config; commit**

---

### Task 2: Player HUD + keys

**Files:**
- Modify: `src/player.rs` (`status_text`, `key`)

- [ ] **Step 1: Rewrite `status_text` to labeled HUD**

ASCII markers: `>` / `||`, `loop*` / `loop-`, `fill*` when fill on. Prefer look labels over dropped/B/frame when truncating.

- [ ] **Step 2: Wire keys**

- `l` toggles `s.looping`
- `Char('1')`..=`Char('5')` without Ctrl -> `presets::apply`
- `Char('0')`..=`Char('9')` with CONTROL -> `percent_seek` then absolute seek via existing restart path (extract absolute seek or `seek(target - clock.now())`)

Update help string in `push_status` to list new keys.

- [ ] **Step 3: `cargo test` + clippy; commit**

---

### Task 3: README gallery

**Files:**
- Modify: `README.md`

- [ ] **Step 1: Expand README** with quick start (fill mosaic), looks gallery matching presets 1-5 as CLI flags, playback section (loop default, keys), updated key table, config example with loop/status/fill. Keep existing bench table unchanged.

- [ ] **Step 2: Final verify + commit**

`cargo test`, `clippy --all-targets -- -D warnings`, `fmt --check`.

---

## Self-review

- Spec HUD, presets, transport, defaults, README -> Tasks 1-3
- Key clash resolved: presets bare digits, seek Ctrl+digits
- No placeholders
