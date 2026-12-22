<p align="center">
  <img src="assets/icon.svg" width="96" height="96" alt="Darky icon" />
</p>

<h1 align="center">Darky</h1>

<p align="center">
  A native, GPU-accelerated terminal emulator for Linux, written in Rust.<br/>
  Fast, focused and themeable — no browser engine, WebKit, Electron or Node.js.
</p>

<p align="center">
  <a href="https://github.com/amirx011/Darky/actions/workflows/tests.yml"><img alt="Tests" src="https://github.com/amirx011/Darky/actions/workflows/tests.yml/badge.svg" /></a>
  <a href="https://github.com/amirx011/Darky/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/amirx011/Darky" /></a>
  <img alt="Platform: Linux" src="https://img.shields.io/badge/platform-Linux-2e6bd6" />
  <img alt="Rust 1.90+" src="https://img.shields.io/badge/rust-1.90%2B-dea584" />
  <img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-8cd2a0" />
</p>

![Darky terminal window](docs/screenshots/main.png)

## About

Darky is a standalone terminal emulator organised as a small Cargo workspace.
Terminal text is shaped and drawn directly on the GPU with `wgpu`,
`glyphon`/`cosmic-text` and `winit`. It ships with tabs and split panes, a full
VT emulator, a configurable native UI, English/Persian localisation with RTL
support, and twelve colour themes across six families with dark, light and
follow-system modes.

Darky is an independent, original implementation: it does not copy code from
other terminals or open-source projects. Read
[`docs/DARKY-SKILL.md`](docs/DARKY-SKILL.md) for the engineering contract and
[`DESIGN.md`](DESIGN.md) for renderer decisions.

## Features

- **Native rendering:** offscreen sRGB GPU target, pixel-snapped text, IME
  support, glass/matte/solid surfaces, rounded translucent windows, adaptive
  scroll speed and a draggable scrollbar.
- **Terminal protocols:** UTF-8 and wide cells, combining marks, bidi runs,
  alt screen, scrollback, scroll regions, DECSLRM, DECSCUSR, DECALN, full SGR,
  OSC 0/2/4/7/8/10/11/12/52/133, DA/DSR/DECRQM, XTGETTCAP, mouse reporting,
  extended keyboard protocol (CSI u) and inline graphics (APC G).
- **Workflow:** tabs that follow the shell's working directory, split panes,
  scrollback search, command palette, clickable links, drag-and-drop paths,
  configurable keybindings, dynamic font zoom, unsafe-paste guard and opt-in
  OSC 52 clipboard writes.
- **Appearance and language:** Light/Dark/Follow-system appearance, six colour
  families (Blue, Orange, Purple, Green, Teal, Rose), theme-aware window
  controls, English LTR by default and Persian RTL on `fa*` locales.
- **Shell integration:** shell selector with optional bash/zsh/fish setup and
  Starship palette support in the app; the legacy installer handles the wider
  desktop theme stack.
- **Packaging:** `x86_64` and `aarch64` builds for Debian `.deb`,
  Fedora/RHEL/openSUSE `.rpm`, Arch `.pkg.tar.zst`, Alpine `.apk`, Void `.xbps`,
  Gentoo `.gpkg.tar`, Solus `.eopkg`, Nix `.nar`, AppImage and portable tarball.

## Build and install

Requires Rust 1.90+ and Linux development libraries for Wayland/X11, xkbcommon,
Vulkan/OpenGL and fontconfig/freetype. Run `bash scripts/install.sh --help` for
the exact package list per distro.

```bash
git clone https://github.com/amirx011/Darky.git
cd Darky
cargo build --release --locked -p darky
./target/release/darky
```

Per-user install (no root) and removal:

```bash
bash scripts/install.sh                # build if needed, install to ~/.local
bash scripts/install.sh --no-build     # install existing target/release/darky
bash scripts/install.sh --uninstall    # remove app, launcher and icons
```

Prebuilt packages are published on
[GitHub Releases](https://github.com/amirx011/Darky/releases). Build local
packages with `bash packaging/build-packages.sh --arch x86_64`.

## Configuration

Settings live in `~/.config/darky/config.json` and the human-editable flat
`option value` file `~/.config/darky/darky.conf`. The flat file is applied on
top of the JSON, live-reloaded while running, written atomically and preserves
unknown keys. Override paths with `DARKY_CONFIG` or `DARKY_CONF`; the legacy
`~/.config/darky-terminal/config.json` is read as a migration fallback.

```conf
# Darky configuration (option value format)
theme blue
mode system
preset matte
opacity 0.88
font_family monospace
font_size 13
cursor_style block
cursor_blink yes
allow_osc52 no
keybinding copy Ctrl+Shift+C
```

Options cover appearance (`theme`, `mode`, `preset`, `opacity`), typography and
surface (`font_family`, `font_size`, `line_height`, `padding`), cursor
(`cursor_style`, `cursor_blink`), shell and behaviour (`shell`,
`starship_theme`, `close_on_exit`, `confirm_paste`,
`allow_osc52`) and per-action `keybinding <action> <shortcut>` overrides.

### Default shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+Shift+T` / `Ctrl+Shift+W` | New tab / close tab or pane |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab group |
| `Ctrl+Shift+D` / `Ctrl+Shift+E` | Split pane right / down |
| `Ctrl+Alt+Arrow` | Move focus between panes |
| `Ctrl+Shift+F` / `Ctrl+Shift+P` | Scrollback search / command palette |
| `Ctrl+Shift+C` / `Ctrl+Shift+V` | Copy / paste |
| `Ctrl+Shift+K` | Clear scrollback |
| `Ctrl+Shift+Up` / `Ctrl+Shift+Down` | Jump to previous / next prompt mark |
| `Shift+PageUp` / `Shift+PageDown` | Scroll one page up / down |
| `Ctrl+=`, `Ctrl+-`, `Ctrl+0` | Font zoom in, out, reset |
| `Ctrl+,` | Settings |

## Workspace and development

| Path | Contents |
| --- | --- |
| `crates/darky-app` | winit event loop, tabs/split panes, UI, overlays, input encoding |
| `crates/darky-term` | transport-agnostic VT emulator: bytes to styled cell grid |
| `crates/darky-render` | wgpu/glyphon renderer, scene, shaders and theme presets |
| `crates/darky-core` | PTY sessions and config I/O (`config.json` + `darky.conf`) |
| `crates/darky-legacy` | original theme/shell installer and `darky-theme` switcher |
| `assets/`, `legacy/` | icons, presets and legacy theme assets |
| `packaging/`, `tests/`, `scripts/` | package writers, headless tests and installers |

Verify changes with:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo build --release --locked -p darky-legacy
bash tests/run.sh
```

## Legacy theme installer

`crates/darky-legacy` and `legacy/` provide the original shell/theme stack for
remaining supported terminals, plus Starship and Fastfetch setup:

```bash
cargo run --manifest-path crates/darky-legacy/Cargo.toml -- install
```

The installer asks for a colour family (`blue`, `orange`, `purple`, `green`,
`teal`, `rose` or a `-light` variant), a surface preset and whether to enable
the opt-in Fastfetch startup banner; for scripted installs pass `--theme
<name>`, `--preset matte|glass|solid` and `--startup-banner` explicitly. The
terminal app itself has no built-in startup banner.
The installer and desktop light/dark sync are desktop-neutral (KDE, GNOME,
XFCE and generic sessions).
See [`legacy/README.md`](legacy/README.md) for install, retheme and uninstall
details.

## Documentation and licence

- [`DESIGN.md`](DESIGN.md) — renderer, scene and coordinate decisions
- [`docs/DARKY-SKILL.md`](docs/DARKY-SKILL.md) — architecture map, invariants and review checklist
- [`RELEASE_NOTES.md`](RELEASE_NOTES.md) — highlights for the current release
- [`LICENSE`](LICENSE) — GNU General Public License v3.0 or later

Licensed under GNU General Public License v3.0 or later © 2026 amirx011.
Third-party dependencies remain under their respective permissive licences;
see `deny.toml` and `LICENSE`.
