# Agent guide

Darky is a standalone, original Linux terminal emulator written in Rust. Keep
it independent and clean-room: never copy code from other terminals or
open-source projects, even permissively licensed ones. Study only public
specifications and high-level architecture; every implementation must be our
own design and code. Do not introduce Tauri, WebKit, xterm.js or Node tooling.

Before changing the emulator, renderer, app, protocols, packaging or release
workflow, read [`docs/DARKY-SKILL.md`](docs/DARKY-SKILL.md) and
[`DESIGN.md`](DESIGN.md). Keep the UI/config contract and terminal protocol
behaviour intact, add regression tests for fixes, and never run the legacy
installer against a real `$HOME`.

Verify changes with:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo build --release --locked -p darky-legacy
bash tests/run.sh
```

Project map: `crates/darky-app` (winit UI/input), `crates/darky-term` (VT
emulator), `crates/darky-render` (wgpu/glyphon renderer and themes),
`crates/darky-core` (PTY/config), `crates/darky-legacy` (theme installer),
`packaging/` and `tests/` (packaging tools and headless tests).
