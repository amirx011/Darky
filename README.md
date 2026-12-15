<p align="center">
  <img src="assets/icon.svg" width="132" height="132" alt="Darky icon" />
</p>

<h1 align="center">Darky</h1>

<p align="center">
  A calmer, sharper terminal for Linux — native Rust PTY, xterm.js and a focused,
  themeable interface.
</p>

<p align="center">
  <a href="https://github.com/amirx011/Darky/actions/workflows/tests.yml"><img alt="Tests" src="https://github.com/amirx011/Darky/actions/workflows/tests.yml/badge.svg" /></a>
  <a href="https://github.com/amirx011/Darky/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/amirx011/Darky" /></a>
  <img alt="Platform" src="https://img.shields.io/badge/platform-Linux-2e6bd6" />
  <img alt="License" src="https://img.shields.io/badge/license-MIT-8cd2a0" />
</p>

![Darky terminal window](docs/screenshots/main.png)

## What is Darky?

Darky is a standalone Linux terminal emulator built with
[Tauri 2](https://tauri.app), a Rust PTY core and
[xterm.js](https://xtermjs.org). It keeps the Darky colour identity and
install-time look presets from the original Darky theme project, while adding a
fast, native terminal window with tabs, a first-run splash, English-first
localization and full Persian RTL support.

Darky 0.2 is the first packaged release: `.deb`, `.rpm`, Arch package,
AppImage and a portable tarball are built automatically and published to
[GitHub Releases](https://github.com/amirx011/Darky/releases) on every push to
`main` and on version tags.

## Highlights

- **Native terminal core** — real PTY sessions through `portable-pty`; the
  frontend never emulates a shell.
- **Eight hand-tuned themes** — Blue, Orange, Purple and Green, each with a
  light variant, plus matching xterm.js 16-colour palettes.
- **Three surface presets** — Glass (80%), Matte glass (88%, default) and
  Solid (100%), with a continuous opacity slider and a custom preset when you
  pick a value in between.
- **Directory-aware tabs** — each tab shows the basename of the shell's current
  working directory (resolved from `/proc/<pid>/cwd`), with the full path in
  the tooltip and a folder icon. New tabs open in your home directory.
- **First-run splash only once** — the first launch after installation fades
  in a centered Darky bat mark for about two seconds. It can be dismissed with
  a click or keypress, is marked as seen immediately and is never shown again
  on later launches — even after resetting your settings.
- **Complete appearance panel** — theme cards with colour swatches, look
  presets, opacity, font family, font size, line height, terminal padding,
  cursor style, cursor blink and a shell override.
- **English by default, Persian on Persian systems** — the UI ships English
  LTR markup and switches to Persian RTL only when the system/browser locale
  is Persian (`fa`, `fa-IR`, `fa_*`). Terminal panes always stay LTR.
- **Distraction-free chrome** — custom title bar with the Darky bat mark, one
  clean tab strip and window controls. There is no colour/theme pill and no
  bottom status bar.
- **Distro packages** — Debian/Ubuntu, Fedora/RHEL, openSUSE, Arch Linux
  (prebuilt and source PKGBUILD), AppImage and portable tarball.
- **Automated releases** — CI tests the core, frontend, Tauri build and legacy
  theme scripts on every push; the release workflow publishes artifacts and
  checksums.

## Screenshots

| Appearance settings | First-run splash |
| --- | --- |
| ![Settings panel](docs/screenshots/settings.png) | ![First-run splash](docs/screenshots/splash.png) |

| Persian + light theme (RTL) |
| --- |
| ![Persian light theme](docs/screenshots/light-fa.png) |

## Install

### Packages from GitHub Releases

Download the latest artifact from the
[Releases page](https://github.com/amirx011/Darky/releases). All packages
install `/usr/bin/darky`, a `darky.desktop` launcher entry, icons in the
hicolor theme and AppStream metadata.

| Distro | Artifact | Command |
| --- | --- | --- |
| Debian / Ubuntu 24.04+ | `darky_0.2.0_amd64.deb` | `sudo apt install ./darky_0.2.0_amd64.deb` |
| Fedora / RHEL 9+ | `darky-0.2.0-1.x86_64.rpm` | `sudo dnf install ./darky-0.2.0-1.x86_64.rpm` |
| openSUSE Tumbleweed | `darky-0.2.0-1.x86_64.rpm` | `sudo zypper install ./darky-0.2.0-1.x86_64.rpm` |
| Arch Linux | `darky-0.2.0-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./darky-0.2.0-1-x86_64.pkg.tar.zst` |
| Any Linux (AppImage) | `Darky-0.2.0-x86_64.AppImage` | `chmod +x Darky-0.2.0-x86_64.AppImage && ./Darky-0.2.0-x86_64.AppImage` |
| Portable tarball | `darky-0.2.0-linux-x86_64.tar.gz` | `tar -xzf darky-0.2.0-linux-x86_64.tar.gz && ./darky-0.2.0/install.sh` |

Every release also includes `SHA256SUMS`:

```bash
sha256sum -c SHA256SUMS
```

The AppImage and packages rely on the system's WebKitGTK 4.1, GTK 3 and
libsoup 3 runtime libraries. If your distro is older than the glibc used to
build a prebuilt package, build Darky from source or use the source PKGBUILD.

### Arch Linux (build from source with the PKGBUILD)

The prebuilt `.pkg.tar.zst` is convenient, but a regular AUR-style PKGBUILD is
included for native builds:

```bash
cd packaging/arch
makepkg -si
```

The PKGBUILD and `.SRCINFO` are kept in sync with the release version by
`scripts/bump-version.sh`.

### Build and install from source

Darky needs Rust, Node.js/npm and Tauri's Linux build dependencies:

```bash
# Debian / Ubuntu
sudo apt install libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev \
  libsoup-3.0-dev libgtk-3-dev librsvg2-dev libxdo-dev libssl-dev \
  build-essential curl wget file

# Fedora
sudo dnf install webkit2gtk4.1-devel javascriptcoregtk4.1-devel \
  libsoup3-devel gtk3-devel librsvg2-devel libxdo-devel openssl-devel \
  gcc curl wget file

# Arch
sudo pacman -S webkit2gtk-4.1 javascriptcoregtk-4.1 libsoup3 gtk3 \
  librsvg libxdo openssl base-devel curl wget file

# openSUSE
sudo zypper install webkit2gtk4.1-devel javascriptcoregtk4.1-devel \
  libsoup3-devel gtk3-devel librsvg2-devel libxdo-devel libopenssl-devel \
  gcc curl wget file
```

Then install per-user (no root required):

```bash
bash scripts/install.sh
```

`scripts/install.sh` installs:

- `~/.local/bin/darky`
- `~/.local/share/applications/darky.desktop`
- `~/.local/share/icons/hicolor/{128x128,512x512}/apps/darky.png`

Useful variants:

```bash
bash scripts/install.sh --no-build   # install an already-built release binary
bash scripts/install.sh --uninstall  # remove the per-user app, keep config
bash scripts/uninstall.sh            # same, standalone
```

### Legacy Darky theme installer

The original Darky shell/theme installer has been rewritten in Rust in
`crates/darky-legacy`, while its themes and templates remain under `legacy/`.
It provides the full theme stack (Starship, Fastfetch, kitty/Alacritty/WezTerm/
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

## Using Darky

### Tabs and working directories

Every tab title is the name of the directory the shell is currently in. Run
`cd ..` or `cd /srv/app` and the tab updates within half a second:

- Tab label: current directory basename (for example `darky`, `/` for root)
- Tab tooltip: absolute working directory path
- New tab: opens in `$HOME` with the same shell
- Middle-click a tab to close it

### Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+Shift+T` | New tab |
| `Ctrl+Shift+W` | Close active tab |
| `Ctrl+,` | Open/close settings |
| `Ctrl+Shift+=` / `Ctrl+Shift+-` | Increase / decrease font size |
| `Ctrl+Shift+C` | Copy selection |
| `Ctrl+Shift+V` | Paste |

Clicking the splash, pressing any key, or clicking/tapping dismisses the
first-run splash right away.

### Appearance and terminal settings

![Settings panel](docs/screenshots/settings.png)

- **Color theme** — 8 themes: Blue, Orange, Purple, Green and their light
  variants. Each card previews background, accent, secondary and foreground
  swatches.
- **Surface** — Glass (80% opaque), Matte glass (88%, default), Solid (100%);
  the opacity slider creates a custom look between presets.
- **Typography** — JetBrainsMono Nerd Font (default), JetBrains Mono or system
  monospace; size 10–22 px; line height 1.00–1.60; padding 0–28 px.
- **Terminal** — cursor block/bar/underline, blinking cursor toggle and a
  shell override (blank uses `$SHELL`).
- **Reset to defaults** — restores the defaults above while keeping the
  first-run splash suppressed.

Native `<select>` controls use an explicit custom dark/light appearance and
theme-derived foreground and muted colours, so option labels stay readable
under WebKitGTK on dark and light surfaces alike.

### Language and direction

Darky detects the locale at startup from `navigator.languages`,
`navigator.language` and `Intl.DateTimeFormat().resolvedOptions().locale`:

| System locale | UI language | Direction |
| --- | --- | --- |
| English or anything non-Persian | English | LTR |
| `fa`, `fa-IR`, `fa_IR`, ... | Persian | RTL |

The default is always English. There is no language switch to accidentally
flip; change your desktop/browser locale to Persian to get Persian UI text and
right-to-left layout. Terminal panes keep LTR layout so shell output is never
reordered.

### Themes reference

| ID | Name | Mode | Background | Accent |
| --- | --- | --- | --- | --- |
| `blue` | Darky Blue | Dark | `#151C24` | `#94B9F8` |
| `orange` | Darky Orange | Dark | `#1C1511` | `#E95420` |
| `purple` | Darky Purple | Dark | `#282A36` | `#BD93F9` |
| `green` | Darky Green | Dark | `#151C24` | `#9DD6A4` |
| `blue-light` | Darky Blue Light | Light | `#F4F7FC` | `#2E6BD6` |
| `orange-light` | Darky Orange Light | Light | `#FDF6F0` | `#C2410C` |
| `purple-light` | Darky Purple Light | Light | `#F8F7FC` | `#6D4AC7` |
| `green-light` | Darky Green Light | Light | `#F4FBF5` | `#2E7D32` |

| Preset | Opacity | Description |
| --- | --- | --- |
| `glass` | 80% | More see-through, subtle backdrop blur |
| `matte` | 88% (default) | Subtle transparency with a matte feel |
| `solid` | 100% | No transparency |

## Configuration

Darky stores settings in:

```text
~/.config/darky/config.json
```

The legacy location `~/.config/darky-terminal/config.json` is read as a
migration fallback when the new file does not exist. You can point Darky at a
specific file with `DARKY_CONFIG=/path/to/config.json`; the pre-0.2
`DARKY_TERMINAL_CONFIG` variable is still honoured.

Default configuration:

```json
{
  "theme": "blue",
  "preset": "matte",
  "opacity": 0.88,
  "fontFamily": "JetBrainsMono Nerd Font",
  "fontSize": 13,
  "lineHeight": 1.2,
  "padding": 14,
  "cursorStyle": "block",
  "cursorBlink": true,
  "shell": "",
  "splashSeen": false
}
```

`presets.json` is bundled into the frontend as the source of defaults and
theme palettes. `splashSeen` is missing-false in older configs, so upgrading
from a pre-0.2 install shows the splash once after the upgrade. Installer
scripts preserve unknown keys in your config and write a one-time
`.darky-backup` before updating an existing file.

## Packaging and releases

### Build every package locally

```bash
bash packaging/build-packages.sh
```

This builds the release binary with Tauri and produces all artifacts in
`packaging/out/`:

| Format | Output | Tool |
| --- | --- | --- |
| Debian / Ubuntu | `darky_<version>_amd64.deb` | `dpkg-deb` |
| Fedora / RHEL / openSUSE | `darky-<version>-1.x86_64.rpm` | `rpmbuild` |
| Arch Linux | `darky-<version>-1-x86_64.pkg.tar.zst` | `bsdtar` + `.PKGINFO`/`.MTREE` |
| AppImage | `Darky-<version>-x86_64.AppImage` | `appimagetool` (auto-downloaded once) |
| Portable tarball | `darky-<version>-linux-x86_64.tar.gz` | `tar` |
| Checksums | `SHA256SUMS` | `sha256sum` |

Options:

```bash
bash packaging/build-packages.sh --skip-build       # reuse built binary
bash packaging/build-packages.sh --only deb,rpm     # selected formats
bash scripts/bump-version.sh 0.3.0                  # sync all version metadata
```

The script refuses to build if version metadata disagrees across
`package.json`, `package-lock.json`, `tauri.conf.json`, both Cargo manifests
and lockfiles, the PKGBUILD and `.SRCINFO`.

### Packaging layout

```text
packaging/
├── build-packages.sh             # one-command release builder
├── common/
│   ├── darky.desktop.in          # shared launcher template
│   └── dev.darky.Darky.metainfo.xml
├── debian/                       # copyright + postinst/postrm
├── rpm/darky.spec                # Fedora/openSUSE spec (conditional deps)
├── arch/PKGBUILD, .SRCINFO       # makepkg/AUR source build + prebuilt installer
├── portable/install.sh           # standalone tarball installer
├── appimage/                     # AppImage packaging notes/assets
└── out/                          # ignored build output
```

### GitHub Actions

- `.github/workflows/tests.yml` — syntax and ShellCheck, headless shell/theme
  test suite, Rust PTY/config tests, frontend and Tauri release build, desktop
  terminal matrix and distro containers.
- `.github/workflows/release.yml` — runs on pushes to `main`, `v*` tags and
  manual dispatch. It builds every package on Ubuntu 24.04 (the most
  compatible glibc baseline), runs the core tests, generates `SHA256SUMS` and
  creates or updates the GitHub Release `v<version>` with all artifacts using
  the GitHub CLI (`gh release create` / `gh release upload --clobber`).

To publish a new version:

```bash
bash scripts/bump-version.sh 0.3.0
git add -A && git commit -m "Release Darky 0.3.0"
git push origin main
git tag v0.3.0 && git push origin v0.3.0   # optional explicit tag
```

Pushing to `main` already publishes or refreshes the `v<version>` release.
Locally, with an authenticated `gh` CLI, the same flow works manually:

```bash
bash packaging/build-packages.sh
gh release create "v0.2.0" packaging/out/*.deb packaging/out/*.rpm \
  packaging/out/*.pkg.tar.zst packaging/out/*.AppImage \
  packaging/out/*.tar.gz packaging/out/SHA256SUMS \
  --title "Darky 0.2.0" --generate-notes
```

### Platform requirements

- **Debian/Ubuntu package**: `libwebkit2gtk-4.1-0`, `libgtk-3-0`,
  `libsoup-3.0-0`, `librsvg2-2`; recommends `fonts-jetbrains-mono` and
  `xdg-utils`.
- **RPM package**: conditional `Requires` for Fedora/RHEL
  (`webkit2gtk4.1`, `gtk3`, `libsoup3`, `librsvg2`) and openSUSE
  (`libwebkit2gtk-4_1-0`, `libgtk-3-0`, `libsoup-3_0-0`, `librsvg-2-2`),
  with automatic ELF soname dependencies.
- **Arch package**: depends on `webkit2gtk-4.1`, `gtk3`, `libsoup3`,
  `librsvg` and `hicolor-icon-theme`; source builds need `rust`, `cargo`,
  `nodejs`, `npm` and `pkgconf`.
- **AppImage**: the runtime libraries are expected from the system; the
  AppImage bundles Darky itself, icons, launcher entry, licence and docs.
- **Portable tarball**: system libs plus WebKitGTK 4.1; `./install.sh` copies
  to `~/.local` without root.

## Architecture

```text
.
├── index.html                  # static English LTR shell; data-i18n hooks
├── src/
│   ├── main.ts                 # tabs, xterm.js, config, splash, cwd polling
│   ├── i18n.ts                 # EN default, FA locale switch, labels, digits
│   ├── presets.json            # themes, look presets, defaults
│   └── styles.css              # theme tokens, RTL logical properties, splash
├── public/logo.svg             # runtime terminal + bat mark
├── assets/
│   ├── icon.svg, mark.svg      # terminal + bat icon sources
│   ├── icons/*.png             # generated PNG sizes
│   └── preview.html
├── src-tauri/                  # Tauri 2 shell (package `darky`, lib `darky_lib`)
│   ├── src/lib.rs              # commands: PTY, cwd, config, window events
│   ├── src/main.rs
│   ├── tauri.conf.json         # 980×620 window, min 640×400, "Darky"
│   ├── capabilities/default.json
│   └── icons/                  # Tauri icon set from assets/icons
├── crates/darky-core/          # transport-agnostic Rust core
│   ├── src/pty.rs              # PtyManager, events, cwd lookup via /proc
│   └── src/config.rs           # config path, migration, validation, save
├── scripts/
│   ├── install.sh              # build + per-user install
│   ├── uninstall.sh            # remove per-user install
│   └── bump-version.sh         # sync version metadata
├── packaging/                  # deb / rpm / arch / appimage / tarball
├── crates/darky-legacy/        # Rust rewrite of the legacy shell-theme stack
├── legacy/                     # legacy theme assets, templates and colour schemes
├── tests/                      # headless Rust + shell packaging tests
├── docs/screenshots/           # README images
├── .github/workflows/          # tests.yml + release.yml
├── package.json / vite.config.ts / tsconfig.json
└── LICENSE                     # MIT
```

### Frontend (`src/`)

`main.ts` boots by applying i18n, loading config from Rust, building the
settings controls, creating the first tab and showing the splash only when
`config.splashSeen` is false. Each `TerminalTab` owns an xterm.js instance, a
fit addon, a PTY id and a cwd poller. `applyChrome()` derives chrome tokens
from the active theme colour, sets `color-scheme` and updates muted text and
control surfaces for both dark and light themes. `applyLanguage()` sets
`html.lang`, `html.dir`, document title and all `data-i18n` text/attributes.

### Rust core (`crates/darky-core`)

- `PtyManager::spawn` opens a PTY, spawns the resolved shell in the requested
  working directory and streams output events back to the frontend.
- `PtyManager::cwd` reads `/proc/<pid>/cwd` on Linux, caches the last path if
  the shell exits or the platform is unsupported and returns the directory
  for the tab title poller.
- `config_path()` resolves `DARKY_CONFIG` / `DARKY_TERMINAL_CONFIG`, then
  `$XDG_CONFIG_HOME/darky/config.json` (falling back to `~/.config`), with a
  read-only fallback to the pre-0.2 `darky-terminal/config.json`.
- `save_config_to()` validates a JSON object, creates parent directories and
  atomically replaces the config file via a temporary rename.

`src-tauri/src/lib.rs` exposes these commands to the frontend:
`spawn_pty`, `write_pty`, `resize_pty`, `close_pty`, `pty_cwd`,
`load_config` and `save_config`.

### Legacy theme stack (`crates/darky-legacy/`)

The original theme installer, uninstaller, state/backup helpers,
`darky-theme` CLI and light/dark watcher are now one Rust binary
(`darky-legacy`) with modules for package-manager detection, terminal writers,
KWin/Hyprland glass, shell migration, Fastfetch/Starship and state restore.
The colour scheme files for the eight Darky themes, Starship, Fastfetch,
bat and terminal templates remain under `legacy/` and are embedded into the
binary. The legacy stack is tested headlessly with throwaway `$HOME`
directories and fake desktop/terminal/package-manager binaries, and shares the
`~/.config/darky/config.json` contract with the Darky app. The app's
uninstaller and legacy cleanup both remove `darky` app files and restore the
one-time config backup.

## Development

```bash
npm ci --no-audit --no-fund

# Frontend type-check + production bundle
npm run build

# Run the full app in development
npm run tauri -- dev

# Rust core tests (PTY streaming, cwd tracking, config save/validation)
cargo test --manifest-path crates/darky-core/Cargo.toml

# Rust legacy theme stack tests (installer, uninstaller, writers, matrix)
cargo test --manifest-path crates/darky-legacy/Cargo.toml

# All headless Rust, installer and packaging metadata tests (fake $HOME)
bash tests/run.sh

# ShellCheck (matches CI)
shellcheck -S warning -x -f gcc \
  scripts/install.sh scripts/uninstall.sh scripts/bump-version.sh \
  packaging/build-packages.sh packaging/portable/install.sh
shellcheck -S error -x -f gcc \
  packaging/debian/postinst packaging/debian/postrm packaging/arch/PKGBUILD \
  tests/*.sh tests/fakebin/*
```

Tests never touch your real shell configuration: they run against throwaway
`$HOME` directories and fake desktop/terminal/package-manager binaries.

## Troubleshooting

- **The splash appeared on upgrade** — expected once when `splashSeen` was
  missing from an older config. It is saved immediately on display and will
  not appear again.
- **App launches to a blank or unstyled window** — install the WebKitGTK 4.1
  runtime for your distro (`libwebkit2gtk-4.1-0`, `webkit2gtk4.1`, etc.).
- **Shell is not `$SHELL`** — clear Settings → Terminal → Shell override and
  relaunch; the backend resolves `$SHELL` (or `/bin/bash` as a last resort).
- **A package will not start on an old distro** — the prebuilt artifacts use
  Ubuntu 24.04's glibc baseline; build from source or run the PKGBUILD/spec
  against your distro's toolchain.
- **I want the old shell theme setup** — build `crates/darky-legacy` and run
  `cargo run --manifest-path crates/darky-legacy/Cargo.toml -- install`; the
  Darky app reads the theme and surface preset it writes.

## License

MIT © 2026 amirx011. See [LICENSE](LICENSE).

Darky builds on [Tauri](https://tauri.app), [xterm.js](https://xtermjs.org),
[xterm-addon-fit](https://www.npmjs.com/package/@xterm/addon-fit),
[xterm-addon-web-links](https://www.npmjs.com/package/@xterm/addon-web-links)
and [`portable-pty`](https://crates.io/crates/portable-pty). Their licences
remain with their respective authors.
