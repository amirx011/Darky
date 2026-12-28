<p align="center">
  <img src="assets/icon.svg" width="96" height="96" alt="Darky icon" />
</p>

<h1 align="center">Darky</h1>

<p align="center">
  A native, GPU-accelerated terminal emulator for Linux, written in Rust.
</p>

<p align="center">
  <a href="https://amirx011.github.io/Root-Store/#app-darky"><img src="https://amirx011.github.io/Root-Store/badge.svg" alt="Download on Root Store" /></a>
</p>

<p align="center">
  <img src="https://img.shields.io/github/actions/workflow/status/amirx011/Darky/tests.yml?branch=main&label=tests" alt="Tests" />
  <img src="https://img.shields.io/github/v/release/amirx011/Darky" alt="Release" />
  <img src="https://img.shields.io/badge/platform-Linux-2e6bd6" alt="Platform: Linux" />
  <img src="https://img.shields.io/badge/license-GPL--3.0--or--later-8cd2a0" alt="License: GPL-3.0-or-later" />
</p>

<p align="center">
  <a href="#features">Features</a> · <a href="#install">Install</a> · <a href="#quick-start">Quick Start</a> · <a href="#controls">Controls</a> · <a href="#configuration">Configuration</a> · <a href="#security--privacy">Security</a> · <a href="#build-from-source">Build</a> · <a href="#architecture">Architecture</a> · <a href="#license">License</a>
</p>

## Features

- **Rendering:** `wgpu`/`glyphon` and `winit` draw shaped text on the GPU with
  pixel-snapped glyphs, IME, fallback fonts (Persian, CJK, emoji, Nerd Icons),
  glass/matte/solid surfaces, rounded corners, adaptive scrolling and a draggable
  scrollbar.
- **Terminal and workflow:** full VT emulator with wide/combining/bidi text, alt
  screen, scrollback, margins, SGR, mouse, CSI u, APC G inline graphics, OSC
  queries and prompt marks. Split-tree tabs group independent terminals/PTYs with
  `Aa`/`.*` scrollback search, a 23-action localized palette, rebindable
  shortcuts, Ctrl+click links, dropped-path quoting and font zoom.
- **Themes and language:** 12 themes in 6 families with Dark/Light/Follow-system
  modes, English LTR or Persian RTL on `fa*` locales, and Darky-managed Fastfetch
  and Starship configs.

## Install

Prebuilt `x86_64`/`aarch64` packages with `SHA256SUMS` are on
[GitHub Releases](https://github.com/amirx011/Darky/releases): `.deb`, `.rpm`,
Arch `.pkg.tar.zst`, Alpine `.apk`, Void `.xbps`, Gentoo `.gpkg.tar`, Solus
`.eopkg`, Nix `.nar`, AppImage and tarball.

Or install per-user from source (no root):

```bash
git clone https://github.com/amirx011/Darky.git
cd Darky
bash scripts/install.sh
```

Installs `~/.local/bin/darky`, a launcher and icons; `--no-build` reuses
`target/release/darky`, and `--uninstall` removes the app while keeping
`~/.config/darky`. Needs Wayland/X11, Vulkan or OpenGL/EGL (llvmpipe works) and a
mono font.

## Quick Start

1. Launch `darky`; it starts `$SHELL` and creates `~/.config/darky/darky.conf`.
   Settings write `config.json` and sync the flat file, which edits live.
2. `Ctrl+,` opens Settings for colour, mode, surface, font, cursor and shell;
   missing bash/zsh/fish shells ask before installing.
3. Use the shortcuts below; `Ctrl+Shift+P` opens the command palette.

## Controls

| Shortcut | Action |
| --- | --- |
| `Ctrl+Shift+T` / `Ctrl+Shift+W` | New tab / close tab or pane |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab group |
| `Ctrl+Shift+D` / `Ctrl+Shift+E` | Split pane right / down |
| `Ctrl+Alt+Arrow` | Move focus between panes |
| `Ctrl+Shift+F` / `Ctrl+Shift+P` | Search scrollback / command palette |
| `Ctrl+Shift+C` / `Ctrl+Shift+V` | Copy / paste |
| `Ctrl+Shift+K` | Clear scrollback |
| `Ctrl+Shift+Up` / `Ctrl+Shift+Down` | Previous / next prompt mark |
| `Shift+PageUp` / `Shift+PageDown` | Scroll one page up / down |
| `Ctrl+=`, `Ctrl+-`, `Ctrl+0` | Font zoom in, out, reset |
| `Ctrl+,` | Settings |

## Configuration

Config lives under `~/.config/darky` (`$XDG_CONFIG_HOME`): `config.json` and a
commented flat `option value` file, `darky.conf`, that overrides it. Both
live-reload; saves are atomic and preserve unknown JSON keys. Override paths with
`DARKY_CONFIG` (legacy `DARKY_TERMINAL_CONFIG`) and `DARKY_CONF`;
`~/.config/darky-terminal/config.json` is a migration fallback. Defaults are
documented in `darky.conf`.

| Group | Options |
| --- | --- |
| Appearance | `theme` (`blue`, `orange`, `purple`, `green`, `teal`, `rose`, or legacy `*-light`), `mode` (`dark`, `light`, `system`), `preset` (`glass`, `matte`, `solid`, `custom`), `opacity` (`0.60`–`1.00`) |
| Typography | `font_family` (`monospace`, `JetBrainsMono Nerd Font`, `JetBrains Mono`), `font_size` (`10`–`22`), `line_height` (`1.0`–`1.6`), `padding` (`0`–`28`) |
| Behaviour | `cursor_style` (`block`, `bar`, `underline`), `cursor_blink`, `close_on_exit`, `confirm_paste`, `allow_osc52` (`yes` / `no`); `shell` (path or empty for `$SHELL`); `starship_theme` (`darky-blue` … `darky-rose-light`) |
| Keybindings | `keybinding <action> <shortcut>`; actions: `copy`, `paste`, `new_tab`, `close_tab`, `search`, `palette`, `split_right`, `split_down`, `settings`, `clear_scrollback`, `zoom_in`, `zoom_out`, `zoom_reset`, `focus_left`, `focus_right`, `focus_up`, `focus_down`, `prompt_prev`, `prompt_next` |

## Security & Privacy

- No telemetry or background network calls; network installs start only from
  explicit Settings actions, and missing shells ask before invoking apt, dnf,
  pacman or zypper.
- OSC 52 clipboard writes are opt-in (`allow_osc52`, default `no`).
- Pastes normalize line endings and strip control characters; multi-line or
  dangerous commands ask first when `confirm_paste` is on and bracketed paste is
  off.
- Atomic config saves preserve unknown JSON keys and keep a one-time
  `config.json.darky-backup`.
- Ctrl+click opens only `http`, `https` and `mailto` URLs via `xdg-open`.

## Build from Source

Requires Rust 1.90+, a C linker, and Linux dev libraries for Wayland/X11,
xkbcommon, Vulkan/OpenGL and fontconfig/freetype (`scripts/install.sh --help` lists
per-distro packages).

```bash
cargo build --release --locked -p darky
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo build --release --locked -p darky-legacy
bash tests/run.sh
```

Build local packages with `bash packaging/build-packages.sh --arch x86_64` (filter
formats with `--only deb,rpm`).

## Architecture

Five crates: `darky-app` (UI, panes, overlays), `darky-term` (VT emulator),
`darky-render` (wgpu/glyphon renderer/themes), `darky-core` (PTY/config) and
`darky-legacy` (theme installer). Deeper docs: [`DESIGN.md`](DESIGN.md),
[`docs/DARKY-SKILL.md`](docs/DARKY-SKILL.md), [`RELEASE_NOTES.md`](RELEASE_NOTES.md).

### Legacy Theme Stack

`crates/darky-legacy` and `legacy/` configure other terminals, Starship and an
opt-in Fastfetch startup banner (the app has none). Run
`cargo run --manifest-path crates/darky-legacy/Cargo.toml -- install`; interactive
installs prompt for colour/surface/banner, while scripted ones accept `--theme`,
`--preset` and `--startup-banner`/`--no-startup-banner`. See
[`legacy/README.md`](legacy/README.md) for `darky-theme`, desktop sync and uninstall.

## License

Licensed [GPL-3.0-or-later](LICENSE) © 2026 amirx011. Dependencies stay permissive
(MIT, Apache-2.0, BSD, ISC, Zlib, BSL-1.0, Unicode); see [`deny.toml`](deny.toml).
