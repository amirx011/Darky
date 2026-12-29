---
name: darky-engineering
description: >
  Engineering contract, architecture map, security rules and verification checklist for Darky.
metadata:
  project: Darky
  version: 0.5.1
  updated: 2026-12-29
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

## Security and supply chain
- `#![forbid(unsafe_code)]` applies to `darky-term`, `darky-render`, `darky-app` and `darky-legacy`. First-party `unsafe` is confined to the validated `libc::kill` calls in `crates/darky-core/src/pty.rs`; do not add another site without a safety comment, review and tests.
- Terminal parsing bounds OSC/DCS/APC payloads, response buffers stay atomic, and inline-graphics chunks/placements/images are clamped. Keep the deterministic in-suite fuzz/property suites green and the four `fuzz/` targets (`term_parser`, `config_parsers`, `png_and_graphics`, `uri_and_osc7`) compiling.
- Opens only `http`, `https` and `mailto` URLs; `file:` URLs are handled only as explicit DND/OSC file paths and auto-URL highlighting ignores `file:`. Search/palette input is capped (`512`/`256` chars) and regex search is capped by size (`256 KiB`) and result count (`500`); clearing scrollback invalidates cached search matches.
- OSCs strip control characters and bound titles (`256` chars) and live hyperlinks (`4096`). Config rejects control characters in `shell`, `fontFamily` and keybindings, treats `#` as a comment only at line start or after whitespace, and theme/subdirectory path segments must not escape their root; CSS colour parsing requires a property boundary.
- PTY writes are nonblocking and bounded (`8 MiB` pending bytes); PTY close reaps the child without zombies, and ignores invalid PIDs. The app wakes the UI before waiting on PTY backpressure and aborts the wait on shutdown.
- Legacy downloaders pin release URLs and SHA-256 checksums, stage archives in private directories, validate archive contents and match watcher processes by exact arguments. Never run installer/uninstaller checks against a real `$HOME`.
- CI gates formatting, Clippy, workspace tests, headless shell/packaging tests, Python/shell syntax, `cargo audit`, `cargo deny`, CodeQL, Scorecard and dependency review. Actions are pinned to full commit SHAs. Dependabot opens grouped weekly Actions updates and monthly Cargo (workspace and fuzz) minor/patch updates with one open PR per ecosystem entry. Releases are gated by CI, verify ELF hardening (PIE, non-exec stack, RELRO, no RPATH/RUNPATH, stripped), and generate deterministic CycloneDX SBOMs and provenance attestations.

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

## Renderer and UI invariants
- `sdf_round_box` is negative inside the quad (watch `mix` order in `QUAD_WGSL`); keep `Globals` identical across shaders and support both `PreMultiplied` and `PostMultiplied` alpha.
- Sync `theme` and `mode` across `darky-render`, `darky-app` and `darky-legacy` (`config.json` and `darky.conf`).
- Keep modals/palettes/tooltips above `ui_texts` and suppress background hover while a modal is open.
- Keep `physical_base_char` fallback for `Ctrl`/`Alt` on non-Latin layouts; merge only short same-style RTL spaces (never tabular gaps); keep background appearance polls lazy when `mode != "system"`; never pad trimmed scrollback lines on resize.
- Assert actual behaviour, geometry or math (headless layout, `naga`, unit tests) rather than source-string matching in new tests.

## Regression-sensitive edge cases
- Escape replies are emitted atomically: never write partial response bytes when the response buffer lacks capacity.
- Rejected or aborted inline-graphics chunks clear pending chunk state before replying.
- Wide-cell overwrite cleanup uses full-row bounds even at DECSLRM margins, leaving no orphan heads/spacers.
- Alt-screen placements scroll/shift and become hidden when scrolled off; resize adjusts primary `saved_cursor` with scrollback movement; `ECH` clamps to the active margins; `ED 3` rebases and prunes anchors.
- PTY readers wake the UI before handling backpressure and exit on shutdown; surface setup handles empty format/present-mode lists without indexing.
- DECALN (`ESC # 8`) fills the active screen with `E` and resets margins/origin mode; oversized IL/DL clear the region instead of underflowing.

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
| Headless tests | `tests/`, `docs/skills/engineering/SKILL.md` (this contract) |
