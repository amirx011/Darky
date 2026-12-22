# Darky 0.4.2 — readable light themes and the bat banner

Darky 0.4.2 is a native Linux terminal emulator written in Rust with a custom
`wgpu`/`glyphon` renderer and a full VT emulator. This release fixes light
theme readability and restores Darky's own startup banner art.

## Highlights

- Darkened the ANSI palettes of all six light colour families so every
  foreground colour reaches at least 4.5:1 contrast on the light background,
  including `palette[7]`, `palette[8]` and the cursor/accent tones.
- Matched the light Konsole colour schemes to the new palettes so exported
  themes, the emulator and the legacy installer stay in sync.
- Made the Starship prompt palettes follow the resolved theme and light/dark
  mode, so light sessions get readable prompt colours instead of dark ones.
- Restored Darky's bat logo in the startup banner: managed Fastfetch configs
  now render `~/.config/fastfetch/bat.txt` instead of the OS/distribution
  logo, and a missing logo file is recreated by the app, the legacy retheme
  flow and the installer.
- Re-synchronised managed Fastfetch and Starship files whenever the theme or
  mode changes, while leaving custom user configuration untouched.
- Added regression tests for light palette contrast, Starship mode sync,
  Fastfetch bat/light output and the shell-level banner path.

## Release assets

- `x86_64` and `aarch64` builds for Debian `.deb`, Fedora/RHEL/openSUSE
  `.rpm`, Arch `.pkg.tar.zst`, Alpine `.apk`, Void `.xbps`, Gentoo `.gpkg.tar`,
  Solus `.eopkg`, Nix `.nar`, AppImage and portable tarball
- `SHA256SUMS` for every asset

## Requirements

- A Wayland or X11 desktop session with Vulkan or OpenGL/EGL (Mesa llvmpipe
  works for software compositing)
- A monospace font (JetBrains Mono or the system monospace family)
