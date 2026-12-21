---
name: darky-terminal-engineering
description: >
  Engineering contract, architecture map and verification checklist for Darky.
metadata:
  project: Darky
  version: 0.4.0
  updated: 2026-12-21
---

# Darky engineering skill

## Purpose
Darky is a standalone, native Linux terminal emulator in Rust: `winit` UI, `wgpu`/`glyphon` GPU rendering, a transport-agnostic VT emulator, PTY/config crates and a separate legacy theme installer. Keep the project independent, original and reproducible.

## Non-negotiable rules
- **Stay independent and clean-room.** Darky must remain an original, standalone implementation. Never copy code from any other terminal or open-source project, even permissively licensed ones; study only public specifications, papers and high-level architecture. Every implementation must be our own design and code.
- **No browser engine.** Never take code from Servo/WebRender, Blitz, Chromium or Firefox. Do not add Tauri/WebKit/xterm.js/Node tooling.
- **Licences:** Darky is GPL-3.0-or-later; dependencies must stay permissive only (MIT/Apache-2.0/BSD/ISC/Zlib/BSL-1.0/Unicode); `deny.toml` and `cargo deny` are authoritative.
- **UI contract:** English LTR by default; RTL only for `fa*` locales. Window 980×620, minimum 640×400. Tab title = CWD basename, tooltip = full path. Keep themes, fonts, cursor shape and config compatibility intact.
- **Appearance and colour are separate:** `theme` is one of `blue`, `orange`, `purple`, `green`, `teal`, `rose`; `mode` is `dark`, `light` or `system`. Resolve with `theme::resolve_theme`; migrate legacy `-light` ids on load.
- **Untrusted terminal input:** every new escape sequence needs bounds and a regression/fuzz test. Clamp lengths, memory and coordinates.
- **Paste/config safety:** normalize pastes and block control-character escapes; write config atomically and preserve unknown keys. `allowOsc52` is opt-in.
- **Tests never touch a real `$HOME`:** use throwaway homes and fake binaries.
- **Release discipline:** versions change only through `scripts/bump-version.sh`; keep manifests, lockfile and packaging metadata in sync. Releases run only on `v*` tags or `workflow_dispatch`; never overwrite an existing release.

## Architecture and data flow
```text
input (keyboard/IME/mouse/DnD) -> darky-app -> darky-core::pty -> shell
darky-term::Terminal::feed(bytes) -> grid/scrollback/marks/inline graphics
darky-app::draw -> Scene -> darky-render::Renderer -> offscreen target -> window
```
- `darky-term`: `Terminal::feed(&[u8])` is the only input; side channels are `take_responses()`/`take_clipboard_requests()`. Primary/alt screens, scrollback only on primary; wide cells use a spacer; combining marks live in `cell.extra`. Key state: `scroll_offset`, `scrolled_lines`, `prompt_markers`, `shell_marks`, `graphics.placements/images`, `key_stack`, `slrm_enabled/left_margin/right_margin`.
- `darky-render`: `Scene` layers quads/images/text. Pass 1 (`Clear`): quads, below-text images, terminal text, regular images. Pass 2 (`Load`): UI quads/text, overlay quads/text (dropdowns, modals, window outline). Composite with opacity and rounded corners. Use separate glyphon renderers for terminal/UI/overlay; persistent `GrowBuffer`; shape cache keyed by content/style/font.
- `darky-app`: tabs are pane groups with split trees; each pane has its own PTY. Input order: shell-install modal → open menus → paste modal → palette → search → shortcuts → terminal encoding. Selection and search use absolute rows (`scrolled_lines`), not viewport rows.
- `darky-core`: PTY spawn/read/write/resize, `SIGHUP` to process group and reaper, `/proc/<pid>/cwd` tracking; `config.json` + flat `darky.conf`, atomic I/O, `DARKY_CONFIG`/`DARKY_CONF`, legacy migration fallback.
- `darky-legacy`: original theme/profile installer, independent of the UI; covers remaining supported terminals (kitty integration was removed).

## Coordinate model and invariants
`absolute_row(view_row) = scrolled_lines - scroll_offset + view_row`. Anything tied to OSC 133, inline graphics placements, search or selection is stored in absolute rows and rebased/pruned on ED3 or scrollback trim. Resize pullback must adjust markers and placements together. Never store selection relative to the visible window. Config writes stay atomic and `darky.conf` stays in sync.

## Build and verify
```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo build --release --locked -p darky-legacy
bash tests/run.sh
bash -n tests/*.sh
```

## Definition of done
- [ ] Change follows the independence/clean-room rule and uses no copied code.
- [ ] New behaviour fits coordinate/renderer invariants; bug fixes have tests.
- [ ] Format, clippy, workspace tests and `tests/run.sh` pass.
- [ ] Smoke test uses a temporary `XDG_CONFIG_HOME`; no panic or log errors.
- [ ] Edge cases checked: empty input, paths, corrupt config, wide/Unicode text, multiline paste, small resize.
- [ ] Docs (`README.md`, `DESIGN.md`, this file) updated when behaviour changes.
- [ ] Unknown config keys preserved; writes atomic; `darky.conf` stays in sync.

## Quick change map
| Area | Files |
| --- | --- |
| VT/protocols/inline graphics | `crates/darky-term/src/{terminal,parser,grid,inline_graphics}.rs`, `tests/emulator.rs` |
| Scene/GPU/theme | `crates/darky-render/src/{renderer,scene,shaders,theme}.rs`, `assets/presets.json` |
| App UI/input/panes | `crates/darky-app/src/{lib,ui,appearance,icons,integrations}.rs`, `i18n.rs` |
| PTY/config | `crates/darky-core/src/{pty,config}.rs` |
| Legacy installer | `crates/darky-legacy/src/`, `legacy/` |
| Packaging/release | `packaging/`, `scripts/bump-version.sh`, `.github/workflows/` |
| Headless tests | `tests/`, `docs/DARKY-SKILL.md` (this contract) |
