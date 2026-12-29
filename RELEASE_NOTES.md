# Darky 0.5.1 — security hardening and package cleanup

Darky 0.5.1 is a native Linux terminal emulator written in Rust with a custom
`wgpu`/`glyphon` renderer and a full VT emulator. This release hardens the
terminal, configuration and legacy installers, tightens the supply chain and
drops the Void Linux (`xbps`) and Solus (`eopkg`) package targets.

## Highlights

- Hardened terminal and inline-graphics parsing with bounded OSC/DCS/APC
  payloads, opt-in OSC 52 clipboard writes, filtered OSC 8 links and new
  escape-sequence, reflow, algorithmic and fuzz regression suites.
- Hardened PTY lifecycle and search/scrollback limits, preserved config
  compatibility with atomic unknown-key-safe writes, and tightened the legacy
  installer's archive verification and log redaction.
- Updated compatible dependencies (`png 0.18`, `resvg 0.51`, `pollster 1.0`,
  `base64 0.23`, `libc`) and adapted SVG/png handling; `wgpu`/`naga` remain on
  `30` for `glyphon 0.12` compatibility.
- Added CodeQL, Scorecard, Dependabot, dependency-review, `cargo audit`/`cargo
  deny` supply-chain checks, pinned GitHub Actions, a deterministic CycloneDX
  SBOM, build provenance attestations and ELF hardening verification.
- Removed Void Linux `xbps` and Solus `eopkg` packaging, installer dispatch,
  CI container coverage, test fixtures and documentation references. Release
  builds now ship eight package formats for `x86_64` and `aarch64`.

## Release assets

- `x86_64` and `aarch64` builds for Debian `.deb`, Fedora/RHEL/openSUSE
  `.rpm`, Arch `.pkg.tar.zst`, Alpine `.apk`, Gentoo `.gpkg.tar`, Nix `.nar`,
  AppImage and portable tarball
- `SHA256SUMS` for every asset and a CycloneDX `sbom-rust.cdx.json`

## Requirements

- A Wayland or X11 desktop session with Vulkan or OpenGL/EGL (Mesa llvmpipe
  works for software compositing)
- A monospace font (JetBrains Mono or the system monospace family)
