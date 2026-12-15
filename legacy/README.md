# Legacy Darky shell themes

This directory preserves the original Darky shell-theme ecosystem: Starship,
Fastfetch, bat, terminal profiles (kitty, Alacritty, WezTerm, Ghostty, Foot,
Konsole, GNOME Terminal, XFCE Terminal, …), zsh plugins and desktop light/dark
helpers.

The product at the repository root is the standalone Darky terminal app. The
legacy installer is kept separate so both can coexist:

```bash
bash legacy/install.sh --theme purple --preset glass
bash legacy/install.sh --retheme
bash legacy/uninstall.sh
```

It writes `~/.config/darky/config.json`, which the Darky app reads on launch,
and installs its own theme switcher as **`darky-theme`**:

```bash
darky-theme list
darky-theme theme purple
darky-theme theme light
darky-theme auto on
```

`~/.local/bin/darky` stays reserved for the terminal app. If an older legacy
install left a shell wrapper at that path, re-running `legacy/install.sh`
removes only that wrapper and preserves the app binary. Likewise,
`legacy/uninstall.sh` removes `darky-theme` and the legacy snapshot in
`~/.local/share/darky`; removing the app is handled separately by
`scripts/uninstall.sh`.

The headless tests under `tests/` exercise the legacy installer with a
throwaway `$HOME` and fake desktop tools. Never run the legacy scripts against
a real home directory from tests.
