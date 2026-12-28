# Agent & contributor guide

Darky is a standalone Linux terminal emulator written in Rust. Before making
changes, read [`README.md`](README.md) in full (for project overview, build,
and test/verification commands), and consult [`docs/DARKY-SKILL.md`](docs/DARKY-SKILL.md)
and [`DESIGN.md`](DESIGN.md) for deeper architecture and release details.

For upstream PRs, keep implementations clean-room (public specs & original
design only), avoid browser/Node stacks (Tauri, WebKit, xterm.js), preserve
the UI/config and VT contracts, and never run the legacy installer against a
real `$HOME`. Forks are free to experiment under the project license.

## Key invariants

* **Shaders (`darky-render`):** `sdf_round_box` is negative inside the quad
  (watch `mix` order in `QUAD_WGSL`), keep `Globals` identical across shaders,
  and support both `PreMultiplied` and `PostMultiplied` alpha.
* **Config & UI:** Sync `theme` and `mode` across `darky-render`, `darky-app`,
  and `darky-legacy` (`config.json` & `darky.conf`). Keep modals/palettes/tooltips
  above `ui_texts` and suppress background hover while a modal is open.
* **Input, RTL & Perf:** Keep `physical_base_char` fallback for `Ctrl`/`Alt` on
  non-Latin layouts, merge only short same-style RTL spaces (never tabular gaps),
  keep background polls (`appearance.rs`) lazy, and never pad trimmed scrollback
  lines on `resize`.
* **Tests:** Assert actual behaviour, geometry, or math (headless layout, `naga`,
  unit tests) rather than source-string matching.

## Map & PR summary

* **Map:** `darky-app` (winit UI/input), `darky-term` (VT), `darky-render`
  (wgpu/glyphon/themes), `darky-core` (PTY/config), `darky-legacy` (installer),
  `packaging/`, `tests/`.
* **Summary:** Note modified files, verification results (including skipped
  checks), new regression tests, and any manual GPU/Wayland/X11 checks needed.