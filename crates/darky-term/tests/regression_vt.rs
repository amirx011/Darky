//! Regression tests for VT/CSI conformance, keyboard encoding and inline
//! graphics edge cases.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use darky_term::terminal::{KB_ALL_KEYS, KB_DISAMBIGUATE, KEY_ENTER, KEY_MOD_SHIFT, KEY_TAB};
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
fn shift_space_in_disambiguate_only_sends_plain_space() {
    let mut t = Terminal::new(20, 4, 100);
    t.feed(b"\x1b[>1u");
    assert_eq!(
        t.keyboard_protocol_flags() & KB_DISAMBIGUATE,
        KB_DISAMBIGUATE
    );
    let shift_space = KeyInput {
        code: ' ' as u32,
        text: Some(" ".to_string()),
        mods: KEY_MOD_SHIFT,
        event_type: KeyEventType::Press,
        ..Default::default()
    };
    assert_eq!(t.encode_key(&shift_space), b" ");

    // Special keys keep their CSI-u encoding under the same flags.
    let shift_enter = KeyInput {
        code: KEY_ENTER,
        mods: KEY_MOD_SHIFT,
        event_type: KeyEventType::Press,
        ..Default::default()
    };
    assert_eq!(t.encode_key(&shift_enter), b"\x1b[13;2u");
    let shift_tab = KeyInput {
        code: KEY_TAB,
        mods: KEY_MOD_SHIFT,
        event_type: KeyEventType::Press,
        ..Default::default()
    };
    assert_eq!(t.encode_key(&shift_tab), b"\x1b[9;2u");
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

#[test]
fn move_cursor_rel_respects_region_boundaries_from_outside() {
    let mut t = Terminal::new(10, 6, 100);
    t.feed(b"\x1b[?69h\x1b[3;6s\x1b[2;4r");
    // Cursor to the right of the horizontal margins (columns 2..=5).
    t.feed(b"\x1b[6;10H");
    assert_eq!(t.cursor_position(), (9, 5));
    t.feed(b"\x1b[D");
    assert_eq!(t.cursor_position(), (8, 5));
    // Moving left only clamps when entering from inside the right edge.
    t.feed(b"\x1b[6;6H");
    t.feed(b"\x1b[C");
    assert_eq!(t.cursor_position(), (5, 5));
    // Below the vertical region, horizontal movement leaves the row
    // untouched and moving up only clamps once it reaches the region top.
    t.feed(b"\x1b[6;1H");
    t.feed(b"\x1b[C");
    assert_eq!(t.cursor_position(), (1, 5));
    t.feed(b"\x1b[A");
    assert_eq!(t.cursor_position(), (1, 4));
    t.feed(b"\x1b[A");
    assert_eq!(t.cursor_position(), (1, 3));
    t.feed(b"\x1b[A");
    assert_eq!(t.cursor_position(), (1, 2));
    // Moving up stops at the top scroll margin when starting inside it.
    t.feed(b"\x1b[A");
    assert_eq!(t.cursor_position(), (1, 1));
    t.feed(b"\x1b[A");
    assert_eq!(t.cursor_position(), (1, 1));
    // Outside the region, CUU stops at the screen top instead.
    t.feed(b"\x1b[1;1H");
    t.feed(b"\x1b[A");
    assert_eq!(t.cursor_position(), (0, 0));
}

#[test]
fn mouse_move_mode_and_all_encodings_reset_independently() {
    let mut t = Terminal::new(10, 3, 100);
    t.feed(b"\x1b[?1003h");
    assert_eq!(t.mouse_mode, MouseMode::Move);
    t.feed(b"\x1b[?1000l\x1b[?1002l");
    assert_eq!(t.mouse_mode, MouseMode::Move);
    t.feed(b"\x1b[?1003l");
    assert_eq!(t.mouse_mode, MouseMode::Off);

    t.feed(b"\x1b[?1005h\x1b[?1015h\x1b[?1006h");
    assert_eq!(t.mouse_encoding, MouseEncoding::Sgr);
    // Disabling a different encoding than the active one is a no-op.
    t.feed(b"\x1b[?1005l\x1b[?1015l");
    assert_eq!(t.mouse_encoding, MouseEncoding::Sgr);
    t.feed(b"\x1b[?1006l");
    assert_eq!(t.mouse_encoding, MouseEncoding::X10);
    // Each encoding can also be toggled on its own.
    t.feed(b"\x1b[?1015h");
    assert_eq!(t.mouse_encoding, MouseEncoding::Urxvt);
    t.feed(b"\x1b[?1015l");
    assert_eq!(t.mouse_encoding, MouseEncoding::X10);
    t.feed(b"\x1b[?1005h");
    assert_eq!(t.mouse_encoding, MouseEncoding::Utf8);
    t.feed(b"\x1b[?1005l");
    assert_eq!(t.mouse_encoding, MouseEncoding::X10);
}

#[test]
fn malformed_colon_colors_consume_only_their_parameter_group() {
    let mut t = Terminal::new(10, 3, 10);
    // Malformed colon background and underline colours must not swallow the
    // trailing bold/underline/italic attributes.
    t.feed(b"\x1b[48:5;1;4mX");
    let cell = &t.lines()[0].cells[0];
    assert_eq!(cell.bg, Color::Default);
    assert!(cell.attrs.bold);
    assert_eq!(cell.attrs.underline, darky_term::UnderlineStyle::Single);

    t.feed(b"\x1b[2G\x1b[58:2:1;3mY");
    let cell = &t.lines()[0].cells[1];
    assert_eq!(cell.underline_color, Color::Default);
    assert!(cell.attrs.italic);

    // Valid colon forms still apply.
    t.feed(b"\r\x1b[38:2::1:2:3mZ");
    let cell = &t.lines()[0].cells[0];
    assert_eq!(cell.fg, Color::Rgb(1, 2, 3));
}

#[test]
fn inline_graphics_quiet_level_two_suppresses_errors_including_chunks() {
    let mut graphics = InlineGraphics::new();
    // q=2 suppresses error replies (invalid base64 here).
    graphics.handle_apc(b"Ga=t,f=32,q=2;not-base64!", (0, 0), 0, (10, 10), false);
    assert!(graphics.responses.is_empty());
    // q=1 only suppresses success replies, not errors.
    graphics.handle_apc(b"Ga=t,f=32,q=1;not-base64!", (0, 0), 0, (10, 10), false);
    assert_eq!(graphics.responses.len(), 1);
    assert!(graphics.responses[0]
        .windows(b"EBADB64".len())
        .any(|w| w == b"EBADB64"));
    graphics.responses.clear();

    // q=2 declared on the first chunk survives into the continuation chunk
    // where the malformed payload is completed.
    graphics.handle_apc(b"Ga=t,f=32,q=2,m=1;not-", (0, 0), 0, (10, 10), false);
    graphics.handle_apc(b"Gm=0;base64!", (0, 0), 0, (10, 10), false);
    assert!(
        graphics.responses.is_empty(),
        "quiet level should persist across chunks: {:?}",
        graphics.responses
    );

    // A valid chunked transfer with q=2 still succeeds silently.
    let payload = png_1x1_rgba();
    let (first, second) = payload.split_at(payload.len() / 2);
    let chunk1 = format!("Gf=32,s=1,v=1,i=9,q=2,m=1;{first}");
    let chunk2 = format!("Gm=0;{second}");
    assert!(graphics
        .handle_apc(chunk1.as_bytes(), (0, 0), 0, (10, 10), false)
        .is_none());
    assert!(graphics
        .handle_apc(chunk2.as_bytes(), (0, 0), 0, (10, 10), false)
        .is_none());
    assert!(graphics.responses.is_empty());
    assert!(graphics.images.contains_key(&9));
}

#[test]
fn resize_preserves_scrollback_content_and_pulls_history_back() {
    let mut t = Terminal::new(20, 2, 100);
    t.feed(b"alpha\r\nbeta\r\ngamma\r\ndelta\r\nepsilon");
    let line_text = |line: &darky_term::Line| {
        line.cells
            .iter()
            .map(|c| c.text())
            .collect::<String>()
            .trim_end()
            .to_string()
    };
    let history_before: Vec<String> = t
        .searchable_lines()
        .into_iter()
        .take(t.scrollback_len())
        .map(|(_, line)| line_text(line))
        .collect();
    assert!(history_before.iter().any(|line| line == "alpha"));
    assert!(history_before.iter().any(|line| line == "gamma"));
    let len_before = t.scrollback_len();

    // Narrowing clamps old rows but keeps their content; growing must not
    // pad scrollback rows back out to full window width.
    t.resize(10, 2);
    let history_after_narrow: Vec<String> = t
        .searchable_lines()
        .into_iter()
        .take(t.scrollback_len())
        .map(|(_, line)| line_text(line))
        .collect();
    assert_eq!(history_after_narrow.len(), len_before);
    assert!(history_after_narrow.iter().any(|line| line == "alpha"));
    t.resize(80, 2);
    assert!(t
        .searchable_lines()
        .into_iter()
        .take(t.scrollback_len())
        .all(|(_, line)| line.cells.len() <= 10));
    assert!(t
        .searchable_lines()
        .into_iter()
        .take(t.scrollback_len())
        .any(|(_, line)| line_text(line) == "gamma"));

    // Growing rows pulls older lines back from history instead of dropping
    // them, keeping their order.
    let len_before_grow = t.scrollback_len();
    t.resize(80, 4);
    assert!(t.scrollback_len() < len_before_grow);
    let screen: Vec<String> = t.lines().iter().map(line_text).collect();
    assert_eq!(screen[0], "beta");
    assert_eq!(screen[1], "gamma");
    assert_eq!(screen[2], "delta");
    assert_eq!(screen[3], "epsilon");
    assert!(t.scrollback_len() >= 1);
}
