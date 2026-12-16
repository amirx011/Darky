# Darky design notes

Decisions behind the native renderer. The goal is browser-engine *quality*
(retained state, display lists, layers, effects) with our own design and code:
no Servo, WebRender, Blitz, Chromium or Firefox source is copied. Only public
specifications and papers are used, and every dependency stays under a
permissive licence (MIT / Apache-2.0 / BSD / ISC / Zlib / BSL-1.0 / Unicode).

## Current architecture

```text
darky-app     winit event loop, tabs, settings, selection, input encoding
darky-term    Transport-agnostic VT emulator: bytes -> styled cell grid
darky-render  wgpu + glyphon: scene -> GPU
darky-core    PTY sessions, config file handling
darky-legacy  Original theme installer (kept for the classic look setup)
```

`darky-render` draws into a full-size offscreen `Rgba8UnormSrgb` texture and
composites it with opacity and rounded corners. Three passes:

1. quads (backgrounds, decorations, settings chrome) — one instanced draw
2. images (Kitty graphics, logos) — one instanced draw
3. glyphs (glyphon/cosmic-text) — one draw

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
(text area pixels), `CSI 16t` (cell pixels) and `CSI 18t` (rows/cols) from that.

Kitty placements store the absolute scrollback+screen line they were created on,
so images scroll with the text instead of sticking to the viewport.

## Roadmap

P0 (done): security and correctness fixes, colour pipeline, pixel snapping,
safety without `unsafe`, per-cell glyph placement, IME preedit and cursor area,
hyperlink interaction, word/line selection on absolute lines.

P1 (next): retained display list + permanent instance buffers, damage regions
from the emulator's `dirty_rows`, shaped-line text cache.

P3: `darky-layout` (node tree, flex-like + absolute + scroll) and porting
`ui.rs` off hand-written coordinates.

P4: layers, shadows, gradients, background blur, transitions.

P5: negative-z Kitty placement, rounded clips, width reflow.

Until then the renderer keeps the explicit layer order: quads, images, text,
with clip rectangles computed by the UI.
