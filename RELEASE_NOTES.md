# Darky 0.4.1 — stability and installer hardening

Darky 0.4.1 is a native Linux terminal emulator written in Rust with a custom
`wgpu`/`glyphon` renderer and a full VT emulator. This release focuses on
reliability across the emulator, the legacy theme installer and the release
tooling while keeping the existing UI and configuration contracts.

## Highlights

- Hardened terminal parsing, scroll regions, inline graphics placement limits,
  wide-cell updates and OSC/color handling with regression coverage.
- Added adaptive scroll speed and a draggable scrollbar.
- Made legacy theme setup and restore atomic, symlink-aware and safe around
  CRLF files, inline comments and user-owned configuration.
- Updated Alacritty, Terminator, Foot, Ghostty, WezTerm and Hyprland handling
  to edit and clean only exact Darky entries.
- Fixed XBPS package detection, Fastfetch ownership restore, colour-only
  restore and native/Flatpak BlackBox relaunch.
- Hardened packaging scripts: staged version bumps with release history,
  fresh-artifact-only `SHA256SUMS`, atomic desktop entries and symlink-safe
  uninstallers.

## Release assets

- `x86_64` and `aarch64` builds for Debian `.deb`, Fedora/RHEL/openSUSE
  `.rpm`, Arch `.pkg.tar.zst`, Alpine `.apk`, Void `.xbps`, Gentoo `.gpkg.tar`,
  Solus `.eopkg`, Nix `.nar`, AppImage and portable tarball
- `SHA256SUMS` for every asset

## Requirements

- A Wayland or X11 desktop session with Vulkan or OpenGL/EGL (Mesa llvmpipe
  works for software compositing)
- A monospace font (JetBrains Mono or the system monospace family)
