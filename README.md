# Darky

A clean terminal environment for **KDE Plasma**, **GNOME**, **XFCE**,
**Hyprland** and any other Linux desktop. One installer themes every terminal
you have, installs a matching prompt and fetches a custom fastfetch layout — in
eight palettes: **blue**, **orange**, **purple** and **green**, each with a dark
and a light variant.

It runs on the major Linux distributions — Arch, Fedora/RHEL, Debian/Ubuntu,
openSUSE/SUSE, Alpine, Void, Gentoo, Solus and NixOS — and works across X11 and
Wayland.

**Desktops:** KDE Plasma · GNOME · XFCE · Hyprland · Cinnamon · MATE · LXQt ·
LXDE · Sway · COSMIC · Budgie · others<br>
**Shells:** Zsh · Bash · Fish (startup greeting suppressed)<br>
**Terminals:** Konsole, Kitty, Alacritty, WezTerm, Foot, Ghostty, BlackBox,
Tilix, GNOME Terminal, XFCE4-terminal, Terminator, Xterm/urxvt/st

[![Platform](https://img.shields.io/badge/Platform-Linux_%7C_KDE_%7C_GNOME_%7C_XFCE_%7C_Hyprland-blue)](#desktop-integration)

## Highlights

- **One command, everything themed** — the 16 ANSI colours of every installed
  emulator, the Konsole profile, the Starship prompt and fastfetch all switch
  together.
- **Darky Terminal app** — a real terminal emulator built with Tauri v2 +
  xterm.js and a Rust PTY backend in `terminal/`, with tabs, transparent matte
  glass, all eight themes, selectable look presets and a settings panel. The
  interface is English by default and switches to Persian RTL automatically
  when the system language is Persian. The installer asks which theme and
  surface preset it should start with.
- **Matte glass everywhere** — every supported terminal gets an 88% opaque,
  blurred look where the terminal or compositor supports it (Konsole, Kitty,
  Alacritty, WezTerm, Ghostty, Foot, BlackBox, Tilix, Terminator, XFCE4-terminal,
  URxvt, plus KWin/Hyprland opacity rules for Xterm, ST and GNOME Terminal).
- **Four palettes, identical structure** — same contrast and semantics, only
  the colours change. Each palette has a light variant and the active theme is
  tracked so light/dark switching keeps your accent colour.
- **`darky` command** — switch themes any time without re-running the installer:
  `darky theme purple`, `darky theme light`, `darky list`. The installer keeps
  a copy in `~/.local/share/darky`, so the command works even if you delete the
  checkout. On KDE Plasma, GNOME and XFCE, `darky auto on` (also offered during
  install) follows the desktop's light/dark mode automatically.
- **Works across distros** — packages are installed with the native manager on
  Arch, Fedora/RHEL, Debian/Ubuntu, openSUSE/SUSE, Alpine, Void, Gentoo and
  Solus, with an automatic retry after refreshing package metadata. On NixOS
  nothing system-wide is touched: missing packages are collected into a
  ready-to-paste `configuration.nix` block.
- **Quiet Fish** — if you choose Fish, the "Welcome to fish…" banner is
  suppressed in `~/.config/fish/config.fish` (tagged so uninstall removes it).
- **Prompt icons** — installs JetBrainsMono Nerd Font on request and puts
  language/git icons into the Starship prompt only when the glyphs are actually
  available.
- **zsh plugins** — optionally installs `zsh-autosuggestions` and
  `zsh-syntax-highlighting` into `~/.local/share/darky/zsh` and sources them
  from `~/.zshrc` (fish has both built in).
- **Your setup is safe** — plain-text configs are never overwritten (the theme
  lives in its own `darky.*` file), every touched value is backed up, and
  `uninstall.sh` puts your previous terminal back exactly as it was.
- **Nothing aborts the run** — every step is optional; failures warn and the
  install continues. See [Failure behaviour](#failure-behaviour-nothing-aborts-the-run).

## Screenshots

| Darky Blue | Darky Orange |
|:---:|:---:|
| ![Darky Blue](screenshots/fastfetch-blue.png) | ![Darky Orange](screenshots/fastfetch-orange.png) |
| **Darky Purple** | **Darky Green** |
| ![Darky Purple](screenshots/fastfetch-purple.png) | ![Darky Green](screenshots/fastfetch-green.png) |

The previews are rendered from fastfetch's real terminal output using the
installer's palette and the same 88% Kitty opacity/blur (`darky.conf`). Your
own wallpaper and window decorations come from your desktop — a bright or
colourful wallpaper makes the frosted glass stand out most.

## Repository contents

| File | What it is |
|------|------------|
| `install.sh` | The installer: detects your distro, desktop, shell and terminals, then installs the font, themes every terminal, and sets up fastfetch + Starship + `darky`. |
| `uninstall.sh` | Reverses everything `install.sh` did and restores your previous terminal. Also supports `--restore-only` and `--help`. |
| `darky-terminal-state.sh` | Helper module sourced by both scripts. Saves your pre-Darky terminal setup (emulator, Konsole profile, ml4w launcher, colours, and the gsettings/dconf/xfconf values of BlackBox/Tilix/GNOME/XFCE) and restores it. |
| `tests/` | Headless test suite (`tests/run.sh`) with fake desktop/terminal/package-manager binaries and `os-release` fixtures — runs in throwaway `$HOME`s, never the real system. |
| `.github/workflows/tests.yml` | CI: syntax + ShellCheck, headless suite, desktop × terminal matrix, and distro-container checks across Ubuntu, Debian, Fedora, Arch, openSUSE, Alpine and Void. |
| `Darky.profile` | Konsole profile: JetBrains Mono 11, blur, margins, 50k scrollback. The installer points it at the chosen theme's colour scheme. |
| `themes/` | One Konsole colour scheme per theme: `DarkyBlue`, `DarkyOrange`, `DarkyPurple`, `DarkyGreen` and their `…Light` variants (88% opaque background). |
| `config.jsonc` | Fastfetch config used when you run `fastfetch` manually — logo is the Darky bat (`~/.config/fastfetch/bat.txt`). Shipped as a neutral colour template; the installer rebuilds its key colours into a pale→vivid ramp for the chosen theme. |
| `config-startup.jsonc` | Fastfetch config used for the startup line — also shows the Darky bat logo from `bat.txt`. |
| `bat.txt` | The Darky bat logo (referenced by both fastfetch configs). |
| `starship.toml` | Starship prompt configuration, with all eight palettes included. With a Nerd Font the language/git symbols are replaced with icons (only glyphs the font really has). |
| `terminal/` | **Darky Terminal** — the Tauri v2 + xterm.js app (`src/`), Rust PTY/config core (`core/`, `src-tauri/`), presets for all eight palettes and three glass looks, icons, and `install.sh` to build/install it per-user. |
| `screenshots/` | Preview images used in this README (one fastfetch shot per theme). |

> The scripts keep their runtime files outside the repo: backups go to
> `~/.config/darky-backup/` (terminal state, old configs, active theme in
> `current-theme`), themes to each terminal's own `darky.*` file, the `darky`
> command + its copy of the installer/themes to `~/.local/share/darky` and
> `~/.local/bin/darky`, and optional zsh plugins to `~/.local/share/darky/zsh`.
> On KDE Plasma, GNOME and XFCE the light/dark watcher (`darky-lightdark.sh`)
> is started from `~/.config/autostart/darky-lightdark.desktop`. Fish's
> greeting line is tagged `# Darky` in `~/.config/fish/config.fish`.

## Installation

```bash
chmod +x install.sh && ./install.sh      # asks for a theme
```

Scripted install, no questions:

```bash
./install.sh --theme purple              # or --theme=orange, DARKY_THEME=green
./install.sh --theme blue-light          # light variant (also: orange-light, purple-light, green-light)
./install.sh --theme light               # light variant of the current/highest theme
./install.sh --theme auto                # follow the desktop's current light/dark mode
./install.sh --theme blue --terminal-preset glass  # Darky Terminal look preset
```

`--terminal-preset` accepts `matte` (88%, default), `glass` (80%) or `solid`
(100%). Without it, the interactive installer asks for the Darky Terminal look
right after the colour theme and writes the result to
`~/.config/darky-terminal/config.json`:

| | |
|---|---|
| **Distros** | Arch & Arch-based (Manjaro, EndeavourOS, Garuda, CachyOS, Artix, Parch…), Fedora/RHEL (CentOS, Rocky, Alma, Oracle, Amazon Linux, Nobara, Bazzite…), Debian/Ubuntu (Kali, Mint, Pop!_OS, Elementary, Zorin, Deepin, Devuan…), openSUSE/SUSE (Leap, Tumbleweed, SLES), Alpine (postmarketOS), Void, Gentoo/Funtoo, Solus, NixOS |
| **Desktops** | KDE Plasma, GNOME, XFCE, Hyprland, Cinnamon, MATE, LXQt, LXDE, Sway, COSMIC, Budgie and others — terminal theming is desktop-independent; light/dark auto-sync is supported on KDE Plasma, GNOME and XFCE |
| **Terminals** | Konsole, Kitty, Alacritty, WezTerm, Foot, Ghostty, BlackBox, Tilix, GNOME Terminal, XFCE4-terminal, Terminator, Xterm/urxvt/st — every installed one gets themed |
| **Shells** | Zsh, Bash, Fish — Fish's default "Welcome to fish…" greeting is disabled |
| **Themes** | Blue (default), Orange, Purple, Green, each with a light variant — asked during install |

#### Supported distributions and package managers

| Family | Package manager | Install / refresh command | Notes |
|--------|-----------------|---------------------------|-------|
| Arch & derivatives | `pacman` | `pacman -S --needed`, retry `pacman -Sy` | Manjaro, EndeavourOS, Garuda, CachyOS, Artix, Parch… detected via `ID_LIKE=arch` |
| Fedora / RHEL | `dnf` (`tdnf`, `microdnf` fallback) | `dnf install -y`, retry `dnf makecache --refresh` | Rocky, Alma, CentOS, Oracle, Amazon Linux, Mageia, OpenMandriva, Nobara, Bazzite… |
| Debian / Ubuntu | `apt` | `apt install -y`, retry `apt update` | Kali, Mint, Pop!_OS, Elementary, Zorin, Deepin, Raspbian, Devuan, Parrot, Neon… |
| openSUSE / SUSE | `zypper` | `zypper --non-interactive install --auto-agree-with-licenses`, retry `zypper refresh` | Leap, Tumbleweed, SLES, SLED, GeckoLinux… |
| Alpine | `apk` | `apk add`, retry `apk update` | postmarketOS detected via `ID_LIKE=alpine` |
| Void Linux | `xbps` | `xbps-install -y`, retry `xbps-install -Sy` | |
| Gentoo / Funtoo | `emerge` | `emerge --noreplace --quiet`, retry `emaint --auto sync` | package names translated to Gentoo atoms (`app-misc/fastfetch`, `media-fonts/jetbrains-mono`, …) |
| Solus | `eopkg` | `eopkg install -y`, retry `eopkg update-repo` | |
| NixOS | declarative | — | packages are collected into a `configuration.nix` snippet instead of installed |

### Themes

Four palettes with the same structure — same contrast, same semantics
(red = errors, green = success, colour 4 = directories/accents) — only the
colours differ. Every palette also has a `-light` variant (bright background,
same accent and semantics) for daytime use:

| Theme | Accent | Look |
|-------|--------|------|
| `blue` (default) | `#94b9f8` | the original pastel blue |
| `orange` | `#f08c5f` (folder accent `#e95420`) | Papirus deep orange, warm dark background |
| `purple` | `#bd93f9` | Dracula palette (`#282a36` background) |
| `green` | `#9dd6a4` | pastel green, same layout as blue |
| `*-light` | same accent | light background (`#F4F7FC` / `#FDF6F0` / `#F8F7FC` / `#F4FBF5`) |

The installer asks before touching anything:

```
━━━ Terminal colour theme ━━━

  1) Darky Blue    pastel blue  (default)
  2) Darky Orange  Papirus deep orange
  3) Darky Purple  Dracula purple
  4) Darky Green   pastel green

Pick a theme [1-4 / name, Enter = blue]:
```

Light variants are selected with `--theme <colour>-light`, or later with
`darky theme light`:

```
  Light variants: --theme blue-light (or run 'darky theme light' later).
```

One choice applies everywhere at once: the 16 ANSI colours of every installed
terminal (including BlackBox, Tilix, GNOME Terminal, XFCE4-terminal and
Terminator), the Konsole scheme + profile, the Starship prompt palette (all eight
palettes live in `starship.toml`), and the fastfetch colours — the module keys
form a pale→vivid ramp that ends at the theme's accent on **Disk**.

To switch later, re-run the installer with another colour **or use the `darky`
command** — it rewrites its own `darky.*` files, the Konsole profile and the
fastfetch/Starship colours, and never touches your other settings. A
non-interactive run (no TTY) installs blue unless `--theme` is given.

### Desktop integration

The same command adapts to whichever desktop is running:

| Desktop | Light/dark detection | Notes |
|---------|----------------------|-------|
| KDE Plasma | `ColorScheme` from `kdeglobals`, comparing the active scheme's background luminance (works with `kreadconfig6/5`, or reads the file directly) | KWin blur + window rules for terminals without native transparency; Breeze rounded corners |
| GNOME | `org.gnome.desktop.interface color-scheme` (`prefer-light`/`prefer-dark`), then `gtk-theme` name; falls back to `GTK_THEME` and `~/.config/gtk-3.0/settings.ini` | Creates a dedicated `Darky` GNOME Terminal profile and makes it the default |
| XFCE | `xfconf-query -c xsettings -p /Net/ThemeName` (dark theme names like `Greybird-dark`) | Writes the XFCE4-terminal preset and applies colours/glass through `xfconf` |
| Hyprland | — | Writes `~/.config/hypr/darky.conf` with rounding, blur and opacity rules; sources it from `hyprland.conf` |
| Cinnamon, MATE, LXQt, LXDE, Sway, COSMIC, Budgie, other | falls back to GNOME's `gsettings` settings when present, otherwise stays dark | terminal theming and fonts work regardless of desktop |

### Matte glass look (transparent + blur)

Darky gives every supported terminal the same frosted-glass look as the Konsole
profile: an **88% opaque** background with blur behind it. On KDE Plasma and
Hyprland the compositor's blur effect is enabled too; `darky theme` re-applies
the look along with the colours.

| Terminal | How the glass look is applied |
|----------|-------------------------------|
| Konsole | `Opacity=0.88` + `[Blur] Enabled=true Strength=8` in the colour scheme, plus `BlurBackground=true` in the Darky profile |
| Kitty | `background_opacity 0.88` and `background_blur 8` |
| Alacritty | `[window] opacity = 0.88` and `blur = true` (blur needs 0.13+) |
| WezTerm | `window_background_opacity = 0.88` in `darky.lua`; the hook forwards it to the config |
| Ghostty | `background-opacity = 0.88` and `background-blur = true` (blur needs 1.1+) |
| Foot | `alpha=0.88` and `blur=yes` inside the colours section (blur needs 1.18+ and a compositor with `ext-background-effect-v1`) |
| BlackBox | `com.raggesilver.BlackBox opacity = 88` |
| Tilix | `background-transparency-percent = 12` on the Darky profile |
| XFCE4-terminal | Transparent background mode with `background-darkness = 0.88` |
| Terminator | `background_type = transparent`, `background_darkness = 0.88`, `background_blur = True` |
| URxvt | 88% alpha colour prefix in `~/.Xresources` plus `URxvt*depth: 32` |
| GNOME Terminal | Best-effort legacy transparency keys on the Darky profile; current upstream GNOME Terminal has no transparency option and uses the compositor rule below |
| Xterm / ST | No native alpha option; they become translucent through the compositor rule below |

On **KDE Plasma**, the installer enables KWin's Blur effect if it was off
(remembering the previous value) and adds fixed-id KWin window rules (88% active,
90% inactive) for terminals without native transparency (`gnome-terminal`,
`xterm`, `urxvt`, `st`). Rules are updated on every run and removed by
`uninstall.sh`, which also restores the previous blur-plugin state. On **GNOME**
and **XFCE** the glass look still comes from each terminal's own transparency
settings (plus their compositor's blur where available); only KDE and Hyprland
need installer-written window rules.

On **Hyprland**, `~/.config/hypr/darky.conf` gets a `decoration { blur { ... } }`
block and an opacity rule for the same terminals (using `windowrule` on 0.53+
and `windowrulev2` on older builds). Native-transparent terminals are not given
an extra rule so their opacity is not doubled.

Notes:
- Blur needs a compositor that actually draws it (KDE KWin, Hyprland, or a
  compatible Wayland compositor). Without one you still get transparency.
- On X11, URxvt also needs an ARGB-capable X server/compositor (`URxvt*depth: 32`)
  and Xterm/ST need a compositing window manager for window opacity.
- Open a new terminal window after installing for the change to take effect.

### Darky Terminal app (Tauri)

`terminal/` contains **Darky Terminal**, a standalone terminal emulator that
carries the same themes and matte glass look as the rest of the project. It is
built with **Tauri v2** (Rust + WebKitGTK), **xterm.js** in the frontend and
**portable-pty** for real shells.

| Feature | Details |
|---------|---------|
| Theme presets | All eight Darky themes (`blue`, `orange`, `purple`, `green` and their `-light` variants) switch live from the settings panel |
| Surface presets | `matte` (88%, default), `glass` (80%) and `solid` (100%), plus a continuous opacity slider |
| Real shell | Native PTY with tabs, scrollback, resize handling, copy/paste, 256-colour/truecolour output and clickable links |
| Language | English by default; if the system/browser locale is Persian (`fa`/`fa-IR`), the UI switches to Persian and lays out right-to-left. The terminal grid itself always stays left-to-right |
| Persisted settings | Theme, look preset, opacity, font family/size/line height, padding, cursor style/blink and optional shell override are saved to `~/.config/darky-terminal/config.json` |

The installer asks for the color theme and look preset and writes
`~/.config/darky-terminal/config.json`; the app reads it on every launch, and
`darky theme …` updates only the `theme` key while preserving your other app
settings. A previous `config.json` is backed up once (`config.json.darky-backup`)
and restored by `uninstall.sh`.

**Build and install the app** (per-user, no root):

```bash
bash terminal/install.sh              # build (first time) and install
bash terminal/install.sh --no-build   # install an existing release binary
```

`terminal/install.sh` puts the binary in `~/.local/bin/darky-terminal`, adds a
desktop entry in `~/.local/share/applications/darky-terminal.desktop` and
icons under `~/.local/share/icons/hicolor`. The root `./install.sh` also offers
to run this build in an interactive install (or installs an already-built
binary silently); scripted/headless runs skip it.

**Build dependencies on Linux:** Rust (`cargo`), Node.js (`npm`) and Tauri v2's
system libraries — on Debian/Ubuntu:

```bash
sudo apt install libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev \
  libsoup-3.0-dev libgtk-3-dev librsvg2-dev libxdo-dev libssl-dev \
  build-essential curl wget file
```

Fedora, Arch and openSUSE package names are printed by
`bash terminal/install.sh --help` and when a dependency is missing. The Tauri
CLI from the project's devDependencies is used by `terminal/install.sh`;
installing `cargo-tauri` globally is optional.

**Shortcuts:** `Ctrl+Shift+T` new tab, `Ctrl+Shift+W` close tab,
`Ctrl+Shift+C` / `Ctrl+Shift+V` copy/paste, `Ctrl+,` settings,
`Ctrl+Shift++` / `Ctrl+Shift+-` font size.

The Rust core can be tested without any GUI libraries:

```bash
cargo test --manifest-path terminal/core/Cargo.toml
```

### The `darky` command

The installer saves a copy of itself, the uninstaller and the theme files in
`~/.local/share/darky` and puts a small `darky` wrapper in `~/.local/bin`
(which is also added to your PATH if needed). It only re-applies the theme
(`install.sh --retheme`), so it is fast and asks no questions:

```bash
darky list              # every theme, active one marked with *
darky theme purple      # switch to any of the eight: blue, orange, purple, green,
darky theme blue-light  #   blue-light, orange-light, purple-light, green-light
darky theme light       # switch the current colour to its light variant
darky theme dark        # switch the current colour back to its dark variant
darky theme auto        # match the desktop's light/dark mode right now
darky auto on|off       # follow the desktop's light/dark mode automatically (on/off/status)
darky update            # re-apply the active theme
darky help              # usage
```

The active theme is remembered in `~/.config/darky-backup/current-theme`, so
`light`/`dark`/`auto` always keep your chosen colour (`purple` → `purple-light`).
On KDE Plasma, GNOME and XFCE, `darky auto on` starts a lightweight watcher
(`darky-lightdark.sh`) from `~/.config/autostart` that checks the desktop's
appearance every 10 seconds and switches Darky with `darky theme auto` when it
changes — KDE reads its colour scheme and luminance, GNOME reads
`color-scheme`/`gtk-theme`, and XFCE reads its GTK theme name. The installer
offers to enable it during setup.

### Fish shell

If you choose Fish, Darky writes to `~/.config/fish/config.fish` only the lines
it needs (Starship init, the fastfetch startup line, `~/.local/bin` on PATH) and
appends:

```fish
set -g fish_greeting ""  # Darky
```

That suppresses the "Welcome to fish, the friendly interactive shell" banner on
every new shell; the `# Darky` tag lets `uninstall.sh` remove exactly that line.
Your own fish settings are left untouched.

### Prompt icons (Nerd Font)

During install, after JetBrains Mono, Darky asks whether to also install
**JetBrainsMono Nerd Font** user-locally into
`~/.local/share/fonts/JetBrainsMonoNerdFont`. If a Nerd Font is already
available (or you accept the download), all terminals are pointed at it and the
Starship prompt replaces the `py` / `rs` / `go` / `js` / git-branch text labels
with Nerd Font icons. Each glyph is checked against the installed font
(`fc-list :charset=<codepoint>`), so missing glyphs fall back to text instead of
rendering as boxes.

### zsh plugins

If zsh is installed (and is your shell or you already have a `~/.zshrc`), the
installer offers to install two plugins into `~/.local/share/darky/zsh`:

- `zsh-autosuggestions` (inline suggestions from history), and
- `zsh-syntax-highlighting` (colours commands while typing — sourced last).

It clones them with `git` and adds two guarded `source ...  # Darky` lines to
`~/.zshrc`; both lines are removed again by `uninstall.sh`. Fish has similar
features built in.

### Manual installation

#### 1. Font

```bash
# Fedora / RHEL-based
sudo dnf install jetbrains-mono-fonts-all

# Arch / Arch-based
sudo pacman -S ttf-jetbrains-mono

# openSUSE / SUSE
sudo zypper install jetbrains-mono-fonts

# Alpine
sudo apk add font-jetbrains-mono

# Void
sudo xbps-install -y font-jetbrains-mono

# Gentoo
sudo emerge --noreplace --quiet media-fonts/jetbrains-mono

# Solus
sudo eopkg install font-jetbrains-mono-ttf

# NixOS (declarative; needs a rebuild)
#   fonts.packages = with pkgs; [ jetbrains-mono ];

# Ubuntu / Debian / Kali (or any distro, no package needed)
curl -fsSL https://download.jetbrains.com/fonts/JetBrainsMono-2.304.zip -o /tmp/JetBrainsMono.zip
unzip -oq /tmp/JetBrainsMono.zip -d /tmp/JetBrainsMono
mkdir -p ~/.local/share/fonts/JetBrainsMono
cp /tmp/JetBrainsMono/fonts/ttf/*.ttf ~/.local/share/fonts/JetBrainsMono/
fc-cache -f ~/.local/share/fonts
rm -rf /tmp/JetBrainsMono /tmp/JetBrainsMono.zip
```

#### 2. Terminal theme

The installer detects which terminals you have and writes the selected palette
into each one's native config format. A registry (`DARKY_TERMINAL_TABLE` in
`install.sh`) drives detection, theming and relaunch, so every supported
emulator gets the same colours, and adding another one is a single table row
plus a `theme_<name>()` function. `urxvt` and `st` reuse the Xterm writer
(`DARKY_TERMINAL_WRITER_ALIASES`) because all three read `~/.Xresources`.

| Terminal | What is written | How it is applied |
|----------|-----------------|-------------------|
| Konsole | `~/.local/share/konsole/Darky.profile` + `Darky<Theme>.colorscheme` | profile set as default |
| Kitty | `~/.config/kitty/darky.conf` | `include darky.conf` |
| Alacritty | `~/.config/alacritty/darky.toml` | entry in `[general].import` (0.14+), top-level `import` (older) |
| WezTerm | `~/.config/wezterm/darky.lua` | merged via `config_builder` |
| Foot | `~/.config/foot/darky.ini` | `include=...` (top of file) |
| Ghostty | `~/.config/ghostty/darky.conf` | `config-file = ?darky.conf` |
| BlackBox | `~/.local/share/blackbox/schemes/Darky<Theme>.json` | `gsettings theme-dark/theme-light` |
| Tilix | `~/.config/tilix/schemes/Darky<Theme>.json` | active profile colours via gsettings |
| GNOME Terminal | a dedicated `Darky` dconf profile | profile set as default |
| XFCE4-terminal | `~/.config/xfce4/terminal/colorschemes/Darky<Theme>.desktop` | preset + `xfconf` colours |
| Terminator | `~/.config/terminator/config` (`[[default]]`) | in-place edit, backup kept |
| Xterm / urxvt / st | one block in `~/.Xresources` | `xrdb -merge` |

Plain-text configs are never overwritten: the theme lives in its own
`darky.*` file and only the include/import line is added to your main config.
Settings-daemon terminals (BlackBox, Tilix, GNOME Terminal, XFCE4) get a
dedicated Darky profile/scheme where possible, and every value replaced in
place is snapshotted first (`~/.config/darky-backup`) so uninstall can put it
back. Terminator's config is edited in place and its original is kept at
`~/.config/darky-backup/terminator-config.darky-orig`.

- **Alacritty**: Alacritty 0.14 moved `import` into the `[general]` table, and
  0.16+ warns that the old top-level key is deprecated. The installer therefore
  writes `[general] import = [...]` on 0.14+, and keeps the top-level `import`
  only for older releases. An existing top-level `import` — Darky's own entry or
  yours — is migrated into `[general].import` in place, while every other key,
  section and comment is left untouched. Legacy `alacritty.yml` setups are left
  alone: run `alacritty migrate` once, then re-run the installer.
- **WezTerm**: a one-line hook (`dofile(.../darky-hook.lua)`) wraps
  `wezterm.config_builder()` so the colours/font are merged without touching
  your `return config`. If your config doesn't use `config_builder`, nothing is
  modified and the manual lines are printed instead.
- **Foot**: `include=` is a `[main]` option, so it is inserted at the top of
  `foot.ini` (before any `[section]`). The generated file uses `[colors-dark]`
  (foot ≥ 1.17) or `[colors]` (older), picked from `foot --version`.
- **Ghostty**: works with both `~/.config/ghostty/config` and `config.ghostty`.
- **Konsole**: the colour scheme only shows up when the `Darky` profile is the
  one Konsole opens with, so the installer also sets
  `DefaultProfile=Darky.profile` in `~/.config/konsolerc` and verifies the write
  (falling back to a plain edit if KDE's `kwriteconfig` is unavailable). This
  works on any desktop, not just KDE — `~/.local/share/konsole` is Konsole's
  profile directory everywhere.
- **BlackBox**: the scheme is a Tilix-compatible JSON file. Both `theme-dark`
  and `theme-light` are pointed at `Darky <Theme>` so "follow system" works in
  either mode. BlackBox reads schemes only at startup: **restart BlackBox**
  (or open a new window after restarting it) to see the colours. A Flatpak
  install is detected automatically and themed inside its sandbox.
- **Tilix**: Tilix stores colours inside each profile rather than referencing a
  scheme, so the installer writes the JSON preset *and* applies the same values
  to the active profile. The preset also appears in Preferences → Colors.
- **GNOME Terminal**: a new `Darky` profile is created, added to the profile
  list and set as default. Your existing profiles are untouched; uninstall
  removes only the Darky profile and restores the previous default.
- **XFCE4-terminal**: modern versions keep colours in `xfconf`, so the
  installer writes a selectable preset and sets `color-foreground`,
  `color-background`, `color-cursor` and `color-palette` directly (string and
  legacy array formats are both handled).
- **Terminator**: only the `[[default]]` profile is changed; other profiles and
  layouts are preserved.

Windows that are already open keep the previous colours. Open a new window, or
restart the emulator, after installation.

```bash
# Konsole (manual, blue theme — swap the file name for another colour)
cp themes/DarkyBlue.colorscheme ~/.local/share/konsole
cp Darky.profile ~/.local/share/konsole
# For another colour, also update the profile's scheme line, e.g.:
#   sed -i 's/^ColorScheme=.*/ColorScheme=DarkyOrange/' ~/.local/share/konsole/Darky.profile
# Settings → Manage Profiles → Import, then set Darky as default
```

The palette used by the default `blue` theme (every terminal gets these values):

```
background #151C24   foreground #F3F7FD   cursor #94B9F8
normal   #151C24 #F08282 #8CD2A0 #E6C88C #94B9F8 #AAA0E4 #76CADE #D8E3F3
bright   #263241 #FFA0A0 #AAE6B9 #F5DCA5 #B4D0FF #C6BEF8 #96E1F5 #F3F7FD
```

The installer copies the `<Theme>.colorscheme` file for **every** theme into
`~/.local/share/konsole/`, so switching later never needs a file copy.

The other themes keep the same layout and swap the accent (colour 4), cursor and
background: `orange` uses `#f08c5f` on `#1c1511` (folder-icon accent
`#e95420`), `purple` is the Dracula palette on `#282a36`, `green` uses
`#9dd6a4` on the same background as blue; the four `…Light` schemes invert the
background and keep the accents. The exact values live in `install.sh`
(`set_theme_palette`) and `themes/*.colorscheme`.

#### 3. Fastfetch

```bash
# Install Fastfetch
# Fedora / RHEL-based
sudo dnf install fastfetch

# Arch / Arch-based
sudo pacman -S fastfetch
# If it is not in your repos (older mirrors / AUR-only setups):
#   yay -S fastfetch

# openSUSE / SUSE
sudo zypper install fastfetch

# Alpine
sudo apk add fastfetch

# Void
sudo xbps-install -y fastfetch

# Gentoo
sudo emerge --noreplace --quiet app-misc/fastfetch

# Solus
sudo eopkg install fastfetch

# NixOS
#   environment.systemPackages = with pkgs; [ fastfetch ];

# Ubuntu / Debian / Kali
curl -sL https://github.com/fastfetch-cli/fastfetch/releases/latest/download/fastfetch-linux-amd64.deb -o /tmp/fastfetch.deb
sudo apt install -y /tmp/fastfetch.deb

# Copy config files
mkdir -p ~/.config/fastfetch
cp config.jsonc ~/.config/fastfetch/
cp config-startup.jsonc ~/.config/fastfetch
cp bat.txt ~/.config/fastfetch
```

> Both configs use the Darky bat logo (`bat.txt`): `config.jsonc` defines
> `"type": "file"` with `"source": "~/.config/fastfetch/bat.txt"`, and
> `config-startup.jsonc` points at the same file. The distro logo is never used
> automatically.
>
> The colours follow the theme you pick — for **all eight themes**, including
> blue. There is one accent colour per theme (`DARKY_ACCENT` in
> `set_theme_palette`) and the installer derives a 15-step ramp from it:
>
> - **Host** (top) is the palest tint — for dark themes the accent mixed 68%
>   toward white, for light themes toward black (45% / 25% for the two lighter
>   steps) so it stays readable on a bright background.
> - Each following module gets a slightly stronger shade; the order is exactly
>   the order the modules appear (Host → OS → Kernel → … → Swap → **Disk**).
> - **Disk** (bottom) is the pure accent itself, the most vivid key.
>
> The title's user name is a lighter tint, the `@` separator a dimmed accent
> (mixed toward the background), and the bat logo in `config-startup.jsonc`
> uses the accent. Everything is true-colour
> (`\u001b[38;2;r;g;bm`). The shipped `config.jsonc` is a neutral template
> (one unique grey code per module), so re-running with another theme always
> replaces the whole ramp instead of leaving a mix of old colours.

#### 4. Starship

```bash
# Install (All distros)
curl -sS https://starship.rs/install.sh | sh

# Arch / Arch-based (alternative)
sudo pacman -S starship

# NixOS
#   environment.systemPackages = with pkgs; [ starship ];

# Copy config
cp starship.toml ~/.config/starship.toml
# All eight palettes ship in the file; pick the active one (blue is default):
# sed -i 's/^palette = .*/palette = "darky-purple"/' ~/.config/starship.toml
# Light variants are named darky-blue-light, darky-orange-light, ...
# The installer also swaps the text symbols for Nerd Font icons when the font
# is installed (run it again or edit the `symbol` lines by hand).

# For Zsh
echo 'eval "$(starship init zsh)"' >> ~/.zshrc

# For Bash
echo 'eval "$(starship init bash)"' >> ~/.bashrc

# For Fish
echo 'starship init fish | source' >> ~/.config/fish/config.fish
```

> `install.sh` installs the prompt in three steps: your distro package (through
> whichever native manager is detected), then the official `starship.rs`
> script, and finally the official GitHub release binary (installed to
> `~/.local/bin` when no package exists). On NixOS none of that runs — the
> script only names `pkgs.starship` and copies the config, since packages there
> are declarative. The init line is added to the right file per shell —
> `~/.bashrc`, `~/.zshrc`, or `~/.config/fish/config.fish`.

### Hyprland notes

Hyprland works out of the box — the installer detects it and skips the KDE-only
parts instead of failing on them:

- **Terminal theme**: applied to every installed emulator, independent of the
  desktop (Konsole's default-profile step runs wherever Konsole is installed).
- **Rounded corners + glass**: Hyprland has them built in. The installer writes
  `~/.config/hypr/darky.conf` with `decoration { rounding = 10; blur { enabled =
  true; size = 8; passes = 2 } }`, an opacity rule for terminals without native
  transparency, and sources it from `hyprland.conf`. No extra KWin effect or
  repository is involved.
- **Font**: JetBrains Mono is installed system-wide via `fc-list`, and each
  terminal's own config gets `font_family JetBrains Mono` / `normal = { family = ... }`.
- **Fish**: if you pick Fish, `starship init fish`, the fastfetch startup line
  and the empty `fish_greeting` line are written to
  `~/.config/fish/config.fish` (not to `.bashrc`).
- If you use a different compositor, everything except the rounding step still applies.

```bash
# What gets added to ~/.config/hypr/darky.conf
$terminal = kitty
decoration {
    rounding = 10
    blur {
        enabled = true
        size = 8
        passes = 2
    }
}
windowrule = opacity 0.88 0.90, class:^(xterm|XTerm|urxvt|URxvt|st|st-256color|gnome-terminal-server|org\.gnome\.Terminal)$
```

### ml4w dotfiles (Hyprland) notes

The [ml4w dotfiles](https://github.com/mylinuxforwork/dotfiles) override a few
things, so the installer handles them explicitly:

- **Fastfetch logo**: ml4w runs bare `fastfetch` from `~/.config/bashrc/30-autostart`,
  which reads `~/.config/fastfetch/config.jsonc` — not `config-startup.jsonc`.
  The installer backs that file up and rewrites its logo `source` to `bat.txt`,
  so the Darky bat shows up instead of the ml4w logo. The same step recolours
  the file for the theme you picked.
- **Shell**: `chsh` only takes effect on the next login, and ml4w opens the
  terminal through `~/.config/ml4w/settings/terminal.sh` (usually just `kitty`).
  The installer rewrites it to `kitty -e zsh` (backup kept) and adds a
  `~/.config/bashrc/99-darky-shell` bridge that `exec`s your chosen shell, so
  Zsh is active immediately without logging out.
- Both files are restored by `uninstall.sh`.

### Switching shells without losing your setup

When you pick a different shell than the one you are currently using, Darky asks
whether to carry your personal settings over:

```
━━━ Shell config migration ━━━
  Switching from Bash to Zsh.
  Found 12 personal line(s) in ~/.bashrc
  (aliases, environment variables, PATH changes, functions...)

  Copy your bash settings into zsh? [y/N]
```

- **Same shell = no question.** If you are already on Bash and pick Bash, nothing
  is asked and nothing is touched — there is nothing to move.
- **What gets copied**: aliases, `export`/`set -gx` variables, `PATH` changes,
  functions and comments. Darky's own lines (starship, fastfetch, the bridge) are
  filtered out so they never get duplicated.
- **What gets converted**: Bash ↔ Zsh copy verbatim (compatible syntax). Bash ↔
  Fish are translated (`export X=y` → `set -gx X y`, `$(cmd)` → `(cmd)`,
  `alias x='y'` → `alias x 'y'`). Anything that cannot be translated safely is
  kept as `# [Darky] needs manual port: ...` so you never silently lose a line.
- **ssh / gpg agent**: a shell switch normally kills `SSH_AUTH_SOCK`, which is why
  GPG/YubiKey fingerprints seem to "disappear". Darky adds a small block that
  re-attaches gpg-agent (or starts ssh-agent) on every new shell.
- **Stale optional hooks stay quiet**: if the active Zsh/Bash rc contains an
  unguarded `eval "$(zoxide init zsh)"` (or `bash`/`source <(...)` variant),
  Darky wraps it in `command -v zoxide >/dev/null 2>&1 && ...`. If zoxide is
  still installed nothing changes; if it was removed, the line is skipped
  instead of triggering Fedora's PackageKit "install zoxide?" prompt in every
  new terminal. `uninstall.sh` restores the original line.
- **Nothing is overwritten silently**: the target rc is backed up to
  `<rc>.darky-backup`, and `uninstall.sh` restores it.

### Your previous terminal is saved and restored

Before Darky themes anything, `install.sh` records how your terminal was set up
in `~/.config/darky-backup/terminal-state` (plus copies of the config files it is
about to change):

- which emulator you were actually using (detected from the parent process,
  `$TERMINAL` or the desktop default),
- the Konsole default profile that was active,
- the ml4w `terminal.sh` launcher, if you have one,
- and, for settings-daemon terminals, the pre-Darky values in
  `~/.config/darky-backup/terminal-extras`: BlackBox
  `theme-dark`/`theme-light`/`opacity`, the Tilix profile colours and
  transparency, the GNOME Terminal default profile, the XFCE4-terminal
  `xfconf` colours plus background mode/darkness, a copy of Terminator's config
  (or a note that Darky created it), and KWin's previous blur-plugin state.

`uninstall.sh` puts all of it back — config files, Konsole default profile, the
ml4w launcher and the gsettings/dconf/xfconf values — and reopens the emulator
you had before. The saved state is only deleted after a successful restore; if
you skip the restore step it is kept so you can run the uninstaller again later.

Your colours are saved separately too (`~/.config/darky-backup/terminal-themes/`),
so during the restore step you can choose **"colours only"** — your old theme comes
back while the rest of the config stays as it is.

### Uninstalling

```bash
./uninstall.sh                 # remove Darky, then restore your previous terminal
./uninstall.sh --restore-only  # put the previous terminal back, remove nothing
./uninstall.sh --help          # usage
```

`--restore-only` is handy if you want your old terminal back but keep Darky's
fastfetch/starship setup. It never deletes anything.

Uninstalling also stops the desktop light/dark watcher (KDE Plasma, GNOME or
XFCE), removes `~/.config/autostart/darky-lightdark.desktop`,
`~/.local/bin/darky`, `~/.local/bin/darky-terminal`, the Darky Terminal desktop
entry/icons and `~/.config/darky-terminal/config.json` (restoring a previous
backup if one exists), `~/.local/share/darky` (including the downloaded zsh
plugins) and the `# Darky` lines from your shell rc files — including the
fastfetch/starship/PATH lines, zsh plugin lines and the Fish greeting line,
even when no shell migration happened. System packages and the user-local Nerd
Font in `~/.local/share/fonts/JetBrainsMonoNerdFont` are kept, so you can delete
that folder yourself if you don't want the font anymore. On Gentoo package names
are translated to their atoms when removing packages.

### Arch notes

- Everything works on Arch. Rounded corners use the rounding that ships with
  Plasma/Breeze, so no AUR package or extra repository is needed.
- The installer uses `pacman -S --needed --noconfirm` and refreshes the database
  (`pacman -Sy`) automatically if a package is not found.
- Prefer a full system upgrade before installing: `sudo pacman -Syu`

### NixOS notes

NixOS is supported without fighting its model: the installer never touches
`/etc` and never installs a package. Everything it writes lives under `$HOME`
(terminal configs, Konsole scheme, fastfetch, Starship, font), so the whole run
works without root.

- **Packages stay declarative.** `fastfetch`, `starship`, `zsh`/`fish` and `git`
  are not installed by the script. Whatever is missing is collected and printed
  once at the end as a ready-to-paste block:

  ```nix
  environment.systemPackages = with pkgs; [
    fastfetch
    starship
  ];
  ```

  Add it to `configuration.nix` (or `home.packages` with Home Manager) and run
  `sudo nixos-rebuild switch`.
- **Login shell** is not changed with `chsh` (NixOS generates `/etc/passwd` and
  keeps `/etc/shells` in the store). The installer prints the two lines instead:
  `programs.zsh.enable = true;` and `users.users.<name>.shell = pkgs.zsh;`.
  The terminal theme still applies right away; only the login shell waits for
  the rebuild.
- **JetBrains Mono** is installed user-locally into `~/.local/share/fonts`, which
  fontconfig reads on NixOS, so no rebuild is needed. If `curl`/`unzip` are
  missing, the script points at `fonts.packages = with pkgs; [ jetbrains-mono ];`
  instead.
- **Home Manager**: a `home-manager switch` can overwrite files it manages
  (`~/.zshrc`, `starship.toml`, terminal configs). Either move the Darky lines
  into `home.file`/`programs.*.extraConfig`, or keep those files unmanaged.
- **Uninstall** never removes packages either — it tells you which attributes to
  drop from `configuration.nix`.

### Failure behaviour (nothing aborts the run)

Neither `install.sh` nor `uninstall.sh` uses `set -e`. Every step is optional and
wrapped so that a failure only prints a `[WARN]` line and the run continues:

- a package missing from the repo, a mirror down, no network, `chsh` denied,
  a config file that cannot be written — all warn and move on;
- each package install retries once after refreshing the package metadata
  (`pacman -Sy`, `dnf makecache --refresh`, `apt update`, `zypper refresh`,
  `apk update`, `xbps-install -Sy`, `emaint --auto sync`, `eopkg update-repo`)
  before giving up on that package (NixOS installs nothing, so there is nothing
  to retry there);
- if your chosen shell cannot be installed, the installer falls back to Bash
  instead of stopping;
- the only hard stops are an unsupported distro (obscure systems such as Qubes
  OS are not classified), a failed `git clone`, and a missing `git` binary,
  because nothing else can work without them;
- no prompt can trap you in a loop: every question accepts `y`/`n`/empty and
  returns to the caller.

## Tests and CI

Everything can be verified headlessly, without root, without touching your real
`$HOME`, and without a network:

```bash
bash tests/run.sh
```

- **`tests/fakebin/`** — fake terminals (Konsole, Kitty, Alacritty, WezTerm,
  Foot, Ghostty, BlackBox, Tilix, GNOME Terminal, XFCE4-terminal, Terminator,
  Xterm/urxvt/st) and fake desktop tools (`gsettings`, `dconf`, `xfconf-query`,
  `hyprctl`, `kwriteconfig`/`kreadconfig`).
- **`tests/fixtures/`** — `os-release` fixtures for every supported distro
  family and a package-manager expectation table (`matrix.tsv`).
- Individual suites: `test-desktop.sh` (desktop detection, GNOME/XFCE/Plasma
  light/dark, watcher + `darky theme auto`), `test-distros.sh` (detection and
  install/remove dispatch for pacman, dnf, apt, zypper, apk, xbps, emerge,
  eopkg and NixOS), `test-fish.sh` (greeting suppression, syntax, uninstall
  cleanup), `test-matrix.sh` (desktop × terminal matrix), plus
  `test-install-glass.sh`, `test-kwin.sh`, `test-hypr.sh`, `test-retheme.sh`,
  `test-uninstall-glass.sh`, `test-zoxide-guard.sh` and
  `test-terminal-config.sh` (installer presets, config merge/retheme and
  Darky Terminal app install/uninstall).

[`.github/workflows/tests.yml`](.github/workflows/tests.yml) runs on every push
and pull request:

1. `bash -n` and ShellCheck on the scripts;
2. the full headless suite on Ubuntu;
3. a desktop × terminal matrix job for KDE, GNOME, XFCE and Hyprland with
   representative terminals for each;
4. distro-container checks (Ubuntu 24.04, Debian 12, Fedora, Arch, openSUSE
   Tumbleweed, Alpine and Void) that run the syntax check and
   `tests/test-distros.sh`, verifying distro detection against the container's
   real `/etc/os-release` in addition to the fixture table;
5. a `Darky Terminal` job that installs the Tauri Linux dependencies, runs the
   Rust core tests, builds the Vite/TypeScript frontend and compiles the Tauri
   app with `tauri build --no-bundle`.

The matrix is easy to run for a single combo while debugging:

```bash
DARKY_TEST_DESKTOP=gnome DARKY_TEST_TERMINALS="gnome-terminal kitty" \
  bash tests/test-matrix.sh
DARKY_EXPECT_PM=apt bash tests/test-distros.sh
```

## License

MIT
