//! Regression tests for VT/CSI conformance, keyboard encoding and inline
//! graphics edge cases.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use darky_term::terminal::{KB_ALL_KEYS, KB_DISAMBIGUATE, KEY_MOD_SHIFT};
use darky_term::{
    Color, InlineGraphics, KeyEventType, KeyInput, MouseEncoding, MouseMode, Terminal,
};

fn row_text(term: &Terminal, row: usize) -> String {
    term.lines()[row]
        .cells
        .iter()
        .map(|c| c.text())
        .collect::<String>()
        .trim_end()
        .to_string()
}

#[test]
fn move_cursor_rel_does_not_snap_outside_scroll_region() {
    // 10x6 screen with a scroll region rows 2..=4 (1-based).
    let mut t = Terminal::new(10, 6, 100);
    t.feed(b"\x1b[2;4r");
    // Put the cursor on the status row below the scroll region (row 5,
    // zero-based). DSR queries the stored cursor position.
    t.feed(b"\x1b[6;5H");
    assert_eq!(t.cursor_position(), (4, 5));
    // Horizontal movement must not change the row.
    t.feed(b"\x1b[C");
    assert_eq!(t.cursor_position(), (5, 5));
    t.feed(b"\x1b[D");
    assert_eq!(t.cursor_position(), (4, 5));
    // Movement further down stays on the screen, not clamped to row 4.
    t.feed(b"\x1b[B");
    assert_eq!(t.cursor_position(), (4, 5));
    // Moving up from below the region should not snap in when it does not
    // cross the top edge; from row 5 moving up 1 enters row 4 (bottom).
    t.feed(b"\x1b[A");
    assert_eq!(t.cursor_position(), (4, 4));

    // Cursor above the region moving horizontally stays above it.
    t.feed(b"\x1b[1;1H");
    assert_eq!(t.cursor_position(), (0, 0));
    t.feed(b"\x1b[C");
    assert_eq!(t.cursor_position(), (1, 0));
    // Moving up from above the region is allowed to row 0.
    t.feed(b"\x1b[A");
    assert_eq!(t.cursor_position(), (1, 0));
}

#[test]
fn move_cursor_rel_respects_declrm_margins_without_snapping() {
    let mut t = Terminal::new(10, 3, 100);
    t.feed(b"\x1b[?69h\x1b[3;6s");
    // Left margin is column 2, right exclusive 6.
    t.feed(b"\x1b[1;1H");
    assert_eq!(t.cursor_position(), (0, 0));
    t.feed(b"\x1b[C");
    assert_eq!(t.cursor_position(), (1, 0));
    // Moving right inside the margin clamps at column 5.
    t.feed(b"\x1b[4C");
    assert_eq!(t.cursor_position(), (5, 0));
    // Starting outside the left margin and moving left stays outside.
    t.feed(b"\x1b[1;1H");
    t.feed(b"\x1b[D");
    assert_eq!(t.cursor_position(), (0, 0));
}

#[test]
fn mouse_mode_and_encoding_resets_are_isolated() {
    let mut t = Terminal::new(10, 3, 100);
    t.feed(b"\x1b[?1000h\x1b[?1006h");
    assert_eq!(t.mouse_mode, MouseMode::Click);
    assert_eq!(t.mouse_encoding, MouseEncoding::Sgr);
    // Resetting an inactive mode must not clear the active one.
    t.feed(b"\x1b[?1002l");
    assert_eq!(t.mouse_mode, MouseMode::Click);
    assert_eq!(t.mouse_encoding, MouseEncoding::Sgr);
    t.feed(b"\x1b[?1000h\x1b[?1002h");
    assert_eq!(t.mouse_mode, MouseMode::Drag);
    t.feed(b"\x1b[?1000l");
    assert_eq!(t.mouse_mode, MouseMode::Drag);
    t.feed(b"\x1b[?1002l");
    assert_eq!(t.mouse_mode, MouseMode::Off);

    t.feed(b"\x1b[?1015h");
    assert_eq!(t.mouse_encoding, MouseEncoding::Urxvt);
    t.feed(b"\x1b[?1006l");
    assert_eq!(t.mouse_encoding, MouseEncoding::Urxvt);
    t.feed(b"\x1b[?1015l");
    assert_eq!(t.mouse_encoding, MouseEncoding::X10);
}

#[test]
fn cup_cha_and_decstbm_ignore_slrm_margins_without_origin_mode() {
    let mut t = Terminal::new(10, 5, 100);
    t.feed(b"\x1b[?69h\x1b[3;6s");
    assert_eq!(t.cursor_position(), (2, 0));
    // CUP full width when origin mode is off.
    t.feed(b"\x1b[1;10H");
    assert_eq!(t.cursor_position(), (9, 0));
    // CHA full width when origin mode is off.
    t.feed(b"\x1b[1G");
    assert_eq!(t.cursor_position(), (0, 0));
    t.feed(b"\x1b[10G");
    assert_eq!(t.cursor_position(), (9, 0));
    // DECSTBM resets the cursor to (0, 0) without origin mode.
    t.feed(b"\x1b[2;4r");
    assert_eq!(t.cursor_position(), (0, 0));

    // With origin mode on, CUP/CHA stay inside the margins.
    t.feed(b"\x1b[?6h");
    t.feed(b"\x1b[1;1H");
    assert_eq!(t.cursor_position(), (2, 1));
    t.feed(b"\x1b[1G");
    assert_eq!(t.cursor_position(), (2, 1));
}

#[test]
fn kitty_disambiguate_only_sends_shifted_text_not_csi_u() {
    let mut t = Terminal::new(20, 4, 100);
    t.feed(b"\x1b[>1u");
    assert_eq!(
        t.keyboard_protocol_flags() & KB_DISAMBIGUATE,
        KB_DISAMBIGUATE
    );
    let shifted_a = KeyInput {
        code: 'a' as u32,
        shifted: Some('A' as u32),
        text: Some("A".to_string()),
        mods: KEY_MOD_SHIFT,
        event_type: KeyEventType::Press,
        ..Default::default()
    };
    assert_eq!(t.encode_key(&shifted_a), b"A");

    // Report-all-keys still uses CSI-u.
    t.feed(b"\x1b[>9u");
    assert_ne!(t.keyboard_protocol_flags() & KB_ALL_KEYS, 0);
    assert_eq!(t.encode_key(&shifted_a), b"\x1b[97;2u");
}

#[test]
fn resize_keeps_scrollback_lines_trimmed() {
    let mut t = Terminal::new(20, 2, 100);
    t.feed(b"first line\r\nsecond line\r\nthird");
    assert!(t.scrollback_len() >= 1);
    let before: Vec<usize> = t
        .searchable_lines()
        .into_iter()
        .take(t.scrollback_len())
        .map(|(_, line)| line.cells.len())
        .collect();
    assert!(before.iter().all(|len| *len < 20));
    t.resize(10, 2);
    t.resize(60, 2);
    let after: Vec<usize> = t
        .searchable_lines()
        .into_iter()
        .take(t.scrollback_len())
        .map(|(_, line)| line.cells.len())
        .collect();
    assert!(
        after.iter().all(|len| *len <= 10),
        "scrollback expanded on resize: {after:?}"
    );
    assert_eq!(row_text(&t, 1), "third");
}

#[test]
fn malformed_colon_sgr_does_not_fall_through_to_semicolon_form() {
    let mut t = Terminal::new(10, 2, 10);
    // Malformed colon colour `38:2`, then attributes 5, 1, 4. Fall-through
    // used to reinterpret it as `38;5;1`, swallowing bold/underline.
    t.feed(b"\x1b[38:2;5;1;4mX");
    let cell = &t.lines()[0].cells[0];
    assert_eq!(cell.fg, Color::Default);
    assert!(cell.attrs.bold);
    assert!(cell.attrs.blink);
    assert_eq!(cell.attrs.underline, darky_term::UnderlineStyle::Single);
}

fn png_1x1_rgba() -> String {
    // 1x1 RGBA raw payload.
    STANDARD.encode([0u8, 0, 0, 255])
}

#[test]
fn inline_graphics_quiet_is_read_after_chunk_merge() {
    let mut graphics = InlineGraphics::new();
    let payload = png_1x1_rgba();
    let (first, second) = payload.split_at(payload.len() / 2);
    let chunk1 = format!("Gf=32,s=1,v=1,i=7,q=1,m=1;{first}");
    let chunk2 = format!("Gm=0;{second}");
    assert!(graphics
        .handle_apc(chunk1.as_bytes(), (0, 0), 0, (10, 10), false)
        .is_none());
    assert!(graphics
        .handle_apc(chunk2.as_bytes(), (0, 0), 0, (10, 10), false)
        .is_none());
    assert!(
        graphics.responses.is_empty(),
        "q=1 from first chunk should suppress the final OK reply: {:?}",
        graphics.responses
    );
    assert_eq!(graphics.images.len(), 1);
}

#[test]
fn inline_graphics_cell_delete_matches_bounding_box() {
    let mut graphics = InlineGraphics::new();
    let payload = png_1x1_rgba();
    let place = format!("Gf=32,s=1,v=1,i=1,a=T,c=3,r=2;{payload}");
    graphics.handle_apc(place.as_bytes(), (1, 1), 5, (10, 10), false);
    assert_eq!(graphics.placements.len(), 1);
    // Cursor at (2, 2) is inside the 3x2 bounding box (rows 5..7).
    graphics.handle_apc(b"Ga=d,d=c;", (2, 2), 6, (10, 10), false);
    assert!(graphics.placements.is_empty());
    assert_eq!(graphics.images.len(), 1, "lowercase d=c keeps images");

    // Uppercase C also purges now-unreferenced images.
    let place = format!("Gf=32,s=1,v=1,i=2,a=T,c=3,r=2;{payload}");
    graphics.handle_apc(place.as_bytes(), (1, 1), 5, (10, 10), false);
    graphics.handle_apc(b"Ga=d,d=C;", (3, 2), 6, (10, 10), false);
    assert!(graphics.placements.is_empty());
    assert!(graphics.images.is_empty());
}
