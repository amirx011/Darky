<p align="center">
  <img src="assets/icon.svg" width="96" height="96" alt="Darky icon" />
</p>

<h1 align="center">Darky</h1>

<p align="center">
  A native, GPU-accelerated terminal emulator for Linux written in Rust.<br/>
  Fast, focused and themeable — no browser engine, WebKit, Electron or Node.js.
</p>

<p align="center">
  <a href="https://github.com/amirx011/Darky/actions/workflows/tests.yml"><img alt="Tests" src="https://github.com/amirx011/Darky/actions/workflows/tests.yml/badge.svg" /></a>
  <a href="https://github.com/amirx011/Darky/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/amirx011/Darky" /></a>
  <img alt="Platform" src="https://img.shields.io/badge/platform-Linux-2e6bd6" />
  <img alt="License" src="https://img.shields.io/badge/license-MIT-8cd2a0" />
</p>

![Darky terminal window](docs/screenshots/main.png)

## About
Darky is a standalone terminal emulator built as a small Cargo workspace. Terminal text is shaped and drawn directly on the GPU with `wgpu`, `glyphon`/`cosmic-text` and `winit`. It includes tabs with split panes, a full VT emulator, a configurable native UI, English/Persian localization with RTL support, and twelve colour themes across six families and dark/light modes.

Darky is an independent, original implementation: it does not copy code from other terminals or open-source projects. See [`docs/DARKY-SKILL.md`](docs/DARKY-SKILL.md) for the engineering contract and [`DESIGN.md`](DESIGN.md) for renderer decisions.

## Features
- **Native rendering:** offscreen sRGB GPU target, pixel-snapped text, IME support, glass/matte/solid surfaces and rounded translucent windows.
- **Terminal protocols:** UTF-8/wide cells, alt screen, scrollback, scroll regions, full SGR, OSC 0/2/4/7/8/10/11/12/52/133, DA/DSR/DECRQM, DECSCUSR, DECSLRM, XTGETTCAP, mouse reporting, extended keyboard protocol (CSI u) and inline graphics protocol (APC G).
- **Workflow:** tabs follow the shell's working directory, split panes, scrollback search, command palette, clickable links, drag-and-drop paths, configurable keybindings, dynamic font zoom, unsafe-paste guard and opt-in OSC 52.
- **Appearance:** Light/Dark/Follow-system appearance, six colour families (Blue, Orange, Purple, Green, Teal, Rose), theme-aware window controls, English LTR default and Persian RTL on `fa*` locales.
- **Packaging:** `x86_64` and `aarch64` packages for Debian, RPM, Arch, Alpine, Void, Gentoo, Solus, Nix, AppImage and portable tarball.
- **Legacy installer:** `crates/darky-legacy` and `legacy/` provide the original shell/theme stack for the remaining supported terminals. The pre-rewrite desktop edition is archived at [amirx011/Darky-legacy](https://github.com/amirx011/Darky-legacy).

## Build and install
```bash
cargo build --release --locked -p darky
./target/release/darky
bash scripts/install.sh                  # per-user install, no root
```
Requires Rust 1.90+ and Linux development libraries for Wayland/X11, xkbcommon, Vulkan/OpenGL and fontconfig/freetype. Prebuilt artifacts are on [GitHub Releases](https://github.com/amirx011/Darky/releases); build every package with `bash packaging/build-packages.sh`. Legacy theme installer: `cargo run --manifest-path crates/darky-legacy/Cargo.toml -- install --theme purple --preset glass`.

## Configuration and shortcuts
Settings live in `~/.config/darky/config.json` and the human-editable flat `option value` file `~/.config/darky/darky.conf` (live-reloaded, atomic writes, unknown keys preserved). Override paths with `DARKY_CONFIG` or `DARKY_CONF`; the legacy `~/.config/darky-terminal/config.json` is read as a migration fallback.

```conf
# Darky configuration (option value format)
theme blue
mode system
preset matte
opacity 0.88
font_family monospace
font_size 13
allow_osc52 no
keybinding copy Ctrl+Shift+C
```

| Shortcut | Action |
| --- | --- |
| `Ctrl+Shift+T` / `Ctrl+Shift+W` | New tab / close tab or pane |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+Shift+D` / `Ctrl+Shift+E` | Split pane right / down |
| `Ctrl+Alt+Arrow` | Move focus between panes |
| `Ctrl+Shift+F` / `Ctrl+Shift+P` | Scrollback search / command palette |
| `Ctrl+=`, `Ctrl+-`, `Ctrl+0` | Font zoom in, out, reset |
| `Ctrl+,` | Settings |

## Workspace and development
`crates/darky-app` (winit UI and input), `darky-term` (VT emulator), `darky-render` (wgpu/glyphon renderer and themes), `darky-core` (PTY and config), `darky-legacy` (theme installer). Assets live in `assets/` and `legacy/`; packaging definitions and tests are in `packaging/` and `tests/`.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
bash tests/run.sh
```

Licensed under MIT © 2026 amirx011. Third-party dependencies remain under their respective permissive licences; see [`LICENSE`](LICENSE).
