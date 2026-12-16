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
   logos)
2. `Load` pass — UI quads (`ui_quads`: top bar, split handles, settings,
   search bar, palette, paste dialog, tooltips), UI text (`ui_text_renderer`),
   then the rounded window outline (`overlays`)
3. composite pass — draws the offscreen texture onto the swapchain with
   opacity and rounded corners

Terminal text and UI text use two `glyphon` renderers sharing font state, so
one layer's vertex buffer never overwrites the other. Vertex and glyph data are
uploaded into persistent growable GPU buffers with `queue.write_buffer`
instead of allocating per frame; the layout keeps a length so empty slices are
never submitted. Shaped terminal lines are cached by content key (run text,
colour, weight, italic, script class, font) and stale entries are swept
periodically, so scrolling and blinking do not re-shape unchanged text.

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
placements are routed to a below-text image list in the scene.

Font zoom updates `config.fontSize`, which flows through layout into cell
metrics, terminal grid dimensions and `TIOCSWINSZ` on the next frame; the
resulting change is persisted with the debounced config writer.

## Panes, overlays and state

- **Tabs are pane groups.** The top bar shows one entry per group; a group's
  tree of `SplitNode`s (Leaf or Split{axis, ratio}) tiles the terminal area and
  is laid out recursively. Each pane owns an independent `Terminal` and PTY.
  Closing a pane collapses its split node; closing the last pane closes the
  group. The active pane per group is remembered so switching tabs restores
  focus, and the tab title/path tooltip follow the active pane's directory.
- **Session restore** serializes groups, panes (cwd/title), active indices and
  split trees to `~/.config/darky/session.json` atomically (tmp + rename).
  Restore validates the snapshot first (existing directories, ≤32 panes,
  split tree covers every pane exactly once else falls back to a chain) and
  never half-restores a corrupt file.
- **Scrollback search** is an overlay computed from the emulator's
  `searchable_lines()` with a compiled `regex` (escaped for plain search),
  capped at 500 matches. Matches use emulator-coordinate rows so they remain
  aligned while scrolling, and the overlay renders highlights as quads plus a
  focused match colour.
- **Command palette** is a filtered, localized list of 22 actions sharing the
  same input routing as keybindings; unknown shortcut actions in config are
  ignored.
- **Input routing** is modal: splash → paste confirmation → palette → search →
  settings shell field → configured shortcuts → terminal key encoding. IME
  commits follow the same overlay order. Mouse input checks overlay hits
  (topmost first, reverse registration order), then split handles, pane focus,
  link clicks (Ctrl+click on detected URLs / OSC 8), and selection/mouse
  reporting.
- **Keybindings** map action ids to normalized shortcuts (`"Ctrl+Shift+C"`,
  `"Ctrl+Alt+Left"`, `"Ctrl++"` → `ctrl+=`); matching normalizes modifier
  order, aliases and the `Ctrl+Shift+=` form of zoom-in.
- **Drag and drop** accepts URI lists (`file://` URIs decoded and percent-
  unescaped) or plain-text paths that exist on disk, shell-quotes each path
  with single quotes, and sends them to the active pane's PTY.
- **Unsafe paste guard** checks clipboard text on paste when bracketed paste is
  off; multi-line text or dangerous commands open a move-blocking confirmation
  modal instead of sending input.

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
