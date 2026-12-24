# Legacy Darky shell themes (Rust)

This directory contains the original Darky shell-theme assets: Starship,
Fastfetch, terminal profiles (Alacritty, WezTerm, Ghostty, Foot,
Konsole, GNOME Terminal, XFCE Terminal, …), colour schemes and templates.

The legacy installer, uninstaller, state backup module and `darky-theme`
switcher were originally shell scripts. They are now implemented in Rust in
[`crates/darky-legacy`](../crates/darky-legacy) while the assets stay here.

## Build

```bash
cargo build --release --manifest-path crates/darky-legacy/Cargo.toml
# binary: crates/darky-legacy/target/release/darky-legacy
```

Run it directly through Cargo:

```bash
cargo run --manifest-path crates/darky-legacy/Cargo.toml -- install
cargo run --manifest-path crates/darky-legacy/Cargo.toml -- install --retheme --theme teal
cargo run --manifest-path crates/darky-legacy/Cargo.toml -- uninstall
```

Interactive installs always prompt for the colour family, the surface preset
and whether to enable the opt-in Fastfetch startup banner
(`fastfetch --config ~/.config/fastfetch/config-startup.jsonc` in the shell
rc, using the normal Fastfetch logo for the detected Linux distribution,
tinted with the Darky theme). Any `--theme`, `--preset` or `--startup-banner`
flag pre-fills the prompt default; for scripted (non-interactive) installs
the flags are used directly. The startup banner can also be toggled later with
`darky-theme banner on|off|status`.

Or install the binary on your `PATH`:

```bash
cargo install --path crates/darky-legacy
darky-legacy install
darky-legacy uninstall
```

The product at the repository root is the standalone Darky terminal app. The
legacy stack is kept separate so both can coexist.

## Installed files and commands

The installer writes `~/.config/darky/config.json`, which the Darky app reads
on launch, and installs its own Rust binary as **`darky-theme`**:

```bash
darky-theme list
darky-theme theme teal
darky-theme theme teal-light
darky-theme theme light
darky-theme auto on
darky-theme banner on
```

Six colour families are supported (`blue`, `orange`, `purple`, `green`,
`teal`, `rose`), each with a `-light` variant. The installer and
`darky-theme auto` work across desktops: KDE uses KWin/KConfig, GNOME-like
desktops use `gsettings`, XFCE uses `xfconf`, and other sessions fall back to
GTK settings and any available XDG settings provider.

`darky-theme` is a copy of the compiled `darky-legacy` binary; it dispatches
on its argv0. The background light/dark watcher also lives in the same binary
(`darky-theme watch`).

`~/.local/bin/darky` stays reserved for the terminal app. If an older legacy
install left a shell wrapper at that path, re-running the installer removes
only that wrapper and preserves the app binary. Likewise, the uninstaller
removes `darky-theme` and the legacy theme files while removing the terminal
app is handled separately by `scripts/uninstall.sh`.

The headless tests under `tests/` exercise the Rust legacy implementation with
a throwaway `$HOME` and fake desktop tools. Never run the installer or
uninstaller against a real home directory from tests.
