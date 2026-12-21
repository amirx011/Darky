<p align="center">
  <img src="assets/icon.svg" width="132" height="132" alt="Darky icon" />
</p>

<h1 align="center">Darky</h1>

<p align="center">
  A calmer, sharper terminal for Linux — a native Rust GPU
  renderer, a full VT emulator and a focused, themeable interface. No
  browser, no WebKit, no Electron.
</p>

<p align="center">
  <a href="https://github.com/amirx011/Darky/actions/workflows/tests.yml"><img alt="Tests" src="https://github.com/amirx011/Darky/actions/workflows/tests.yml/badge.svg" /></a>
  <a href="https://github.com/amirx011/Darky/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/amirx011/Darky" /></a>
  <img alt="Platform" src="https://img.shields.io/badge/platform-Linux-2e6bd6" />
  <img alt="License" src="https://img.shields.io/badge/license-MIT-8cd2a0" />
</p>

![Darky terminal window](docs/screenshots/main.png)

## What is Darky?

Darky is a standalone native terminal emulator written in Rust. Text is
shaped and drawn directly on the GPU with `wgpu`, `glyphon` (cosmic-text) and
`winit` — there is no Tauri shell, no WebKitGTK, no xterm.js and no Node.js
toolchain. It keeps the Darky colour identity and install-time look presets
from the original Darky theme project, while adding a fast native terminal
window with tabs, English-first localization and a Persian RTL interface.

Darky 0.4 is a packaged native Linux app:

- single small release binary built from one Cargo workspace
- no multi-process browser engine or WebKit runtime
- twelve hand-tuned colour tables (six colour families × dark/light), three
  separate appearance modes (Light, Dark, Follow system), three surface presets,
  translucent rounded window
- tabs titled with the shell's current directory and full-path tooltips
- extended keyboard protocol (CSI u), inline graphics protocol (APC G), full SGR, hyperlinks,
  clipboard, mouse reporting, shell integration markers and scrollback
- multi-architecture Linux packages for `x86_64` and `aarch64`:
  Debian `.deb`, Fedora/RHEL/openSUSE `.rpm`, Arch `.pkg.tar.zst`, Alpine
  APK, Void XBPS, Gentoo GPKG, Solus eopkg, Nix NAR, AppImage and portable
  tarball, published from tags or manual dispatch to GitHub Releases

## Features

### Native GPU rendering

- Custom WGSL renderer using `wgpu` 30 with a `glyphon` text pass
- Crisp hinted text on a pixel-snapped grid with medium-weight (500) glyphs;
  the UI font follows the system sans-serif font (resolved through fontconfig,
  with Inter, Adwaita Sans, Noto Sans, Cantarell and Open Sans fallbacks)
- Offscreen sRGB render target composited to the window with opacity and
  rounded corners; glass, matte and solid surface looks
- Selectable monospace families: system monospace (default, resolved through
  fontconfig), `JetBrainsMono Nerd Font` or `JetBrains Mono`; sizes 10–22 px,
  line height 1.00–1.60 and padding 0–28 px
- Wayland and X11 windowing through `winit`, IME support for Persian and CJK
- Block, bar and underline cursors with optional blinking; DECSCUSR supported

### Terminal emulation (`crates/darky-term`)

- UTF-8 VT parser with wide characters, combining marks and grapheme cells
- Per-cell terminal layout: every non-ASCII glyph is clipped to the cell it owns
  (Persian, CJK, emoji, Nerd Icons) and right-to-left scripts shape as their own
  runs, so fallback fonts never shift the rest of the row
- IME preedit overlay and cursor-area reporting for Persian/CJK input
- Main and alternate screens, scroll regions, origin mode, tab stops,
  insert/delete/erase operations and scrollback with view offsets
- Complete SGR: 16/256/true-colour foreground/background, colon sub-parameters,
  bold, faint, italic, underline styles (single, double, curly, dotted,
  dashed), strikethrough, overline, inverse, hidden, blink, underline colour
- OSC 0/2 titles, OSC 7 working-directory reporting, OSC 8 hyperlinks,
  OSC 52 clipboard write (opt-in via `allowOsc52`), OSC 133 shell integration markers
  (prompt/command/output/finished marks tracked in absolute coordinates),
  OSC 4/10/11/12 colour queries
- Device attributes, DSR/CPR, DECRQM private-mode queries, DECSCUSR,
  `CSI 14t`/`CSI 16t`/`CSI 18t` window-size reports
- extended keyboard protocol (CSI u): flag stack, progressive enhancement, key
  reporting modes and associated text (including `u`-encoded keys)
- inline graphics protocol (APC G): PNG/RGB/RGBA payloads, chunked transfers,
  placements pinned to absolute lines, cursor advance (`C=1`), deletions and
  error replies; images render as GPU quads, including negative-z images
  drawn below text
- `XTGETTCAP` capability replies (`TN`, `RGB`, `TC`, `SYNC`, `SMULX`,
  `SETULC`, `CO`/`COLORS`) and DECSLRM left/right margins (`CSI Pl;Pr s`)
- Mouse reporting: X10, UTF-8, SGR and URXVT encodings; click/drag/wheel
  reporting and motion tracking
- Bracketed paste, focus reporting, cursor visibility and legacy special
  keys (F1–F4, modifier-encoded cursor keys)
- Shell integration aware: `OSC 7` and `OSC 133` update tab CWD/title state

### App interface

- Window opens at 980×620, minimum 640×400, frameless two-row top bar: a
  page-coloured title bar with the bat mark (no wordmark), the active pane's
  working directory, drag and window controls, and a slightly lighter toolbar
  for tabs, new-tab, split buttons and settings
- Tabs show the current directory basename; hovering shows the full path;
  middle-click closes a tab
- Window controls match the active desktop: on KDE they follow the window
  decoration (Aurorae button assets, or the built-in Breeze/Vinyl vector
  chevrons and close X), while GNOME/GTK use the active icon theme with
  inheritance and symbolic fallback, tinted to the current palette; missing
  icons fall back to Breeze-style vector controls with circular hover states,
  chevron minimize/maximize, a diamond restore glyph and Breeze red close
  hover. Drag to move and double-click the title bar to maximize
- Settings panel (`Ctrl+,`) organised into three tabs with a fixed header and
  tab bar — **Appearance** (mode switch, colour-theme dropdown with resolved
  swatches, surface presets, opacity), **Terminal** (typography: font family,
  size, line height and padding; shell selector with a permission prompt and
  package-manager install for missing bash/zsh/fish; Starship theme dropdown;
  Startup banner toggle) and **General** (reset to defaults, link to the
  archived desktop edition) — with card layout, native sliders, elided labels
  and fast wheel scrolling.
- Selection anchored to absolute lines (survives scrolling and new output),
  theme selection colours, double-click word and triple-click line selection,
  shift-click extend, plus copy/paste and a clipboard bridge with Wayland
  data-control and X11 fallback through `arboard`
- Scrollback search overlay (`Ctrl+Shift+F`): highlights every match on the
  GPU quad layer, case-sensitive toggle (`Ctrl+F` or the clickable `Aa`
  button), regex toggle (`Alt+R` or `.*`), match counter, `Enter` /
  `Shift+Enter` to step; `Ctrl+V` pastes into the search or palette field
- Split panes: split buttons sit next to the new-tab button in the toolbar;
  each tab can be split into a nested tree of columns/rows panes, each with
  its own PTY and working directory; click a pane or use `Ctrl+Alt+Arrow` to
  focus, drag the divider to resize, and close a pane with its corner × button
  (or `Ctrl+Shift+W` / the command palette)
- Clickable links: OSC 8 hyperlinks and automatically detected URLs
  (`https://`, `http://`, `file://`, `mailto:`, `www.`) across soft-wrapped
  lines; holding `Ctrl` shows a pointer cursor and `Ctrl+click` opens the URL
  with `xdg-open`
- Command palette (`Ctrl+Shift+P`): filterable list of 23 actions (tabs,
  panes, themes, font zoom, search, select all, settings, prompts, and more)
  with keyboard navigation and localized English/Persian labels
- Dynamic font zoom: `Ctrl+=`, `Ctrl+-`, `Ctrl+0` and `Ctrl+mouse wheel`
  update `fontSize`, recompute the grid and notify the PTY with `TIOCSWINSZ`
- Smart prompt navigation from OSC 133 marks: `Ctrl+Shift+Up/Down` jumps
  between prompts and `Ctrl+Shift+click` selects the output of the command
  under the cursor
- Drag and drop: dropping files or folders (URI list or plain-text paths)
  inserts their shell-quoted paths into the active pane's PTY
- Unsafe-paste guard: when bracketed paste is off, multi-line or sensitive
  pastes (`sudo`, `rm -rf`, `mkfs`, `dd if=`, …) ask for confirmation before
  sending anything; disable with `confirmPaste: false`
- Configurable keybindings: every shortcut in the table below can be remapped
  through the `keybindings` object in `config.json` or `keybinding` lines in
  `darky.conf`
- `closeOnExit` (default `true`) closes a tab/pane when its shell exits and
  quits when the last one is gone; set it to `false` to keep the window open
  on the "process exited" message
- `config.json` and the flat `option value` `darky.conf` are polled for changes
  (edits or `darky-theme`) and applied to every tab, pane and overlay without
  restarting the window
- Startup banner is opt-in: the fastfetch bat banner is no longer run by your
  shell on every open; enable **Startup banner** in Settings (`showBanner` /
  `show_banner`) to print it in each new tab
- English by default, LTR; switches to Persian RTL only when the system locale
  starts with `fa` (`fa`, `fa-IR`, `fa_IR`, …)

## Installation

### Prebuilt packages

Download from [GitHub Releases](https://github.com/amirx011/Darky/releases).
Every architecture (`x86_64`, `aarch64`) is published for every
format, with a unified `SHA256SUMS` asset:

| Distro / format | Architectures | Release artifact |
| --- | --- | --- |
| Debian / Ubuntu | `amd64`, `arm64` | `darky_<version>_<arch>.deb` |
| Fedora / RHEL / openSUSE | `x86_64`, `aarch64` | `darky-<version>-1.<arch>.rpm` |
| Arch Linux | `x86_64`, `aarch64` | `darky-<version>-1-<arch>.pkg.tar.zst` |
| Alpine Linux | `x86_64`, `aarch64` | `darky-<version>-r0.<arch>.apk` |
| Void Linux | `x86_64`, `aarch64` | `darky_<version>_1.<arch>.xbps` |
| Gentoo | `amd64`, `arm64` | `darky-<version>-1-<arch>.gpkg.tar` |
| Solus | `x86_64`, `aarch64` | `darky-<version>-1-1-<arch>.eopkg` |
| Nix / NixOS | `x86_64-linux`, `aarch64-linux` | `darky-<version>-<system>.nar` |
| Any distro | `x86_64`, `aarch64` | `Darky-<version>-<arch>.AppImage` |
| Any distro (portable) | `x86_64`, `aarch64` | `darky-<version>-linux-<arch>.tar.gz` |

The portable tarball contains `darky`, `install.sh`, icons, desktop entry and
docs; run `./install.sh` to install into `~/.local/bin` without root. A local
builder writes the Gentoo GPKG as `darky-<version>-1.gpkg.tar`; release assets
add the architecture (`darky-<version>-1-<arch>.gpkg.tar`) so both
architectures can coexist. Source build files are in `packaging/arch/PKGBUILD`,
`packaging/alpine/APKBUILD`, `packaging/void/template`,
`packaging/gentoo/darky-<version>.ebuild`, `packaging/solus/package.yml` and
`packaging/nix/{package.nix,flake.nix}`.

### Build from source

Darky needs a Rust toolchain (1.90+) and the native Linux development
libraries:

```bash
# Debian / Ubuntu
sudo apt install build-essential pkg-config libwayland-dev \
  libxkbcommon-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev \
  libxcb1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev \
  libfontconfig1-dev libfreetype6-dev

# Fedora / RHEL
sudo dnf install gcc pkgconf-pkg-config wayland-devel libxkbcommon-devel \
  libX11-devel libXcursor-devel libXi-devel libXrandr-devel libxcb-devel \
  vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel fontconfig-devel \
  freetype-devel

# Arch
sudo pacman -S base-devel pkgconf wayland libxkbcommon libx11 libxcursor \
  libxi libxrandr libxcb vulkan-icd-loader mesa fontconfig freetype2

# openSUSE
sudo zypper install gcc pkg-config wayland-devel libxkbcommon-devel \
  libX11-devel libXcursor-devel libXi-devel libXrandr-devel libxcb-devel \
  vulkan-loader-devel Mesa-libEGL-devel Mesa-libGL-devel fontconfig-devel \
  freetype2-devel
```

Then install per-user (no root required):

```bash
bash scripts/install.sh
```

`scripts/install.sh` builds `target/release/darky` with Cargo and installs:

- `~/.local/bin/darky`
- `~/.local/share/applications/darky.desktop`
- `~/.local/share/icons/hicolor/{128x128,512x512}/apps/darky.png`

Useful variants:

```bash
bash scripts/install.sh --no-build   # install an already-built release binary
bash scripts/install.sh --uninstall  # remove the per-user app, keep config
bash scripts/uninstall.sh            # same, standalone
bash scripts/install.sh --help       # native dependency reference
```

For a system-wide build without the installer:

```bash
cargo build --release --locked -p darky
./target/release/darky
```

### Legacy Darky theme installer

The original Darky shell/theme installer has been rewritten in Rust in
`crates/darky-legacy`, while its themes and templates remain under `legacy/`.
It provides the full theme stack (Starship, Fastfetch, Alacritty/WezTerm/
Ghostty/Foot presets, KDE/Hyprland glass and zsh plugins) in addition to the
Darky app, and writes the same `~/.config/darky/config.json` that Darky reads:

```bash
# build + run directly
cargo run --manifest-path crates/darky-legacy/Cargo.toml -- install --theme purple --preset glass
cargo run --manifest-path crates/darky-legacy/Cargo.toml -- install --retheme --theme purple
cargo run --manifest-path crates/darky-legacy/Cargo.toml -- uninstall

# or install the binary on PATH
cargo install --path crates/darky-legacy
darky-legacy install --theme purple --preset glass
darky-legacy uninstall                      # restore previous terminal configuration
```

The legacy theme switcher is installed as `darky-theme` (`darky-theme list`,
`darky-theme theme purple`, `darky-theme theme light`, `darky-theme auto on`),
as a copy of the Rust binary, so the `darky` command always belongs to the
terminal app. Re-running the legacy installer migrates away an old theme
wrapper at `~/.local/bin/darky` without touching the app binary. The
light/dark watcher is also part of the same Rust binary (`darky-theme watch`).

The theme installer is intentionally separate from the app: Darky works on its
own, and the legacy shell scripts no longer exist.

### Darky Legacy (archived desktop edition)

The original standalone desktop edition that preceded this Rust rewrite is
preserved at [`amirx011/Darky-legacy`](https://github.com/amirx011/Darky-legacy).
It is a separate, unmaintained repository with its own installer, prompts,
screenshots and themes; the in-tree `crates/darky-legacy` binary described
above is the Rust port that ships with this workspace. The settings panel
links to the archived repository, and older desktop installations can be
removed with its own `uninstall.sh` before switching to the native app.

## Using Darky

### Tabs and working directories

Every tab title is the name of the directory the shell is currently in. The
app polls `/proc/<pid>/cwd` and also honours `OSC 7` from the shell, so
`cd ..` or `cd /srv/app` updates the title within half a second:

- Tab label: current directory basename (for example `darky`, `/` for root)
- Tab tooltip: absolute working directory path
- New tab: opens in `$HOME` with the same shell
- Middle-click a tab to close it

### Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+Shift+T` | New tab |
| `Ctrl+Shift+W` | Close active tab or pane (quits when the last pane closes) |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+Shift+C` | Copy selection |
| `Ctrl+Shift+V` | Paste (bracketed paste when requested by the app) |
| `Ctrl+Shift+F` | Open/close scrollback search |
| `Ctrl+Shift+P` | Open/close the command palette |
| `Ctrl+Shift+D` / `Ctrl+Shift+E` | Split pane right / down |
| `Ctrl+Shift+K` | Clear scrollback |
| `Ctrl+Alt+Left/Right/Up/Down` | Move focus between split panes |
| `Ctrl+Shift+Up/Down` | Jump to previous / next shell prompt |
| `Ctrl+=`, `Ctrl+-`, `Ctrl+0` | Zoom font in, out, reset |
| `Ctrl+,` | Open/close settings |

All shortcuts except `Ctrl+Tab` and the mouse gestures are configurable; see
`keybindings` under [Configuration](#configuration). While the search bar is
open, `Ctrl+F` or clicking `Aa` toggles case sensitivity, `Alt+R` or clicking
`.*` toggles regex, `Ctrl+V` pastes clipboard text into the field and
`Enter` / `Shift+Enter` cycle matches. In the command palette, type to filter,
use `Up`/`Down` (or `Ctrl+P`/`Ctrl+N`) to select, `Ctrl+V` pastes and `Enter`
runs the selected action.

### Appearance and terminal settings

![Settings panel](docs/screenshots/settings.png)

The panel is split into three tabs under a fixed header (`Settings` + close
button): **Appearance**, **Terminal** and **General**. Only the tab body
scrolls; the header and tab bar stay put.

- **Appearance mode** — three segmented buttons in the Appearance tab:
  Light, Dark and Follow system (the fresh-install default). The mode decides
  brightness only; it is independent of the colour theme. Follow system
  queries the desktop's colour-scheme preference through the XDG portal
  (`org.freedesktop.appearance color-scheme`) with `gsettings`
  (`color-scheme` / `gtk-theme`) and `~/.config/kdeglobals`
  (`[Colors:Window] BackgroundNormal`) fallbacks, and re-checks in a
  background thread so the window follows desktop changes while running.
- **Color theme** — a dropdown of six colour families (Blue, Orange, Purple,
  Green, Teal and Rose). The selected family is resolved to its dark or
  `-light` table for the current mode (12 themes total), and each row
  previews background, accent, secondary and foreground swatches for that
  brightness. Dark themes use a near-black background with a subtle tint of
  the selected colour family; light themes keep their light backgrounds.
- **Surface** — Glass (80% opaque), Matte glass (88%, default), Solid (100%);
  the opacity slider creates a custom look between presets.
- **Typography** (Terminal tab) — a dropdown for system monospace (default,
  resolved from the desktop's monospace font), JetBrainsMono Nerd Font or
  JetBrains Mono, always visible without a collapsible section. Size 10–22 px;
  line height 1.00–1.60; padding 0–28 px.
- **Shell** — System, Bash, Zsh or Fish buttons. Choosing a shell that is not
  installed shows a prompt explaining that it is missing and asks permission
  before installing it through the system package manager
  (`pkexec`/`sudo`); new tabs open with the chosen shell.
- **Starship theme** — a dropdown of the 12 `darky-*` prompt palettes (dark
  and light variants of all six colour families; `darky-blue` is the
  default). Selecting one atomically rewrites the top-level `palette` line in
  `~/.config/starship.toml`, keeping personal prompt customisations and
  creating a one-time backup; it also wires `starship init` into the selected
  shell and the login shell's rc file. If the `starship` binary is missing,
  Darky downloads the pinned official release into `~/.local/bin` in the
  background without asking for root.
- **Darky Legacy on GitHub** — opens
  [`amirx011/Darky-legacy`](https://github.com/amirx011/Darky-legacy), the
  archived standalone desktop edition, in the default browser.
- **Startup banner** — off by default. When enabled, each new tab runs
  `fastfetch --config ~/.config/fastfetch/config-startup.jsonc` to show the
  bat banner; when off (or when that config is missing) nothing is printed.
- **Reset to defaults** — restores the defaults above (including the default
  Starship palette and Startup banner off).

Settings changes are applied live and saved automatically. The panel body
scrolls at 125 px per wheel notch (30% faster, DPI-scaled); on Wayland, mouse
wheels that deliver pixel deltas instead of discrete axis values are converted
back to notch steps so scrolling speed matches X11. Cursor shape, blinking and
close-on-exit remain available as config-file keys.

### Language and direction

Darky detects the locale at startup from `LC_ALL`, `LC_MESSAGES`, `LANG` and
`LANGUAGE`:

| System locale | UI language | Direction |
| --- | --- | --- |
| English or anything non-Persian | English | LTR |
| `fa`, `fa-IR`, `fa_IR`, ... | Persian | RTL |

The default is always English. There is no language switch to accidentally
flip; change your desktop locale to Persian to get Persian UI text and
right-to-left layout. Terminal panes keep LTR layout so shell output is never
reordered.

### Themes reference

The config stores a base colour family in `theme` (`blue`, `orange`,
`purple`, `green`, `teal`, `rose`) and the brightness in `mode` (`dark`,
`light`, `system`). Each family has a dark table and a `-light` table in
`assets/presets.json`; the 12 tables also exist as matching Starship palettes
(`darky-blue` … `darky-rose-light`). Older configs with `theme: "teal-light"`
or `"rose-light"` are migrated to the base colour plus `mode: "light"`.

| ID | Name | Mode | Background | Accent |
| --- | --- | --- | --- | --- |
| `blue` | Darky Blue | Dark | `#090B0F` | `#94B9F8` |
| `orange` | Darky Orange | Dark | `#0E0502` | `#E95420` |
| `purple` | Darky Purple | Dark | `#0B090F` | `#BD93F9` |
| `green` | Darky Green | Dark | `#090D0A` | `#9DD6A4` |
| `teal` | Darky Teal | Dark | `#060D0C` | `#5FE0D0` |
| `rose` | Darky Rose | Dark | `#0F070B` | `#F472B6` |
| `blue-light` | Darky Blue Light | Light | `#F4F7FC` | `#2E6BD6` |
| `orange-light` | Darky Orange Light | Light | `#FDF6F0` | `#C2410C` |
| `purple-light` | Darky Purple Light | Light | `#F8F7FC` | `#6D4AC7` |
| `green-light` | Darky Green Light | Light | `#F4FBF5` | `#2E7D32` |
| `teal-light` | Darky Teal Light | Light | `#F1FBFA` | `#0D9488` |
| `rose-light` | Darky Rose Light | Light | `#FDF3F8` | `#DB2777` |

| Preset | Opacity | Description |
| --- | --- | --- |
| `glass` | 80% | More see-through, subtle matte glass |
| `matte` | 88% (default) | Subtle transparency with a matte feel |
| `solid` | 100% | No transparency |

## Configuration

Darky keeps its settings in two files:

```text
~/.config/darky/config.json   # JSON store used by the app and darky-theme
~/.config/darky/darky.conf    # flat option value, human-editable mirror
```

Both are created on first launch (and `darky.conf` is regenerated if missing).
`darky.conf` uses flat `option value` lines and `#` comments, so it is
easy to edit by hand; when present its options are applied on top of
`config.json`, and the app rewrites it whenever settings change so the two
stay in sync. Darky polls both files for edits and applies them live. Point
Darky at a specific JSON file with `DARKY_CONFIG=/path/to/config.json` (the
companion `darky.conf` lives beside it) or at a specific conf file with
`DARKY_CONF=/path/to/darky.conf`. The legacy location
`~/.config/darky-terminal/config.json` is read as a migration fallback when
the new file does not exist; the pre-0.2 `DARKY_TERMINAL_CONFIG` variable is
still honoured.

Example `darky.conf`:

```conf
# Darky configuration (option value format)
theme blue
mode system            # dark, light or system
preset matte           # glass, matte, solid or custom
opacity 0.88
font_family monospace
font_size 13
line_height 1.2
padding 14
cursor_style block     # block, bar or underline
cursor_blink yes
shell                  # absolute path, or empty for $SHELL
starship_theme darky-blue
close_on_exit yes
show_banner no         # show the fastfetch bat banner in each new tab
confirm_paste yes
allow_osc52 no

keybinding copy Ctrl+Shift+C
keybinding paste Ctrl+Shift+V
keybinding new_tab Ctrl+Shift+T
keybinding close_tab Ctrl+Shift+W
keybinding search Ctrl+Shift+F
keybinding palette Ctrl+Shift+P
keybinding split_right Ctrl+Shift+D
keybinding split_down Ctrl+Shift+E
keybinding settings Ctrl+,
keybinding clear_scrollback Ctrl+Shift+K
keybinding zoom_in Ctrl+=
keybinding zoom_out Ctrl+-
keybinding zoom_reset Ctrl+0
keybinding focus_left Ctrl+Alt+Left
keybinding focus_right Ctrl+Alt+Right
keybinding focus_up Ctrl+Alt+Up
keybinding focus_down Ctrl+Alt+Down
keybinding prompt_prev Ctrl+Shift+Up
keybinding prompt_next Ctrl+Shift+Down
```

Default `config.json`:

```json
{
  "theme": "blue",
  "mode": "system",
  "preset": "matte",
  "opacity": 0.88,
  "fontFamily": "monospace",
  "fontSize": 13,
  "lineHeight": 1.2,
  "padding": 14,
  "cursorStyle": "block",
  "cursorBlink": true,
  "shell": "",
  "starshipTheme": "darky-blue",
  "closeOnExit": true,
  "showBanner": false,
  "confirmPaste": true,
  "allowOsc52": false,
  "keybindings": {
    "copy": "Ctrl+Shift+C",
    "paste": "Ctrl+Shift+V",
    "new_tab": "Ctrl+Shift+T",
    "close_tab": "Ctrl+Shift+W",
    "search": "Ctrl+Shift+F",
    "palette": "Ctrl+Shift+P",
    "split_right": "Ctrl+Shift+D",
    "split_down": "Ctrl+Shift+E",
    "settings": "Ctrl+,",
    "clear_scrollback": "Ctrl+Shift+K",
    "zoom_in": "Ctrl+=",
    "zoom_out": "Ctrl+-",
    "zoom_reset": "Ctrl+0",
    "focus_left": "Ctrl+Alt+Left",
    "focus_right": "Ctrl+Alt+Right",
    "focus_up": "Ctrl+Alt+Up",
    "focus_down": "Ctrl+Alt+Down",
    "prompt_prev": "Ctrl+Shift+Up",
    "prompt_next": "Ctrl+Shift+Down"
  }
}
```

`assets/presets.json` is embedded into the renderer at compile time as the
source of defaults and theme palettes (including the legacy Darky defaults:
Blue theme, Matte surface at 88% opacity, `darky-blue` Starship palette).
`theme` is one of the six base colour families and `mode` is `dark`, `light`
or `system`; a fresh install defaults to Follow system, while an older config
without `mode` keeps its previous brightness (a `-light` theme maps to the
base colour + `light`, a dark theme to `dark`). `preset` is `glass`, `matte`,
`solid` or `custom` (when the opacity slider is between presets). Every key is
optional: `closeOnExit` (default `true`) selects whether a tab/pane closes
when its shell exits (and the app quits with the last tab), `cursorStyle` accepts
`block`, `bar`/`beam` and `underline`, `shell` is the shell path for new tabs
(empty means `$SHELL`), and `starshipTheme` is one of the `darky-*` palettes
written to `~/.config/starship.toml` when changed in settings (along with
Starship shell init for the configured and login shells).
`showBanner` (default `false`, also toggled as **Startup banner** in
Settings) opts in to running the fastfetch bat banner in each new tab; the
shell rc files no longer auto-run fastfetch on open. `confirmPaste` toggles the unsafe-paste
confirmation dialog, and `allowOsc52` (default `false`) opts into applications
writing to the system clipboard through OSC 52. `keybindings` maps action names (the keys shown in the
excerpt above) to shortcuts such as `"Ctrl+Alt+C"`, `"Alt+Shift+Left"` or
`"F2"`; unknown actions and blank shortcuts are ignored. The app and legacy
installer preserve unknown keys and write a one-time `.darky-backup` before
updating an existing file; retired keys from older versions are dropped when
the file is saved.

## Packaging and releases

### Build every package locally

```bash
bash packaging/build-packages.sh                       # host architecture
bash packaging/build-packages.sh --arch aarch64        # x86_64 or aarch64
```

`packaging/build-packages.sh` builds the native release binary with Cargo and
produces the artifacts for the selected architecture in `packaging/out/`:

| Format | Output | Tool |
| --- | --- | --- |
| Debian / Ubuntu | `darky_<version>_<amd64\|arm64>.deb` | `dpkg-deb` |
| Fedora / RHEL / openSUSE | `darky-<version>-1.<x86_64\|aarch64>.rpm` | `rpmbuild` |
| Arch Linux | `darky-<version>-1-<x86_64\|aarch64>.pkg.tar.zst` | `bsdtar` + `.PKGINFO`/`.MTREE` |
| Alpine Linux | `darky-<version>-r0.<x86_64\|aarch64>.apk` | `package-writers.py` |
| Void Linux | `darky_<version>_1.<x86_64\|aarch64>.xbps` | `package-writers.py` |
| Gentoo | `darky-<version>-1.gpkg.tar` | `package-writers.py` |
| Solus | `darky-<version>-1-1-<x86_64\|aarch64>.eopkg` | `package-writers.py` |
| Nix | `darky-<version>-<x86_64-linux\|aarch64-linux>.nar` | `package-writers.py` |
| AppImage | `Darky-<version>-<x86_64\|aarch64>.AppImage` | `appimagetool` 1.9.1 (verified SHA256) |
| Portable tarball | `darky-<version>-linux-<x86_64\|aarch64>.tar.gz` | `tar` |
| Checksums | `SHA256SUMS` | `sha256sum` |

Options and environment variables:

```bash
bash packaging/build-packages.sh --arch aarch64     # default: host uname -m
bash packaging/build-packages.sh --binary ./darky   # reuse a binary (DARKY_BIN)
bash packaging/build-packages.sh --skip-build       # reuse target/release/darky
bash packaging/build-packages.sh --out dist/         # output directory (DARKY_OUT)
bash packaging/build-packages.sh --only deb,rpm      # selected formats
bash packaging/build-packages.sh --only gpkg,nar     # aliases: gpkg=ebuild, nar=nix
bash scripts/bump-version.sh 0.4.0                   # sync all version metadata
```

Architecture aliases are accepted (`x86_64`/`amd64`, `aarch64`/`arm64`).
The format names for `--only` are `deb`, `rpm`, `arch`,
`appimage`, `tarball`, `apk`, `xbps`, `ebuild` (alias `gpkg`), `eopkg` and
`nix` (alias `nar`). The GPKG filename has no architecture component; use a
separate `--out` per architecture when building locally.

The AppImage tool is `appimagetool` 1.9.1, downloaded once for the host
architecture into `<out>/.tools` and verified against a pinned SHA256 when
`APPIMAGETOOL` is not set and no `appimagetool` is on `PATH`. Cross-arch
AppImages use that native host tool with `ARCH` set to the target architecture;
`appimagetool` selects and downloads the matching AppImage runtime, so no qemu
emulation is required. Pin details and hashes are in
[`packaging/appimage/README.md`](packaging/appimage/README.md).

The script refuses to build if version metadata disagrees across the five
crate manifests (`darky-app`, `darky-core`, `darky-term`, `darky-render`,
`darky-legacy`), `Cargo.lock`, `VERSION`, the PKGBUILD and `.SRCINFO`, the
APKBUILD, Void template, Solus `package.yml`, Nix `package.nix`, AppStream
metainfo and the single `packaging/gentoo/darky-<version>.ebuild`.
`scripts/bump-version.sh` updates all of those (renaming the ebuild) and prints
a reminder to refresh the source-archive checksums after the new tag exists.

### Packaging layout

```text
packaging/
├── build-packages.sh             # multi-arch release builder
├── package-writers.py            # pure-Python apk/xbps/eopkg/gpkg/nar writers
├── common/
│   ├── darky.desktop.in          # shared launcher template
│   └── dev.darky.Darky.metainfo.xml
├── debian/                       # copyright + postinst/postrm
├── rpm/darky.spec                # Fedora/openSUSE spec (conditional deps)
├── arch/PKGBUILD, .SRCINFO       # makepkg/AUR source build
├── alpine/APKBUILD               # Alpine source build
├── void/template                 # Void xbps-src template
├── gentoo/darky-0.4.0.ebuild     # Gentoo ebuild
├── solus/package.yml             # Solus ypkg definition
├── nix/{package.nix,flake.nix}   # Nix package and flake
├── portable/install.sh           # standalone tarball installer
├── appimage/README.md            # AppImage tool hashes and notes
└── out/                          # ignored build output
```

### GitHub Actions

- `.github/workflows/tests.yml` — bash syntax and ShellCheck (including the
  Alpine, Void and Gentoo definitions), `py_compile` for the Python writers,
  headless shell/theme suite with `dpkg-dev`/`rpm`/`libarchive-tools`/`zstd`/
  `file` and the cross-architecture builder matrix, workspace Rust tests
  including emulator and renderer crates, native release build, desktop
  terminal matrix and distro containers for Ubuntu, Debian, Fedora, Arch,
  openSUSE, Alpine, Void, Gentoo, Solus and NixOS.
- `.github/workflows/release.yml` — runs only on `v*` tag pushes and manual
  `workflow_dispatch`, never on `main` pushes. It builds `x86_64` and
  `aarch64` in parallel on Ubuntu 24.04 (the glibc baseline) with cross
  Rust targets and GCC cross-linkers (the native `appimagetool` cross-builds
  each AppImage with `ARCH` set), runs workspace tests on `x86_64`, and builds
  all 20 Linux packages. A publish job collects the packages, disambiguates
  the Gentoo GPKG assets, writes a unified `SHA256SUMS` and creates the
  GitHub Release `v<version>` with the GitHub CLI. It refuses to overwrite an
  existing release.

To publish a new version:

```bash
bash scripts/bump-version.sh 0.4.0
git add -A && git commit -m "Release Darky 0.4.0"
git push origin main
git tag v0.4.0 && git push origin v0.4.0
# or run the Release workflow manually for v0.4.0
```

`release.yml` verifies that a pushed tag matches `VERSION`; if the release
already exists it exits with an error instead of modifying it. Pushing to
`main` does not publish a release.

### Platform requirements

- **Debian/Ubuntu package**: `libwayland-client0`, `libwayland-egl1`,
  `libxkbcommon0`, `libxkbcommon-x11-0`, `libxcb1`, `libx11-6`, `libxcursor1`,
  `libxi6`, `libxrandr2`, `libvulkan1`, `libegl1`, `libgl1`, `libfontconfig1`,
  `libfreetype6`; recommends `fonts-jetbrains-mono`, `xdg-utils` and
  `wl-clipboard`.
- **RPM package**: conditional `Requires` for Fedora/RHEL
  (`(wayland or libwayland-client)` so both the old `wayland` package and the
  Fedora 45+ `libwayland-*` split work, `libxkbcommon`, `libxcb`, `libX11`,
  `vulkan-loader`, `mesa-libEGL`, `fontconfig`, `freetype`) and openSUSE
  (`libwayland-client0`,
  `libxkbcommon0`, `libxcb1`, `libX11-6`, `libvulkan1`, `libEGL1`,
  `fontconfig`, `freetype2`), with automatic ELF soname dependencies.
- **Arch package**: depends on `wayland`, `libxkbcommon`, `libxkbcommon-x11`,
  `libxcb`, `libx11`, `libxcursor`, `libxi`, `libxrandr`,
  `vulkan-icd-loader`, `mesa`, `fontconfig`, `freetype2` and
  `hicolor-icon-theme`; source builds need `rust`, `cargo` and `pkgconf`.
- **Alpine package**: depends on the `wayland-libs-client`,
  `wayland-libs-egl`, `libxkbcommon`, `libxkbcommon-x11`, `libxcb`, `libx11`,
  `libxcursor`, `libxi`, `libxrandr`, `vulkan-loader`, `mesa-egl`, `mesa-gl`,
  `fontconfig`, `freetype` and `hicolor-icon-theme` packages.
- **Void package**: depends on `libwayland-client`, `libwayland-egl`,
  `libxkbcommon`, `libxkbcommon-x11`, `libxcb`, `libX11`, `libXcursor`,
  `libXi`, `libXrandr`, `vulkan-loader`, `mesa`, `fontconfig`, `freetype` and
  `hicolor-icon-theme`.
- **Gentoo GPKG**: `KEYWORDS="amd64 arm64"`, `EAPI=8` and the `cargo`
  eclass; RDEPEND covers Wayland, X11/xkbcommon, Vulkan, Mesa, fontconfig,
  freetype and hicolor icons.
- **Solus eopkg**: component `system.utils`; build and runtime dependencies
  mirror the Wayland/Vulkan/font stack above.
- **Nix**: `packaging/nix/package.nix` builds the `darky` Rust workspace
  package; the flake exposes `packages.<system>.darky` for `x86_64-linux`
  and `aarch64-linux`.
- **AppImage**: graphics, windowing and font libraries come from the system;
  the AppImage bundles Darky itself, icons, launcher entry, licence and docs.
  No WebKitGTK or GTK runtime is needed.
- **Portable tarball**: same system libraries; `./install.sh` copies to
  `~/.local` without root.
- **Runtime**: a Vulkan or OpenGL/EGL-capable GPU driver (Mesa llvmpipe works
  for software compositing), Wayland or X11 session, and a monospace font.

## Architecture

```text
.
├── Cargo.toml                  # workspace: resolver 2, release LTO profile
├── Cargo.lock                  # locked dependency graph
├── VERSION                     # 0.4.0 (kept in sync by bump-version.sh)
├── RELEASE_NOTES.md            # current release and migration/rewrite notice
├── assets/
│   ├── icon.svg, mark.svg      # terminal + bat icon sources
│   ├── icons/*.png             # generated PNG sizes (16–512), see gen-icons.py
│   └── presets.json            # themes, look presets, defaults (embedded)
├── crates/
│   ├── darky-app/              # binary `darky`
│   │   ├── src/lib.rs          # winit app loop, tabs, input, PTY glue
│   │   ├── src/main.rs         # thin desktop entry calling lib::run_desktop
│   │   ├── src/ui.rs           # scene builder: topbar, terminal, settings
│   │   ├── src/appearance.rs   # system light/dark detection + watcher
│   │   ├── src/icons.rs        # KDE decoration / icon theme window controls
│   │   └── src/i18n.rs         # EN/FA strings, locale detection, RTL
│   ├── darky-term/             # VT emulator (parser, grid, protocols)
│   │   ├── src/terminal.rs     # CSI/OSC/DCS/APC dispatch, SGR, modes
│   │   ├── src/inline_graphics.rs
│   │   └── tests/emulator.rs   # 59 integration tests
│   ├── darky-render/           # wgpu/glyphon renderer and theme model
│   │   ├── src/renderer.rs     # offscreen target, quad/image/text passes
│   │   ├── src/shaders.rs      # WGSL sources
│   │   └── src/theme.rs        # Config, ThemeDef, presets, JSON clean save
│   ├── darky-core/             # PTY manager, config path/migration/save
│   │   ├── src/pty.rs          # portable-pty spawn/read/write/resize, cwd
│   │   └── src/config.rs       # atomic config I/O and validation
│   └── darky-legacy/           # Rust rewrite of the legacy shell-theme stack
├── legacy/                     # legacy theme assets, templates, colour schemes
├── scripts/
│   ├── install.sh              # cargo build + per-user install
│   ├── uninstall.sh            # remove per-user install
│   ├── gen-icons.py            # rasterize icon.svg into assets/icons/*.png
│   └── bump-version.sh         # sync version metadata
├── packaging/                  # multi-arch deb/rpm/arch/apk/xbps/gpkg/eopkg/nix/appimage/tarball
├── tests/                      # headless Rust + shell packaging tests + validators
├── docs/DARKY-SKILL.md         # architecture, bug catalog, work report
├── docs/qa/                    # VM audit reports, harnesses and evidence
├── docs/screenshots/           # README images
├── .github/workflows/          # tests.yml + release.yml
└── LICENSE                     # MIT
```

### Renderer (`crates/darky-render`)

`Renderer` owns the wgpu device pipeline: a full-size `Rgba8UnormSrgb`
offscreen texture composited to the window surface with opacity and rounded
corner support, plus quad, image and glyphon text passes drawn into the
offscreen target. Quads carry clip rectangles resolved in the shader so
partially visible cards, scrollbar thumbs and tab hit areas never bleed.
Colours are converted from sRGB to linear before writing to the sRGB target.
The theme/config model parses hex colours, embeds `assets/presets.json` and
serialises clean rounded JSON.

### Emulator (`crates/darky-term`)

`Terminal` is transport-agnostic: it consumes bytes and produces a styled cell
grid, cursor state, title/CWD, clipboard and hyperlink events, emulator
responses and extended keyboard/inline graphics state. It implements main/alt screens,
scrollback with viewport scrolling, scroll regions, wide and combining cells,
all SGR variants including dotted/dashed/curly underlines and underline colour,
OSC 0/2/4/7/8/10/11/12/52/133, DA/DSR/DECRQM, private modes, legacy and extended
keyboard encodings, mouse report encodings and inline graphics PNG/RGB payloads
with chunking. `crates/darky-term/tests/emulator.rs` covers these paths.

### App (`crates/darky-app`)

`lib.rs` drives the `winit` event loop: PTY output polling, keyboard and IME
input, mouse selection and reporting, shortcuts, tab management, CWD polling
and clipboard bridge; `main.rs` is the thin desktop entry point.
`appearance.rs` detects the desktop's light/dark preference (XDG portal,
`gsettings`, `kdeglobals`) and polls for changes in a background thread;
`darky-render::theme::{resolve_theme, theme_for_color}` combine the colour
family with the appearance mode. `ui.rs` builds the renderer scene each frame:
custom top bar with system-theme window controls (Breeze-style fallback),
tabs, terminal viewport with selection/cursor/hyperlinks/inline images,
tooltips and the scrollable settings panel. `darky-core::pty` owns PTY spawning, I/O and
`/proc/<pid>/cwd` lookup; `darky-core::config` resolves paths
(`DARKY_CONFIG`, `~/.config/darky`, migration fallback), validates JSON and
saves atomically.

### Legacy theme stack (`crates/darky-legacy`)

The original theme installer, uninstaller, state/backup helpers,
`darky-theme` CLI and light/dark watcher are one Rust binary
(`darky-legacy`) with modules for package-manager detection, terminal writers,
KWin/Hyprland glass, shell migration, Fastfetch/Starship and state restore.
The colour scheme files for the eight Darky themes, Starship, Fastfetch, bat
and terminal templates remain under `legacy/` and are embedded into the
binary. The legacy stack is tested headlessly with throwaway `$HOME`
directories and fake desktop/terminal/package-manager binaries, and shares the
`~/.config/darky/config.json` / `darky.conf` contract with the Darky app. The app's
uninstaller and legacy cleanup both remove `darky` app files and restore the
one-time config backup.

## Development

```bash
# Fast type check of every crate
cargo check --workspace

# All workspace tests: emulator (59), renderer (17), app (52), core (11), legacy (2)
cargo test --workspace --locked

# Run the app in development (debug profile)
cargo run -p darky

# Build the optimized release binary
cargo build --release --locked -p darky

# All headless shell/installer/packaging tests (fake $HOME)
bash tests/run.sh

# Python packaging writers / test validator syntax
python3 -m py_compile packaging/package-writers.py tests/validate_packages.py

# ShellCheck (matches CI)
shellcheck -S warning -x -f gcc \
  scripts/install.sh scripts/uninstall.sh scripts/bump-version.sh \
  packaging/build-packages.sh packaging/portable/install.sh
shellcheck -S error -x -f gcc \
  packaging/debian/postinst packaging/debian/postrm packaging/arch/PKGBUILD \
  packaging/alpine/APKBUILD packaging/void/template packaging/gentoo/*.ebuild \
  tests/*.sh tests/fakebin/*
```

The full v0.2.2 VM audit (1000 tests, reports, harnesses and evidence) is archived
under [`docs/qa/vm-test-campaign/`](docs/qa/vm-test-campaign/README.md).

Tests never touch your real shell configuration: they run against throwaway
`$HOME` directories and fake desktop/terminal/package-manager binaries.
`tests/lib.sh` isolates `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME`
and `XDG_STATE_HOME` inside temporary homes, and all tests invoke the compiled
Rust binaries (`darky-legacy`, `darky`) via hidden `__test` helpers.

## Troubleshooting

- **Window is blank or fails to start on Wayland/X11** — check that your GPU
  or Mesa driver provides Vulkan or OpenGL/EGL and that `wayland`/`libxkbcommon`
  runtime libraries are installed. Force X11 with `env -u WAYLAND_DISPLAY darky` or
  `WGPU_BACKEND=gl` to force the OpenGL backend.
- **Shell is not `$SHELL`** — clear Settings → Terminal → Shell override and
  relaunch; the backend resolves `$SHELL` (or `/bin/bash` as a last resort).
- **A package will not start on an old distro** — the prebuilt artifacts use
  Ubuntu 24.04's glibc baseline; build from source or run the PKGBUILD/spec
  against your distro's toolchain.
- **I want the old shell theme setup** — build `crates/darky-legacy` and run
  `cargo run --manifest-path crates/darky-legacy/Cargo.toml -- install`; the
  Darky app reads the theme and surface preset it writes.

## Credits & License

MIT © 2026 amirx011. See [LICENSE](LICENSE).

Darky builds on [`wgpu`](https://wgpu.rs),
[`winit`](https://github.com/rust-windowing/winit),
[`glyphon`](https://github.com/grovesNL/glyphon)/`cosmic-text`,
[`portable-pty`](https://crates.io/crates/portable-pty),
[`arboard`](https://crates.io/crates/arboard), the `png` crate and
`serde_json`. The legacy theme stack embeds the original Darky colour schemes.
All third-party licences remain with their respective authors.
