# Darky 0.4.0 — native Linux desktop terminal

Darky 0.4.0 is a native Linux terminal emulator written in Rust with a custom
`wgpu`/`glyphon` renderer and a Kitty-parity VT emulator. It ships twelve
colour palettes across six colour families with Light, Dark and Follow system
appearance modes, three surface presets, Breeze-style vector window controls,
tabs that follow the shell's working directory, configurable typography,
split panes, scrollback search, a command palette, session restore, drag and
drop, an unsafe-paste guard and English/Persian localization with RTL layout.

## Release assets

- `x86_64` and `aarch64` builds for Debian `.deb`, Fedora/RHEL/openSUSE
  `.rpm`, Arch `.pkg.tar.zst`, Alpine `.apk`, Void `.xbps`, Gentoo `.gpkg.tar`,
  Solus `.eopkg`, Nix `.nar`, AppImage and portable tarball
- `SHA256SUMS` for every asset

## Requirements

- A Wayland or X11 desktop session with Vulkan or OpenGL/EGL (Mesa llvmpipe
  works for software compositing)
- A monospace font (JetBrains Mono or the system monospace family)
