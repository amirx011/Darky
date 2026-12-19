# Darky design notes

Decisions behind the native renderer. The goal is browser-engine *quality*
(retained state, display lists, layers, effects) with our own design and code:
no Servo, WebRender, Blitz, Chromium or Firefox source is copied. Only public
specifications and papers are used, and every dependency stays under a
permissive licence (MIT / Apache-2.0 / BSD / ISC / Zlib / BSL-1.0 / Unicode).

## Current architecture

```text
darky-app     winit event loop, tab groups + split panes, overlays, settings,
              selection, input encoding, search, command palette, session
darky-term    Transport-agnostic VT emulator: bytes -> styled cell grid
darky-render  wgpu + glyphon: scene -> GPU, theme presets, renderer
darky-core    PTY sessions, config and session file handling
darky-legacy  Original theme installer (kept for the classic look setup)
```

`darky-render` draws terminal content and UI into a full-size offscreen
`Rgba8UnormSrgb` texture and composites it with opacity and rounded corners.
The offscreen target uses two render passes so UI chrome can sit above
terminal text without a second surface:

1. `Clear` pass — scene quads (pane backgrounds, cell backgrounds, selection,
   search highlights), below-text images (negative-z Kitty placements),
   terminal text (`text_renderer`), then regular images (Kitty placements,
   logos; each instance carries its own clip rect)
2. `Load` pass — UI quads (`ui_quads`: two-row top bar, split handles,
   settings background, search bar, palette, paste dialog, tooltips), UI text
   (`ui_text_renderer`), overlay quads (`overlays`: dropdown menus, shell
   install modal backdrop/card, rounded window outline), then overlay text
   (`overlay_text_renderer`)
3. composite pass — draws the offscreen texture onto the swapchain with
   opacity and rounded corners

Terminal, UI and overlay text use three `glyphon` renderers sharing font and
atlas state, so one layer's vertex buffer never overwrites another. Because
all quads in a pass are issued before all text, dropdown menus and modals
must go through the overlay layer: an opaque UI quad cannot hide UI text that
was already queued underneath it. Vertex and glyph data are
uploaded into persistent growable GPU buffers with `queue.write_buffer`
instead of allocating per frame; the layout keeps a length so empty slices are
never submitted. Shaped terminal lines are cached by content key (run text,
colour, weight, italic, script class, font), stale entries are swept
periodically and the cache is hard-capped at 2048 entries, so scrolling,
blinking and output bursts do not re-shape unchanged text or grow without
bound. Glyph measurement is cached per font family (mono/UI) up to 4096
entries. Text shaping enables horizontal hinting (`Hinting::Enabled`), shapes
at medium weight (500, bold 700), and snaps physical font sizes, line heights
and text origins to whole pixels; the cell grid uses the same snapped font
size and rounded cell height. The UI font is chosen at startup from the first
installed family in Inter, Adwaita Sans, Noto Sans, Cantarell, Open Sans,
DejaVu Sans.

All fullscreen passes share one `Globals` uniform layout
`[screen_w, screen_h, radius, 0.0]`; image instances carry `image_id` as a
64-bit key `((tab_id << 32) | image_id)` plus a clip rectangle checked in the
fragment shader (`discard`).

Colour handling: theme colours are sRGB. Quads and images convert sRGB to
linear in the shader; glyphon's `ColorMode::Accurate` expects sRGB input and
converts internally, so `glyphon_color` passes raw sRGB. The composite pass
uses premultiplied alpha and never multiplies the whole texture alpha, so
text and decorations keep their own alpha.

Run-to-run stability: axis-aligned quads with no radius/border snap to whole
pixels. Terminal text is grouped into runs by (colour, weight, italic, script
class). ASCII runs shape as one buffer (fast path); every other glyph is pinned
to the cell it owns and clipped to that cell, so fallback fonts (Persian, CJK,
emoji, Nerd Icons) can never push the rest of the row out of the grid.
Right-to-left scripts get their own run so cosmic-text applies bidi ordering.

Buffer uploads use `bytemuck::cast_slice` on `#[repr(C)]` POD structs; there is
no `unsafe` transmute left in the renderer.

## Terminal cell metrics and queries

The UI owns layout: it measures the cell from the font and passes the physical
cell and text-area sizes to the emulator. The emulator answers `CSI 14t`
(text area pixels), `CSI 16t` (cell pixels) and `CSI 18t` (rows/cols) from that,
and the PTY receives matching text-area pixel sizes on spawn and resize.

Kitty placements store the absolute scrollback+screen line they were created on,
so images scroll with the text instead of sticking to the viewport. Negative-z
placements are routed to a below-text image list in the scene. At most 1024
placements are retained; the oldest is evicted first.

DECSLRM margins constrain scrolling, insert/delete line, cursor placement and
backspace to the active left..right columns; columns outside the margins are
preserved. Selection anchors use absolute rows (`scrolled_lines`), so a
selection survives scrolling and scrollback trimming; viewport rows are
computed lazily and clamped at pane edges.

Font zoom updates `config.fontSize`, which flows through layout into cell
metrics, terminal grid dimensions and `TIOCSWINSZ` on the next frame; the
resulting change is persisted with the debounced config writer.

## Panes, overlays and state

- **Two-row top bar.** The title bar (`titlebar_h`, page colour) carries the
  brand, drag region, double-click maximize and window controls. The toolbar
  (`toolbar_h`, slightly lighter) carries the tab strip, new-tab button and
  settings toggle. `Layout::topbar_h` is their sum and both the terminal and
  the settings panel start below it.
- **Settings overlays.** The panel body scrolls at 96 px per wheel notch
  (scaled by DPI), or 1:1 with pixel deltas and touch drags, under a fixed
  header. Theme and Starship selectors are dropdowns whose menus are
  hit-tested above the body (reverse registration order, with a no-op hit box
  over the menu background), the shell selector checks for an executable
  bash/zsh/fish and either applies it or opens a permission modal that runs
  the package manager in a background thread (`ShellInstallSlot` +
  `proxy_wake_up`) only after the user confirms, and Starship palette changes
  rewrite only the top-level `palette` line of `~/.config/starship.toml`
  atomically, keeping unknown tables and a backup. Android uses the same
  controls with `apt-get` in the Debian guest and hides only the desktop
  font-family selector.
- **Tabs are pane groups.** The top bar shows one entry per group; a group's
  tree of `SplitNode`s (Leaf or Split{axis, ratio}) tiles the terminal area and
  is laid out recursively. Each pane owns an independent `Terminal` and PTY.
  Closing a pane collapses its split node; closing the last pane closes the
  group. The active pane per group is remembered so switching tabs restores
  focus, and the tab title/path tooltip follow the active pane's directory.
- **Session restore** (`restoreSession`, default off, also toggled in Settings)
  serializes groups, panes (cwd/title), active indices and split trees to
  `~/.config/darky/session.json` atomically (tmp + rename); an empty tab list
  or disabled setting removes the snapshot.
  Restore validates the snapshot first (existing directories, ≤32 panes,
  split tree covers every pane exactly once else falls back to a chain) and
  never half-restores a corrupt file.
- **Scrollback search** is an overlay computed from the emulator's
  `searchable_lines()` with a compiled `regex` (escaped for plain search). It
  scans newest-to-oldest, keeps the 500 most recent matches and returns them
  in ascending absolute-row order. Matches are stored in absolute coordinates
  so they remain aligned while scrolling; highlights use `partition_point`
  over the visible rows and the bar's `Aa` (case) and `.*` (regex) buttons
  are clickable. The overlay renders highlights as quads plus a focused
  match colour.
- **Command palette** is a filtered, localized list of 23 actions on desktop (22 on Android,
  omitting `font_next`) sharing the
  same input routing as keybindings; unknown shortcut actions in config are
  ignored.
- **Input routing** is modal: shell install prompt → open dropdown menus →
  paste confirmation → palette → search → configured shortcuts → terminal key
  encoding. IME commits follow the same overlay order. Mouse
  input checks overlay hits (topmost first, reverse registration order; the
  shell modal backdrop cancels on outside clicks), then split handles, pane
  focus, link clicks (Ctrl+click on detected URLs / OSC 8), and
  selection/mouse reporting.
- **Keybindings** map action ids to normalized shortcuts (`"Ctrl+Shift+C"`,
  `"Ctrl+Alt+Left"`, `"Ctrl++"` → `ctrl+=`); matching normalizes modifier
  order, aliases and the `Ctrl+Shift+=` form of zoom-in.
- **Drag and drop** accepts URI lists (`file://` URIs decoded and percent-
  unescaped) or plain-text paths that exist on disk, shell-quotes each path
  with single quotes, and sends them to the active pane's PTY. A small
  `DropState` machine keeps `DragEntered` data pending; paths are sent on
  `DragDropped` (or a late `DataTransferReceived` after an already-recorded
  drop), and `DragLeft`/`DragEntered` clear stale pending data. `winit` is
  pinned to `=0.31.0-beta.5` for this DnD API.
- **OSC 52 clipboard writes are opt-in** (`allowOsc52`, default `false`):
  the emulator records the requested text, and the app only writes it to the
  system clipboard when the setting is enabled.
- **PTY lifecycle:** closing a pane drops the writer and master fds before
  sending `SIGHUP` to the process group and reaping only valid PIDs
  (`1 < pid <= i32::MAX`).
- **Unsafe paste guard** checks clipboard text on paste when bracketed paste is
  off; multi-line text or dangerous commands open a move-blocking confirmation
  modal instead of sending input.

## Android port

The Android build reuses the same emulator, renderer and app state machine
without Java/Kotlin UI code. `crates/darky-app` is an `rlib` + `cdylib`
(`libdarky_app.so`) loaded by `android.app.NativeActivity`; the desktop
`main.rs` only calls `run_desktop()`, while `android.rs` provides
`android_main`, sandbox environment setup, JNI clipboard access and
`content_rect()` insets.

- **Windowing and rendering.** `winit`'s `android-native-activity` backend
  drives the event loop. `wgpu` is restricted to the GL backend on Android and
  the device requests `Limits::downlevel_defaults()`, which matches GLES
  drivers. `vendor/glyphon` carries a one-line WGSL fix removing `@invariant`
  from `gl_FragCoord` (naga 30 rejects it on GLES); the workspace patches
  `glyphon` to that local path.
- **Fonts.** `fontdb` does not scan Android's `/system/fonts`, so JetBrains
  Mono (regular/medium/bold/italic) and Vazirmatn are embedded from
  `assets/fonts/` with their OFL licences and selected when `cfg!(target_os =
  "android")`.
- **System bars and IME.** The surface is full-screen; `content_rect()` is
  polled each frame and converted to `ui::Insets`. The toolbar, terminal,
  settings card and bottom keybar are laid out inside those insets, while the
  background still covers the whole surface. Android hides the IME on system
  Back without delivering a key event, so the app reconciles
  `ui.mobile_keyboard` from the bottom inset and falls back to
  `show_soft_input`/`hide_soft_input` when winit's IME state is stale.
- **Mobile layout and input.** The title bar and window controls are hidden;
  the toolbar keeps tabs, new tab, search, command palette and settings, and
  a bottom keybar adds Esc, Ctrl, Alt, Tab, arrows, Copy, Paste and Kbd.
  Ctrl/Alt latch for the next key or IME commit. Touch gestures distinguish
  tap (open keyboard / clear selection), vertical drag (scrollback or
  settings panel), horizontal drag (selection), long press (word selection),
  double tap (word) and triple tap (line). Long-press selection and any
  flexible selection show draggable start/end handles and a floating Copy /
  Select all toolbar; touch selection still works while a program requests
  mouse reporting (long press selects, drags forward mouse events). Selection
  uses the theme's `selectionBackground`/`selectionForeground`. Copy/paste
  report success or failure through a localized toast. Back dismisses open
  overlays, dialogs and the settings panel before hiding the IME, then moves
  the task to the background so the single winit `EventLoop` and live shell
  session survive relaunch.
- **Clipboard.** Android clipboard read/write goes through JNI
  `ClipboardManager`/`ClipData`; `arboard` remains desktop-only. Write and
  read failures are surfaced instead of silently ignored. Paste keeps the
  same bracketed/unsafe-paste guards as the desktop app.
- **Debian guest.** The APK bundles an official Debian 13 (trixie) minimal
  root filesystem and a pinned proot/libtalloc/libandroid-shmem runtime as
  `assets/android/<abi>/{rootfs.zip,runtime.zip,version}`. `android.rs`
  extracts them on a background thread with path-traversal/symlink checks
  (`rootfs-staging`/`runtime-staging`, atomic swap, version marker and a
  wait/fail wrapper for PTYs), applies runtime overrides (apt sources and
  config, `policy-rc.d`, `darky-dpkg-hook`, DNS, OSC 7 hooks, version),
  binds the guest root/home/apps/cache/tmp and Android system/storage paths,
  and launches the selected shell through proot with `--root-id`,
  `--link2symlink` and `--kill-on-exit`. Host `PROOT_LOADER`,
  `PROOT_LOADER32` and `PROOT_TMP_DIR` point at the extracted runtime. Guest
  paths follow the Debian FHS (`/`, `/root`, `/usr`, `/run/darky`,
  `/var/cache/darky`, `/tmp`, `/sdcard`). `darky-core/src/pty.rs` owns guest
  environment variables, proot binds, guest/host path translation and the
  `~/.config/darky/shell` selection symlink. Android tabs use the injected
  OSC 7 report for cwd/title/session state instead of proot's static host
  `/proc/<pid>/cwd`.
- **Guest helper protocol.** A static C helper `/usr/local/bin/darky` with
  `darky-open-url`, `darky-clipboard-get`, `darky-clipboard-set`,
  `darky-setup-storage`, `darky-wake-lock` and `darky-wake-unlock` symlinks
  talks over the NUL-framed `exit\0stdout\0stderr` Unix-socket protocol at
  `$FILES/apps/run/am.sock` (`/run/darky/am.sock` in the guest). `android.rs`
  serves `open-url`, `clipboard-get`, `clipboard-set`, `setup-storage`,
  `wake-lock`, `wake-unlock`, `version` and `help` via JNI. Automatic
  first-launch storage access requests the legacy READ/WRITE runtime
  permissions (the app targets API 28); the explicit storage command uses
  legacy permissions on API <= 29 and `MANAGE_APP_ALL_FILES_ACCESS_PERMISSION`
  on API 30+.
- **Shells and Starship.** Shell installs inside the guest run
  `apt-get update` once per app process and
  `apt-get install -y --no-install-recommends` with
  `DEBIAN_FRONTEND=noninteractive`; shell lookup checks `/usr/bin` and `/bin`
  in the guest and persists the choice in `~/.config/darky/shell`. Starship
  is downloaded from the pinned official release with SHA-256 verification,
  installed atomically to `/root/.local/bin/starship` and checked by executing
  `--version` inside the guest. Config lives at `/root/.config/starship.toml`.
- **Android filesystem access.** Tabs start at `/sdcard` (falling back to the
  guest home only when it is absent). Startup creates `~/storage/*` links to
  the real external-storage root from `Environment.getExternalStorageDirectory`
  (plus the app's external files/media directories) and requests the legacy
  READ/WRITE runtime permissions once per process, so Android's own shared
  directories are usable immediately like on a desktop shell; `darky
  setup-storage` still opens All files access on API 30+.
- **Guest packaging and licensing.** `scripts/android-rootfs.py` exports the
  pinned official Debian 13 slim image, installs the minimal base package set
  from official Debian mirrors via host proot (with qemu for arm64), builds
  the deterministic rootfs/runtime/version assets and rejects unsupported
  32-bit ABIs. Bundled Debian, proot (GPL), talloc (LGPL) and libandroid-shmem
  (BSD) stay separate works (not copied into MIT source); notices and source
  offers live in `packaging/android-runtime/NOTICE.txt` and the runtime's
  `share/doc/darky-android/`.


## Roadmap

P0 (done): security and correctness fixes, colour pipeline, pixel snapping,
safety without `unsafe`, per-cell glyph placement, IME preedit and cursor area,
hyperlink interaction, word/line selection on absolute lines.

P1 (done): persistent growable instance/vertex buffers, shaped-line text cache
keyed by content, Kitty below-text placements, real XTGETTCAP replies, DECSLRM
margins, config hot reload, OSC 133 prompt navigation and output selection.

P2 (done): scrollback search, split panes, OSC 8 + auto URL click, command
palette, font zoom, drag and drop, unsafe paste guard, configurable keybindings,
session restore.

P3 (next): `darky-layout` (node tree, flex-like + absolute + scroll) and
porting `ui.rs` off hand-written coordinates.

P4: layers, shadows, gradients, background blur, transitions.

P5: rounded clips, width reflow.

Until then the renderer keeps the explicit layer order: terminal quads and
below-images, terminal text, images, UI quads and UI text, window outline,
with clip rectangles computed by the UI.
