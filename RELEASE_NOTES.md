# Darky 0.5.0 — terminal, renderer and installer hardening

Darky 0.5.0 is a native Linux terminal emulator written in Rust with a custom
`wgpu`/`glyphon` renderer and a full VT emulator. This release focuses on
terminal and renderer correctness, security hardening, RTL/UI polish and
reliable packaging.

## Highlights

- Fixed quad border anti-aliasing and premultiplied/post-multiplied alpha
  compositing, and added headless WGSL shader validation tests with `naga`.
- Corrected VT behaviour across inline graphics, scrollback trimming on
  resize, cursor margins, mouse-mode isolation, malformed SGR colours,
  Kitty disambiguate-only `Shift+Space`, and `CSI 3 J` tab selection clearing.
- Hardened the emulator against hostile escape sequences with bounded
  OSC/DCS/APC payloads, rejected OSC 52 clipboard reads, opt-in clipboard
  writes and filtered OSC 8 links. Added security regression suites and
  fuzz targets for the terminal, inline graphics and config parser.
- Improved RTL and Persian UI behaviour: same-style RTL phrases stay together
  without merging tabular gaps, tabs search and paste dialogs mirror correctly,
  the active tab stays visible, and `Ctrl`/`Alt` use physical keys on
  non-Latin layouts.
- Fixed UI layering and layout: tooltips and toasts render on the top overlay
  layer, background hover is suppressed under modals, dropdowns clamp and
  scroll inside small viewports, the command palette reserves footer space,
  IME preedit and underline cursor placement are corrected, and Aurorae
  sprite windows no longer get a duplicate fallback hover circle.
- Hardened the legacy installer: Starship archives are verified for checksum,
  exact regular-file entry and rejection of traversal/symlinks before
  extraction; user account names and Tilix profile UUIDs are omitted from
  installer logs; light-theme sync writes an explicit mode to `config.json`
  and `darky.conf` while preserving unknown keys; NixOS shell guidance uses a
  username placeholder.
- Improved process and config reliability: PTY process groups are terminated
  and reaped with exit-status waiting, config writes remain atomic with
  unknown-key preservation, and KDE/portal light-preference detection
  short-circuits correctly.
- Expanded CI and QA with CodeQL `security-and-quality` analysis, a
  formatting/Clippy/workspace-test fast gate, `cargo audit` and `cargo deny`
  supply-chain checks, a nightly Miri/ASan/TSan workflow, shell integration
  suites, headless UI regression tests and fuzzing targets.
- Fixed release automation so `scripts/bump-version.sh` also updates the
  `darky-legacy` dev dependency, keeping manifests, lockfile and packaging
  metadata in sync for 0.5.0.

## Release assets

- `x86_64` and `aarch64` builds for Debian `.deb`, Fedora/RHEL/openSUSE
  `.rpm`, Arch `.pkg.tar.zst`, Alpine `.apk`, Void `.xbps`, Gentoo `.gpkg.tar`,
  Solus `.eopkg`, Nix `.nar`, AppImage and portable tarball
- `SHA256SUMS` for every asset

## Requirements

- A Wayland or X11 desktop session with Vulkan or OpenGL/EGL (Mesa llvmpipe
  works for software compositing)
- A monospace font (JetBrains Mono or the system monospace family)
