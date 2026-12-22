# Darky 0.4.3 — legacy-only startup banner and interactive install

Darky 0.4.3 is a native Linux terminal emulator written in Rust with a custom
`wgpu`/`glyphon` renderer and a full VT emulator. This release moves the
Fastfetch startup banner out of the app into the legacy installer and makes
the installer's colour picker always available interactively.

## Highlights

- Removed the built-in startup banner from the Darky app: no `showBanner` /
  `show_banner` option, no Settings toggle and no automatic `fastfetch`
  injection into new tabs. Existing keys are ignored and dropped from the
  rendered config.
- Kept the startup banner in `darky-legacy` as an explicit opt-in: the
  installer asks before wiring the shell-rc line (or accepts
  `--startup-banner` / `--no-startup-banner`), and `darky-theme banner
  on|off|status` toggles it later. It still renders Darky's bat logo from
  `~/.config/fastfetch/bat.txt`.
- Interactive installs now always prompt for the colour family and surface
  preset even when `--theme` / `--preset` are passed; the flag values become
  the defaults, so Enter keeps them and typing another choice switches theme.
  Non-interactive installs keep using the flags directly.
- Left `config-startup.jsonc` untouched during app theme sync while the
  legacy retheme and uninstall flows keep managing it.
- Added regression tests for the interactive picker, banner opt-in flags and
  `darky-theme banner` toggling.

## Release assets

- `x86_64` and `aarch64` builds for Debian `.deb`, Fedora/RHEL/openSUSE
  `.rpm`, Arch `.pkg.tar.zst`, Alpine `.apk`, Void `.xbps`, Gentoo `.gpkg.tar`,
  Solus `.eopkg`, Nix `.nar`, AppImage and portable tarball
- `SHA256SUMS` for every asset

## Requirements

- A Wayland or X11 desktop session with Vulkan or OpenGL/EGL (Mesa llvmpipe
  works for software compositing)
- A monospace font (JetBrains Mono or the system monospace family)
