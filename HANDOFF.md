# Handoff: asciivid wrap-up status

All remaining items from this handoff are done as of the wrap-up commit on
`main`. Spec: `docs/superpowers/specs/2026-12-06-asciivid-design.md`.
Plan: `docs/superpowers/plans/2026-12-06-asciivid.md` (tasks 1-7).

## Done

- Golden tests in `tests/golden.rs` + fixtures under `tests/golden/`
  (`UPDATE_GOLDEN=1` rewrites). Includes an ffmpeg end-to-end export golden.
- Bench binary `asciivid-bench` (`src/bin/bench.rs`) with real numbers in README.
- CI: `.github/workflows/ci.yml` (ubuntu + macos; ubuntu release bench).
- Demo GIF: `docs/demo.gif` (generated mandelbrot via our exporter).
- README with install, usage, flags, keys, config, layout, license.

## Hard rules (still in force)

- Never use the em dash character anywhere. Use a plain `-`.
- README: no emojis, no marketing language, and only benchmark numbers from
  real runs. Never invent numbers.
- Commits: no co-author / agent attribution lines.
- Do not create the GitHub repo or push without asking the owner.
- Personal videos may be used only for local playback checks. Never commit them
  or use them in the README, demo or bench.

## Owner next step

Ask before creating the GitHub repo and pushing.
