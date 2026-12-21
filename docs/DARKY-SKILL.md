---
name: darky-terminal-engineering
description: >
  Engineering guide, architecture contract and bug catalog for the Darky
  terminal. Read before changing the emulator, renderer, panes or
  protocols, and run the done checklist after every change.
metadata:
  project: Darky
  version: 0.4.0
  head_commit: 9d21ecd
  updated: 2026-12-20
---

# Darky — engineering skill, architecture and work report

This document keeps three things together:

1. **Work report** for the three review stages after 0.2.1 (bugs,
   performance, features).
2. **Current architecture and structure** of the code, data flow and the
   invariants that must never break.
3. **Bug catalog and guards** as an actionable skill: every case that used
   to be broken and the rule that now prevents it from coming back.

> **Before any change:** read "Non-negotiable rules" and "Coordinate model".
> **After any change:** complete the "Definition of done" checklist.

---

## 1. Non-negotiable rules

- **No copying code.** Do not copy code from any other terminal or
  open-source project, even permissively licensed ones. You may only study
  the structure and architecture (for example alacritty, wezterm, ghostty) to
  learn from it. Every implementation must be our own design and code.
- **No browser engine.** Never take code from Servo/WebRender/Blitz/Chromium
  or Firefox.
- **Licences:** permissive licences only (MIT / Apache-2.0 / BSD / ISC /
  Zlib / BSL-1.0 / Unicode). `deny.toml` and `cargo deny` are the reference.
- **Keep the UI contract:** English default and LTR; RTL only for locales
  starting with `fa`. Window opens at 980x620 with a 640x400 minimum. Tab
  title = CWD basename, tooltip = full path. Themes, fonts and cursor shape
  must not regress.
- **Appearance mode and colour are separate:** `config.theme` stores one of
  the six base colour families (`blue`, `orange`, `purple`, `green`, `teal`,
  `rose`) and `config.mode` stores `dark`, `light` or `system`. Never persist
  a `-light` id from the settings UI. Resolve the active table through
  `theme::resolve_theme(presets, theme, mode, system_light)` and swatches
  through `theme::theme_for_color`; old `-light` configs migrate on load.
  Fresh defaults use `mode: "system"`; a config without `mode` keeps its old
  brightness. Unknown system preference falls back to dark.
- **Window controls follow the active desktop decoration.** On KDE the
  titlebar buttons belong to the window decoration, not the icon theme:
  `icons.rs` reads `kwinrc` `[org.kde.kdecoration2]`/`[org.kde.kdecoration3]`.
  Aurorae themes load their `minimize`/`maximize`/`restore`/`close`
  SVG/PNG assets from the user or system Aurora theme directory; Breeze,
  Vinyl and other C++ decorations paint their own vector buttons, so Darky
  uses the matching built-in 18-unit symbol geometry inside a 20-unit button
  (chevron down minimise, chevron up maximise, diamond when maximized, X
  close), 1.01-unit stroke, `0.9 * button` hover circle, `fg` hover fill and
  `#DA4453` close hover with the glyph knocked out. On non-KDE desktops
  (GTK/GNOME) the active icon theme is resolved from `DARKY_ICON_THEME`
  (test override), `kdeglobals` `[Icons] Theme`, `gsettings ... icon-theme`,
  then GTK `settings.ini`; it walks `Inherits=` chains across XDG icon dirs
  and prefers 22 px non-symbolic action SVGs (`window-minimize`,
  `window-maximize`, `window-restore`, `window-close`, with `-symbolic`
  fallback). SVGs are rasterized with `resvg`, PNGs decoded in-process;
  monochrome glyphs are tinted to the resolved theme foreground (hover
  variants use the page background) while multicolour icons keep their own
  pixels; missing icons use the same vector fallback.
- **Terminal output is untrusted input.** Every new escape sequence needs a
  regression/fuzz test; clamp lengths, memory and coordinates.
- **Paste safety:** clipboard text is normalized before sending; `ESC` and
  control characters must not be able to escape a bracketed paste.
- **Atomic file writes:** config and darky.conf are saved with tmp + rename;
  unknown config keys are preserved.
- **Never run the legacy installer on a real `$HOME`.** Tests must use a
  temporary HOME.
- **VERSION and tags:** version changes only through
  `scripts/bump-version.sh`. Tag/release only when `VERSION` matches every
  manifest. Never overwrite an existing GitHub Release.
- **Packaging and release workflow:** only `x86_64` and `aarch64`
  are supported targets; all ten package formats, the new distro definitions
  and version checksums go through `packaging/build-packages.sh`. Release
  publishing runs only on `v*` tag pushes and `workflow_dispatch` — never add
  a `main` push trigger, and keep the refuse-existing-release guard.
- **Commits:** author `amirx011 <amirx011@users.noreply.github.com>`, target
  `origin main` at `https://github.com/amirx011/Darky.git`.

---

## 2. Big picture and data flow

```text
keyboard / IME / mouse / DnD
        |
        v
darky-app  (winit)  -- encode_key / mouse_report / paste --> darky-core::pty --> shell
        |                                                        |
        |  PTY events (Data/Exit/Error) <------------------------+
        v
darky-term::Terminal::feed(bytes)
        |  grid + scrollback + marks + inline graphics
        v
darky-app::draw  ->  Scene (quads / texts / images / ui_quads / ui_texts / overlays / overlay_texts)
        |
        v
darky-render::Renderer  ->  offscreen texture  ->  composite  ->  swapchain
```

Key point: **UI and terminal content are separate layers.** Terminal text is
drawn in pass one; UI quads/text and then overlay quads/text are drawn in
pass two, so settings, menus and modals never end up underneath terminal text
or underneath earlier UI text.

---

## 3. Current project structure

```text
Darky/
├── Cargo.toml                  workspace (resolver 2)
├── Cargo.lock
├── VERSION                     "0.4.0"
├── deny.toml                   licence/source policy
├── README.md                   overview, install, configuration, shortcuts
├── RELEASE_NOTES.md            current release and migration/rewrite notice
├── DESIGN.md                   renderer decisions and roadmap
├── points.md                   developer notes
├── docs/
│   ├── DARKY-SKILL.md          this document
│   ├── qa/                     VM test campaign archive and evidence
│   └── screenshots/            README images
├── assets/
│   ├── presets.json            themes, fonts, defaults (embedded)
│   ├── icon.svg / mark.svg     unified minimal terminal + bat mark
│   └── icons/                  application icons (generated by scripts/gen-icons.py)
├── crates/
│   ├── darky-app/              winit application (desktop binary)
│   │   └── src/
│   │       ├── lib.rs          ~5k lines: App, panes, input, shell/Starship hooks, tests
│   │       ├── main.rs         thin desktop entry calling darky_app::run_desktop()
│   │       ├── ui.rs           ~3.5k lines: layout, FrameBuilder, hit boxes, settings/dropdowns/modals
│   │       ├── appearance.rs   system light/dark detection (portal, gsettings, kdeglobals) + watcher
│   │       ├── icons.rs        KDE decoration / icon theme resolution, SVG/PNG rasterization and tinting
│   │       ├── integrations.rs shell detection/install (host pkexec/sudo) and atomic Starship palette writer
│   │       └── i18n.rs         ~300 lines: EN/FA strings and palette labels
│   ├── darky-term/             VT emulator
│   │   ├── src/terminal.rs     ~2.7k lines: grid, scrollback, OSC/DCS, marks
│   │   ├── src/parser.rs       UTF-8/VT parser
│   │   ├── src/grid.rs         cells, wide/combining characters
│   │   ├── src/inline_graphics.rs
│   │   ├── src/color.rs
│   │   └── tests/emulator.rs   59 regression tests
│   ├── darky-render/           wgpu + glyphon
│   │   └── src/
│   │       ├── renderer.rs     ~1.3k lines: buffers, three text renderers (terminal/UI/overlay), two passes
│   │       ├── theme.rs        Config, presets, keybindings
│   │       ├── scene.rs        display list
│   │       └── shaders.rs      WGSL
│   ├── darky-core/             PTY and file handling
│   │   └── src/{pty.rs,config.rs}
│   └── darky-legacy/           original theme installer (outside the main UI path)
├── legacy/                     legacy theme/profile/shell files
├── packaging/                  multi-arch deb/rpm/arch/apk/xbps/gpkg/eopkg/nix/appimage/portable
├── scripts/                    bump-version / install / uninstall / gen-icons.py
├── tests/                      distro fixtures, fake binaries, packaging validator and headless tests
└── target/                     build output (never committed)
```

---

## 4. Crate architecture

### 4.1 `darky-term` — emulator

- `Terminal::feed(&[u8])` is the only input; side-channel output is read via
  `take_responses()` and `take_clipboard_requests()`.
- Two screens, `primary` and `alt`; `scrollback` exists only for primary.
- `Line.cells` holds styled cells; a wide character is one styled cell plus
  a spacer cell, combining characters live in `cell.extra`.
- Important state: `scroll_offset` (from the bottom), `scrolled_lines` (total
  lines that left the top of the screen), `prompt_markers` and `shell_marks`
  (absolute), `graphics.placements/images`, `key_stack` (extended keyboard),
  `slrm_enabled/left_margin/right_margin`.
- `searchable_lines()` feeds search; `shell_marks()` feeds OSC 133
  navigation.
- `resize` must adjust `scrolled_lines` on pullback and normalize wide cells.

### 4.2 `darky-render` — renderer

- `Scene` contains `quads`, `texts`, `images`, `images_below`, `ui_quads`,
  `ui_texts`, `overlays` (quads) and `overlay_texts`.
- Rendering targets an offscreen `Rgba8UnormSrgb` texture; two passes:
  1. `Clear`: quads -> negative-z images -> terminal text -> normal images.
  2. `Load`: UI quads -> UI text -> overlay quads (dropdown menus, shell
     modal, rounded window outline) -> overlay text.
  3. Composite onto the swapchain with opacity and rounded corners.
- Three `glyphon::TextRenderer` instances (terminal, UI and overlay) share an
  atlas; using one instance for multiple layers overwrites the vertex buffer.
  Quads in a pass are always drawn before that pass's text, so anything that
  must cover UI text (dropdown labels/background, permission modal) has to
  use the overlay layer (`FrameBuilder::overlay_layer`).
- Persistent growable GPU buffers (`GrowBuffer`) updated with
  `queue.write_buffer`; `len` must be tracked so `slice()` never returns an
  empty range.
- Text shaping cache keyed by `ShapedKey` (content + colour + weight + italic
  + script class + font), with periodic sweep.
- Theme colours are sRGB; quads/images are converted to linear in the
  shader, while `ColorMode::Accurate` expects sRGB glyph input.

### 4.3 `darky-app` — application

- **A tab is a pane group.** Every group owns a `SplitNode` (`Leaf` or
  `Split { axis, ratio }`) and can hold several panes, each with its own PTY.
  The tab bar shows one entry per group.
- `Tab { id, group, terminal, pty, exited, title, cwd, selection }`;
  `group_focus` remembers the active pane of each group.
- `compute_pane_rects` turns the tree into pane rectangles and divider
  handles; `resize_panes` computes cols/rows/cell_px/screen_px per pane and
  updates `TIOCSWINSZ`.
- **Modal input order:**
  shell install prompt (desktop) -> open dropdown menus -> paste modal ->
  palette -> search -> configured shortcuts -> terminal key encoding.
- IME commits follow the same order (no text field exists in settings any
  more; shell selection is button-driven).
- **Two-row top bar:** `topbar_heights(scale)` = `(34, 40) * scale`; the
  titlebar shares the page colour, the toolbar is slightly lighter. Layout,
  drag hit box and tooltips all use the summed `topbar_h`. The title bar shows
  only the bat icon mark (`titlebar_logo_rect`: `(title_h - 6s)` clamped to
  22–30 s, 28 px at 34 px) with no wordmark. Window buttons draw the loaded
  decoration/theme images (`WIN_*_ID` and `WIN_*_HOVER_ID`, availability in
  `ui.window_icons`) or the 20-unit vector button with an 18-unit symbol
  (round caps/joins, 0.9-button hover circle, `#DA4453` close hover and glyph
  knocked out in the page background); buttons sit 4 units apart with a
  4-unit edge margin, matching Breeze/Vinyl titlebar metrics. On KDE Breeze
  and Vinyl paint their own vector buttons, so `ui.window_icons` stays empty
  and the vector glyphs render directly; Aurorae and non-KDE icon themes
  supply images. `ui.maximized` is set from `window.is_maximized()` each
  frame so maximize swaps to the restore icon. `appearance`/`apply_config`
  re-tint monochrome icons and bump the icon generation so
  `renderer.upload_images` refreshes textures when the resolved theme fg/bg
  changes. `Quad::rotation` remains available in the quad shader.
- **Appearance mode:** the top of settings is a three-way segmented control
  (`Light`, `Dark`, `Follow system`). `appearance::detect_system_light()` reads
  the XDG portal `org.freedesktop.appearance color-scheme` via `gdbus`, falls
  back to `gsettings` (`color-scheme`, then `gtk-theme`) and then
  `~/.config/kdeglobals` `[Colors:Window] BackgroundNormal`. A background
  `SystemAppearance` thread polls every 1.5 s and `about_to_wait` applies a
  changed preference when `mode == "system"` (`apply_config` re-themes tabs;
  explicit modes only request a redraw). The mode is independent of the
  colour dropdown, which shows six families resolved to the current
  brightness with live swatches.
- **Logo:** `assets/icon.svg` is a flat dark rounded tile with the white bat
  silhouette and black `>_` prompt cutout. The same SVG is copied to
  `assets/mark.svg`; `scripts/gen-icons.py` rasterizes it with PySide6
  `QSvgRenderer` into 16–512 px PNGs used by the dock/window icon and the
  title-bar mark (48 px source scaled to the titlebar height, no wordmark).
- **Settings panel:** fixed header (`Settings` + close) and a three-tab pill
  bar — Appearance (mode segments, colour dropdown, surface cards, opacity),
  Terminal (Typography card with font-family dropdown and size/line
  height/padding sliders, shell segments, Starship dropdown, Startup banner
  toggle) and General (Reset to defaults, legacy GitHub link). Only the tab
  body scrolls; dropdowns are rendered last in the overlay layer with a
  background no-op hit box; shell selection validates bash/zsh/fish, shows a
  permission modal when missing and installs only after confirmation in a
  background thread (`integrations.rs`: host `pkexec`/`sudo`); the legacy
  GitHub link opens `https://github.com/amirx011/Darky-legacy` through
  `open_url`; the body wheel step is 96 px × 1.3 (scaled), and wheel
  `PixelDelta` events (Wayland without value120) are converted back to
  ~15 logical-px notches so mouse speed matches `LineDelta`. Touchpad/finger
  pixel deltas track 1:1 × 1.3. Cursor/close-on-exit controls were removed
  from the panel but their config keys remain supported.
- **Click order:** UI hit boxes (most recently registered first) -> split
  handles -> pane focus -> Ctrl+click links -> selection/mouse reporting.
- Search: `search_terminal` uses regex (escaped for plain search), scans
  newest-to-oldest, keeps the 500 most recent matches and returns them in
  ascending absolute-row order; highlights are placed in absolute
  coordinates. The `Aa` (case) and `.*` (regex) buttons are clickable, and
  `Ctrl+V` pastes into the search field. Prompt markers record only `'A'`
  (prompt start); `Ctrl+Shift+click` output selection is bounded to the
  clicked command block.
- Selection is anchored on absolute rows (`scrolled_lines`) and copied via
  `Terminal::absolute_line`, so it survives scrolling and scrollback trim;
  offscreen rows are dropped and columns are clamped at the edges.
- Palette: 23 commands, case-insensitive filtering, EN/FA labels, `Ctrl+V`
  paste.
- OSC 52 is opt-in (`Config.allow_osc52` / `allowOsc52`, default `false`);
  clipboard writes happen only when enabled.
- DnD: `DropState` keeps `DragEntered` data pending, paths are sent only on
  `DragDropped` (or a late data-transfer event after a recorded drop), and
  `DragLeft`/`DragEntered` clear stale data; unit-tested.
- Panes: `Ctrl+Shift+D/E` to split, `Ctrl+Alt+Arrow` to focus, drag divider
  to resize, collapse tree on pane close.
- Toolbar split buttons next to new-tab (`HitAction::SplitRight/SplitDown`);
  `Config.show_banner` (default false, Settings toggle) runs fastfetch's
  `config-startup.jsonc` in each new tab; shell rc files never auto-run it.
- Config: `config.json` plus flat `option value` `darky.conf` (`Config::apply_conf` /
  `Config::to_conf`); `darky.conf` overrides JSON when present and is rewritten
  on save. There is no session snapshot/restore feature.

### 4.4 `darky-core`

- `pty.rs`: spawn with character and pixel dimensions, resize, write, read
  CWD from `/proc/<pid>/cwd`, graceful close with `SIGHUP` to the process
  group and a background reaper so no zombie remains.
- `config.rs`: config + darky.conf paths, atomic read/write, fallback to the
  old `~/.config/darky-terminal/config.json`, `DARKY_CONFIG`/`DARKY_CONF`
  support.

### 4.5 `darky-legacy`

Original theme/profile installer, independent from the main UI. Its tests
must never touch a real HOME. Terminal work usually does not involve this
crate.

---

## 5. Coordinate model (source of most bugs)

We have three coordinate systems, and mixing them up is almost always a bug:

| System | Basis | Example use |
| --- | --- | --- |
| viewport row | top of the visible area, 0..rows-1 | mouse clicks, drawing |
| absolute/mark row | 0 = start of `scrolled_lines` history | OSC 133, inline graphics placements, search matches, `selection.anchor/head` |

Conversions:

```text
absolute_row(view_row) = scrolled_lines - scroll_offset + view_row
viewport_top_absolute  = scrolled_lines - scroll_offset
scrollback_row         = absolute - (scrolled_lines - scrollback.len())
```

Rules:

- **Anything tied to OSC 133, inline graphics placements, search or selection** is
  stored in absolute coordinates and rebased/pruned on ED3 or scrollback
  trim. Never store `selection.anchor/head` relative to the visible or
  scrollback window.
- **Selection** is stored in absolute rows so it does not shift while
  scrolling or when old scrollback is trimmed; `viewport_row` maps it back
  lazily and drops rows outside the viewport.
- Search must still work on older scrollback; clamp the offset
  (`max_scroll_offset`) and never let it go negative.
- On resize, especially shrinking, `scrolled_lines` may pull back; markers
  and placements must be adjusted at the same time.

---

## 6. Bug catalog and guards

### Stage 1 — fixes from the 0.2.1 audit (`259ce88`)

| # | Bug | Fix / current guard |
| --- | --- | --- |
| 1 | Inline graphics advanced the cursor even with `C=1` | `C=0` advances, `C=1` stays; only display actions and real cells |
| 2 | Incomplete inline-graphics chunk survived between transfers | Explicit chunk reset on start/failed end |
| 3 | `a=p i=0` was accepted instead of rejected | `EINVAL` reply |
| 4 | `a=t`/`a=T` did not report the allocated id | Report the real `id` |
| 5 | `d=c` matched the wrong `cell_x`/`abs_row` | Match both coordinates |
| 6 | `scrolled_lines` not corrected on resize pullback | Adjust and rebase markers |
| 7 | ED3 erased on-screen placements | Keep screen placements and rebase markers |
| 8 | Wide cells left invalid after erase/ICH/DCH/insert-blank | `normalize_wide` after every grid edit |
| 9 | String OSC 8 ids collided with numeric map | `hyperlink_ids: HashMap<String,u32>` |
| 10 | OSC 133 markers were not absolute and not pruned | Store absolute + prune/rebase |
| 11 | Offscreen texture size could exceed the GPU limit | Clamp to `max_texture_dimension_2d` |
| 12 | Composite shader had an extra `globals.opacity` | Removed; use `[w,h,radius,0]` |
| 13 | PTY did not receive pixel dimensions; closing left zombies | Pass `screen_px`; `SIGHUP` to `-pid` + reaper |
| 14 | Contrast was low on several dark theme colours | Brightened `palette[8]` (blue/green/orange/purple) |

### Stage 2 — performance and protocol (`ccad845` + `8bbea86`)

| # | Problem | Fix / current guard |
| --- | --- | --- |
| 15 | New GPU buffers allocated every frame | Persistent `GrowBuffer` + `write_buffer` for quads/overlays/images/UI |
| 16 | All text re-shaped every frame | `ShapedKey` cache + periodic sweep + viewport-only update on resize |
| 17 | XTGETTCAP always replied negatively | Multi-capability hex replies: `TN`, `CY`, `RGB`, `TC`, `SYNC`, `SMULX`, `SETULC`, `CO`/`COLORS` |
| 18 | DECSLRM was incomplete | Margin fields, `?69` mode, `DECRQM ?69`, margin-aware operations, reset on resize/reset |
| 19 | Negative-z images drew over text | `Scene.images_below` drawn before text |
| 20 | Config changes required a restart | Poll every 500 ms by `(mtime,len)`; skip while `save_dirty` is set |

### Stage 3 — features and bugs found during implementation (`875a583`)

| # | Problem | Fix / current guard |
| --- | --- | --- |
| 21 | Panic `wgpu buffer slice can not be empty` on startup | `GrowBuffer.len` and `slice() -> ..len` |
| 22 | UI text disappeared underneath terminal text | `ui_quads`/`ui_texts` layer + second text renderer + second pass |
| 23 | `Alt+Arrow` clashed with readline | Default pane focus changed to `Ctrl+Alt+Arrow` |
| 24 | Search results stayed stale after `clear_scrollback` | Recompute when the search bar is open |
| 25 | Unsafe paste guard missed bare `sudo` or `sudo` with tabs | Whitespace normalization + token-based pattern matching |
| 26 | Any plain text starting with `/` was sent to the shell | Existing paths on disk only + safe shell quoting |
| 27 | IME commits went to the terminal while overlays were open | Route commits to palette/search/modal |
| 28 | Corrupt session could restore halfway | Validate fully before building + atomic write + 32-pane cap |
| 29 | Tab and pane concepts were mixed | Tab = pane group; separate `group_focus` and `split_trees` |
| 30 | First wheel/click on an inactive pane used the old pane's coordinates | Focus happens first; for mouse-mode wheel the first event may be lost (known limitation) |

### Stage 4 — audit release fixes (this commit)

| # | Bug | Fix / current guard |
| --- | --- | --- |
| 31 | `Globals` uniform layout differed between quad/image/composite shaders | One `Globals { screen, radius, _pad }` layout in all three; `globals_uniform` writes `[w, h, radius, 0]`; shader/uniform tests |
| 32 | DnD paths were sent on `DragEntered` / before a real drop | `DropState` prefetch, send only on `DragDropped` (or late transfer after a recorded drop), clear on `DragLeft`/new enter; `drop_paths_wait_for_real_drop` test |
| 33 | CSI 3J restore-scroll undid new output | `restore_scroll_after_feed` guard checks `scrolled_lines`/`scroll_offset`; regression test |
| 34 | RTL settings panel overlapped terminal, sliders/close used LTR x | `panel_and_term_rects` (term.x = settings_w in RTL), slider uses `inner_x`, close hitbox fixed; RTL test |
| 35 | Image ids keyed by 32-bit id collided across tabs; missing image clip; settings backdrop in wrong pass | 64-bit key `((tab << 32) \| image.id)`, 64-bit renderer map, per-instance clip + `discard`; settings background drawn in UI pass; `exclude_tip` removed |
| 36 | Selection stored in scrollback rows shifted on trim/scroll | Absolute-row `anchor/head`, clamped viewport conversion, copy via `absolute_line`; selection test |
| 37 | Search kept the oldest matches; highlight scan and click targets wrong; prompt marker collisions | Newest 500 kept then sorted ascending, `partition_point` highlights, clickable `Aa`/`.*` hitboxes, `Ctrl+V`, only `'A'` prompt markers, bounded `command_output_range`; tests |
| 38 | DECSLRM scrolled whole row, cursor/backspace ignored margins, ED3 left `scroll_offset` | Margin-only scroll/IL/DL preserving outer columns, origin cursor shifts by `left_margin`, Backspace clamps at `left_margin`, `erase_saved_lines` resets offset; tests |
| 39 | Measure cache ignored font family and grew unbounded; shaping cache and image placements unbounded; split/new tab used wrong pane size; URL paren trim and unsafe paste bypasses | Font-keyed 4096 measure cache, 2048 shaped hard cap, 1024 inline graphics placements (oldest evicted), `split_pane_size`/`new_tab_size`, balanced URL trimming, `is_unsafe_paste` separator/pipe checks, reap drops fds first and validates PID; tests |
| 40 | OSC 52 wrote the system clipboard unconditionally | Opt-in `allowOsc52` (default `false`), unknown config keys still preserved; roundtrip test |
| 41 | Inline graphics placements grew without limit | `MAX_PLACEMENTS = 1024`, oldest evicted first; test |
| 42 | Text looked thin/blurry at 13 px and UI used dated DejaVu Sans | Horizontal hinting + pixel-snapped font/line/text coordinates, medium 500 weight, modern UI font fallback chain; layout/renderer tests |
| 43 | Dropdown menus/modals over the settings panel let underlying UI text show through | New overlay quad + text layer (`Scene::overlays`/`overlay_texts`, `overlay_text_renderer`), `FrameBuilder::overlay_layer` used for dropdowns and shell modal |
| 44 | Top bar was a single strip and settings scroll was sluggish (34 px/notch); cursor/close controls cluttered the panel | Split into page-coloured title bar + lighter toolbar (`topbar_heights`), 96 px scaled settings wheel step with clamp, removed cursor/blink/close-on-exit controls from the panel (config keys kept) |
| 45 | Shell selection lived in the legacy installer; missing shells had no in-app flow; Starship palette was installer-only | Shell buttons in settings with executable lookup, permission modal + background `pkexec`/`sudo` package install for bash/zsh/fish, Starship dropdown atomically rewriting `palette` in `~/.config/starship.toml` (keeps custom tables + backup), legacy matte/darker defaults |
| 46 | Fedora 45 RPM install failed with `wayland is needed` even though `libwayland-client` was installed | Fedora 45 split the `wayland` package into `libwayland-*` subpackages with no `wayland` provider; spec now uses rich `Requires: (wayland or libwayland-client)` and `test-packaging.sh` guards it |
| 47 | Starship theme only rewrote `starship.toml`; the prompt never appeared because the binary was absent and shell rc files had no `starship init` | Theme pick calls `enable_starship_prompt` for the configured + login shells (idempotent, adds `~/.local/bin` path) and, if the binary is missing, installs the official release into `~/.local/bin` in a background thread with localized notices; shell changes re-enable init when Starship exists |
| 48 | Title-bar window controls were plain `– □ ×` text glyphs | New `FrameBuilder::line` + `Quad::rotation` draw crisp rounded vector minimize/maximize/close icons; GPU quad vertex shader rotates around centre and tests cover rotation/snapping |

### Stage 5 — audit remediation and polish invariants (Passes 1–3)

- **Parser & Terminal Bounds:**
  - `State::EscapeIntermediate` is capped at `MAX_CSI_INTERMEDIATES`; UTF-8 decoding strictly enforces RFC 3629 (rejecting overlong sequences and invalid lead bytes) and flushes partial UTF-8 on `ESC`, C0, and `DEL`.
  - Oversized `OSC`/`APC`/`DCS` payloads are discarded (`string_overflow`) rather than dispatched truncated.
  - `Cell::append_extra` is capped at `64` bytes; `keyboard_protocol.stack` is capped at `64`; all `Terminal::responses` writes go through `push_response` (`64 KiB` cap).
  - `parse_osc_color` accepts only `1..=4` ASCII hex digits per component.
- **Inline Graphics & GPU Safety:**
  - RGBA decoded size is checked against `MAX_IMAGE_BYTES` with checked arithmetic (safe on 32-bit targets).
  - `Terminal::apc_dispatch` clamps image row/col cursor advance to viewport bounds before scrolling.
  - `Renderer::upload_images` skips images exceeding `device.limits().max_texture_dimension_2d` or with mismatched RGBA byte length.
  - `q=2` suppresses all replies; `d=i` keeps image data while `d=I`/`d=P` frees unused images; inline image natural dimensions and `x_offset`/`y_offset` use physical pixels.
- **Input, Paste & PTY Safety:**
  - Drag-and-drop paths containing control characters use ANSI-C `$'...'` quoting and go through `paste_text`.
  - `PtyManager::exit_code` marks `reaped = true` and clears `pid` to prevent PID-reuse `SIGHUP` races; Linux `EIO` on master read is treated as normal EOF; `close_all()` reaps all sessions in parallel under a shared `300 ms` deadline.
  - Relative `DARKY_CONFIG` paths handle empty `parent()` cleanly; private `0o700` staging directories are used instead of hardcoded `/tmp` paths.
- **Packaging Metadata Contracts:**
  - Solus `.eopkg` dependencies must never pin `release="1"` and must depend on `vulkan-loader`.
  - Void `.xbps` `run_depends` must use versioned patterns (`>=0`) and split `libwayland-client`/`libwayland-egl`.
  - Gentoo `.gpkg` uses `PF=darky-<ver>`, `PVR=<ver>`, and `BUILD_ID=1` (never `-1` in `PF`/`PVR`).
  - NixOS `package.nix` wraps `$out/bin/darky` with `LD_LIBRARY_PATH` for runtime `dlopen` libraries inside a `let ... in` block.

### Stage 6 — appearance modes, new palettes, Breeze controls and unified logo

| # | Bug | Fix / current guard |
| --- | --- | --- |
| 49 | Brightness was implied by the theme id (`blue`/`blue-light`), so changing colour changed light/dark and there was no follow-system mode | Separate `Config.mode` (`light`/`dark`/`system`) from base `Config.theme`; `resolve_theme`/`theme_for_color` helpers; legacy `-light` configs migrate; portal/gsettings/kdeglobals watcher in `appearance.rs`; renderer + app theme tests cover all 12 tables and modes |
| 50 | Only four colour families and eight Starship palettes existed | Added Teal and Rose with dark + `-light` tables (12 themes) and four matching Starship palettes (12 total); settings dropdown shows six resolved families with swatches |
| 51 | Window controls were generic vector glyphs, not Breeze | Breeze upstream geometry: 18-unit chevrons/diamond/X, 1.01-unit pen, circular hover, `#DA4453` close hover with glyph knocked out in title-bar colour, maximize state tracked per frame |
| 52 | Logo still used traffic-light dots and separate old bat mark | Unified `assets/icon.svg`/`mark.svg` (minimal terminal frame, no dots, redesigned bat + prompt) and `scripts/gen-icons.py` regenerates dock/title-bar PNGs |
| 53 | Pre-rewrite desktop edition was not published or linked | Standalone `amirx011/Darky-legacy` repo with rewritten README; linked from Darky README and in-app settings button (`HitAction::OpenLink`) |

### Stage 7 — multi-architecture packaging and refreshed release workflow

| # | Bug | Fix / current guard |
| --- | --- | --- |
| 54 | Packaging only produced x86_64 deb/rpm/arch/AppImage/tarball and source definitions existed for only a few distros | Three-architecture (`x86_64`, `aarch64`, `armv7l`) builder covers `deb`, `rpm`, `arch`, `apk`, `xbps`, `ebuild`/`gpkg`, `eopkg`, `nix`/`nar`, `appimage` and `tarball`; Alpine `APKBUILD`, Void template, Gentoo ebuild, Solus `package.yml` and Nix flake/package added with real source checksums |
| 55 | AppImage download followed the moving continuous x86_64 tool without verification and could not cross-build | Pinned `appimagetool` 1.9.1 per host architecture with SHA256 verification; the host-native tool cross-builds AppImages with `ARCH` set to the target (no qemu); explicit `APPIMAGETOOL` override |
| 56 | Release workflow triggered on pushes to `main` and refreshed an existing release; only one architecture was built | `release.yml` now runs only on `v*` tags and `workflow_dispatch`, builds all three arches with cross Rust targets/GCC linkers, writes a unified `SHA256SUMS`, disambiguates the three GPKG assets and refuses to overwrite an existing release |
| 57 | Fastfetch installer downloaded the `amd64` Debian asset unconditionally | `fastfetch_arch`/`fastfetch_deb_url` map `x86_64`/`aarch64`/`armv7l` (and aliases) with unit tests in `extras.rs` |
| 58 | `bump-version.sh` left the new distro definitions, ebuild filename and checksum reminder stale | Bump updates APKBUILD, Void template, Solus `package.yml` (and tag URL), Nix `package.nix`, renames `packaging/gentoo/darky-<version>.ebuild`, and reminds to refresh source checksums after the tag archive exists |
| 59 | README screenshots showed the pre-appearance-mode UI and the packaging docs listed only x86_64 | Refreshed the 980x620 screenshots (dark shell, settings, Persian light RTL), documented every format/arch, options, tool hashes and the tag/dispatch-only release flow |

### Small but important guards

- `normalize_paste`: `\r\n`/`\n` -> `\r`, strips `ESC` and control
  characters; `ESC[201~` cannot terminate a bracketed paste early.
- `file_uri_to_path`: supports `file://localhost`, percent-decodes, rejects
  non-local URIs.
- `shell_quote_path`: always single-quotes and escapes `'`.
- `is_unsafe_paste`: only when bracketed paste is off; multi-line text or
  `sudo`/`rm -rf`/`mkfs`/`dd if=`/fork bomb, including separator/pipe forms
  and the compact fork-bomb pattern.
- `search_terminal`: keeps the 500 newest matches in ascending order and
  sets `size_limit` for regex.
- `url_at_view_cell`: walks soft-wrapped lines and maps char -> cell;
  `find_urls` trims only balanced/unmatched closing punctuation.
- `close_tab`: fixes `active` when the closed index is before it; picks the
  replacement pane from the same group; collapses the tree.
- `process_tab_effects`: consumes emulator replies and clipboard requests
  (writing the clipboard only when `allow_osc52` is enabled); applies
  CWD/title changes too.
- `reap_session`: drops writer/master before signalling and only reaps
  `1 < pid <= i32::MAX`.


### Stage 8 — VM test campaign fixes (post-v0.2.2)

| # | Bug | Fix / current guard |
| --- | --- | --- |
| 49 | DECALN (`ESC # 8`) was ignored, so the screen-alignment test left the display blank (`G112`) | `esc_dispatch` handles `(b'#', b'8')`; `Terminal::decaln()` fills the active screen with `E`, resets scroll/SLRM margins and origin mode, homes the cursor, clears `wrap_next` and marks all rows dirty; `decaln_fills_screen_and_resets_margins` |
| 50 | Oversized IL/DL counts (`ESC [ 999 L` / `ESC [ 999 M`) underflowed `bottom - count` in `scroll_region_up`/`scroll_region_down` (`A298`, `A299`) | Clamp count to region height; when `count >= height`, blank the affected rows within the active horizontal margins and return; regression tests cover full-height IL/DL and horizontal margins |

---

## 7. Work report

| Stage | Commit | Scope | Tests |
| --- | --- | --- | --- |
| Baseline review | `04aab33` | 0.2.1 and earlier fixes | green |
| Stage 1 | `259ce88` | 14 protocol/emulator/PTY/renderer bugs | 32 emulator tests |
| Stage 2 | `ccad845`, `8bbea86` | persistent buffers, text cache, XTGETTCAP, DECSLRM, negative z, hot reload | 35 emulator tests |
| Stage 3 | `875a583` | search, panes, links, palette, zoom, OSC 133, DnD, paste guard, keybindings, session | 36 emulator tests |
| Docs | `ac31109` | engineering skill and references | - |
| Stage 4 | `40a68c6`, `0cc446a` + follow-ups | uniform layout, DnD drop gating, selection/absolute rows, RTL layout, image keys/clip, search/OSC133 fixes, DECSLRM, caps, OSC 52 opt-in, inline placement cap, text quality | 79 workspace tests |
| Stage 5 | this commit | two-row top bar, darker legacy defaults, theme/Starship dropdowns, shell selector + permission-gated install, overlay render layer, faster settings scroll | 91 workspace tests |
| Follow-up | working tree | Starship shell init + user-local binary install; vector-drawn title-bar window controls | 97 workspace tests |
| Stage 6 | `a69d98b` | appearance mode (light/dark/system) separated from six colour families, Teal/Rose tables + 12 Starship palettes, Breeze circular window buttons, unified bat-terminal logo + icon pipeline, Darky-legacy repo + links | 101 workspace tests |
| Stage 7 | this commit | three-architecture packaging for deb/rpm/arch/apk/xbps/gpkg/eopkg/nix/AppImage/tarball, pure-Python writers, Alpine/Void/Gentoo/Solus/Nix definitions, pinned host-native appimagetool cross builds (no qemu), tag/dispatch-only release matrix, Fastfetch arch mapping, refreshed screenshots and docs | 103 workspace tests |
| Stage 8 | working tree (post-v0.2.2) | DECALN + full-height IL/DL underflow fixes after the 1000-case VM audit; campaign archived in `docs/qa/vm-test-campaign/` | 141 workspace tests |

Final validation (Stage 7):

```text
cargo fmt --all --check                                        OK
cargo clippy --workspace --all-targets --offline -- -D warnings OK
cargo test --workspace --offline                              OK  103 tests
  darky-app 41 . darky-core 6 . darky-render 14 . darky-term 40 . darky-legacy 2
shellcheck -S warning -x -f gcc <scripts/packaging>           OK
shellcheck -S error -x -f gcc <debian/arch/alpine/void/gentoo/tests> OK
bash -n scripts/*.sh packaging/*.sh tests/run.sh               OK
python3 -m py_compile packaging/package-writers.py tests/validate_packages.py OK
bash tests/run.sh (temporary HOME)                            OK
builder matrix (x86_64/aarch64, structural validation) OK
headless / Wayland smoke with temporary XDG_CONFIG_HOME       OK
```

The formatting, lint and shell-check tools were installed under
`~/.local/bin` from the matching Fedora 45 packages (`rustfmt`, `clippy`,
`ShellCheck`) the first time these gates were run; `shellcheck` checks the
same two command sets as CI.

Release note: `v0.4.0` is the native Linux desktop release, with twelve
colour palettes, separate appearance modes, Breeze vector window controls,
a unified logo and multi-architecture packages for every supported Linux
format.

---

## 8. Build, test and smoke commands

General:

```bash
cargo fmt --all
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p darky
```

On this machine (offline, no network):

```bash
export RUSTUP_HOME=/tmp/opencode/rustup
export CARGO_HOME=/home/RooTx/.cargo
export PATH=/tmp/opencode/cargo/bin:$PATH

cargo fmt --all --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
```

Smoke test without touching the real config:

```bash
rm -rf /tmp/opencode/darky-test
mkdir -p /tmp/opencode/darky-test
timeout 5s env XDG_CONFIG_HOME=/tmp/opencode/darky-test ./target/debug/darky
# exit 124 means the timeout fired normally with no panic
```

To test split layouts, use the toolbar split buttons or `Ctrl+Shift+D/E` and
capture a screenshot with `spectacle`.

---

## 9. Definition of done

- [ ] New behaviour is consistent with the coordinate/renderer invariants.
- [ ] Every bug fix has a regression test in the nearest crate.
- [ ] `cargo fmt --all --check` is green.
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` has no warnings.
- [ ] `cargo test --workspace` is green (keep at least the current 141 tests).
- [ ] Real smoke test ran with a temporary `XDG_CONFIG_HOME` and no panic/log errors.
- [ ] Edge cases checked: empty input, missing path, corrupt snapshot,
      Unicode/wide text, multi-line paste, small resize.
- [ ] `README.md` / `DESIGN.md` / this document updated when behaviour changes.
- [ ] Unknown config keys preserved; config writes are atomic and darky.conf stays in sync.
- [ ] Commit uses the correct author and is pushed to `origin main`.

---

## 10. Quick change map

| If you want to change ... | Go to ... |
| --- | --- |
| Escape sequences or VT behaviour | `crates/darky-term/src/terminal.rs` + `tests/emulator.rs` |
| Parser/UTF-8/grid | `darky-term/src/{parser.rs,grid.rs}` |
| Inline graphics | `darky-term/src/inline_graphics.rs` |
| Layers, GPU buffers, text | `darky-render/src/{renderer.rs,scene.rs,shaders.rs}` |
| Theme/defaults/shortcuts | `darky-render/src/theme.rs`, `assets/presets.json` |
| Layout, hit boxes, overlays, window controls | `crates/darky-app/src/ui.rs` |
| System light/dark detection | `crates/darky-app/src/appearance.rs` |
| Window controls (KDE decoration + system icon theme) | `crates/darky-app/src/icons.rs` |
| App icon / title-bar logo | `assets/icon.svg`, `assets/mark.svg`, `scripts/gen-icons.py` |
| Input, panes, search, palette, session | `crates/darky-app/src/main.rs` |
| EN/FA strings | `crates/darky-app/src/i18n.rs` |
| PTY, config | `crates/darky-core/src/{pty.rs,config.rs}` |
| Packaging/versioning | `packaging/build-packages.sh`, `packaging/package-writers.py`, per-distro dirs, `scripts/bump-version.sh`, `VERSION` |
| Packaging tests / release workflow | `tests/test-packaging.sh`, `tests/validate_packages.py`, `.github/workflows/{tests,release}.yml` |
| VM audit reports / evidence | `docs/qa/vm-test-campaign/` |

---

## 11. Known limitations and next steps

- Search works line by line; matches are not computed across soft-wrapped
  lines (links are). Join logical lines first if that is ever needed.
- The palette filters by substring, not fuzzy ranking; the command count is
  fixed at 23.
- Text DnD accepts only existing paths and does not expand `~`; paths are
  kept pending until `DragDropped`.
- The first wheel event on an inactive pane in mouse-reporting mode may be
  lost because the new pane's grid is not ready until the next frame.
- Pane divider resize is mouse-only (no keyboard shortcut) with a fixed 2 px
  gap.
- Damage-region rendering and a general layout engine (P3) are not
  implemented yet; layers are still manual.
- Search does not recompute from live PTY output while open (only on typing,
  clear or pane change).
- Accessibility (screen reader / high contrast) is outside the current scope.

---

## 12. Short glossary

- **pane**: an independent terminal with its own PTY inside a tab.
- **group**: a tab; a collection of panes with a split tree.
- **scrolled_lines**: total number of lines that left the top of the screen.
- **absolute row**: line index based on the full history (not the viewport).
- **marks**: OSC 133 markers for prompt/command/output/finished.
- **Scene**: per-frame display list of quads, text, images and UI layers.
- **GrowBuffer**: persistent GPU buffer with growable capacity and valid length.
- **ShapedKey**: text shaping cache key based on content and style.
