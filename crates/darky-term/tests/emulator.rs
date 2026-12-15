use darky_term::terminal::{
    KITTY_KB_DISAMBIGUATE, KITTY_KEY_BACKSPACE, KITTY_KEY_ENTER, KITTY_KEY_ESCAPE,
    KITTY_KEY_LEFT, KITTY_KEY_UP, KITTY_MOD_ALT, KITTY_MOD_CTRL, KITTY_MOD_SHIFT,
};
use darky_term::{
    Color, CursorShape, KeyEventType, KeyInput, MouseEncoding, MouseMode, Terminal, UnderlineStyle,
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

fn view_text(term: &Terminal, row: usize, offset: usize) -> String {
    term.view_line(row, offset)
        .map(|l| {
            l.cells
                .iter()
                .map(|c| c.text())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .unwrap_or_default()
}

fn key(code: u32, mods: u8, text: Option<&str>) -> KeyInput {
    KeyInput {
        code,
        text: text.map(str::to_string),
        mods,
        ..Default::default()
    }
}

#[test]
fn prints_ascii_wide_and_combining_cells() {
    let mut t = Terminal::new(8, 2, 10);
    t.feed("a中b".as_bytes());
    assert_eq!(row_text(&t, 0), "a中b");
    assert_eq!(t.lines()[0].cells[1].width, 2);
    assert!(t.lines()[0].cells[2].is_spacer());
    assert_eq!(t.lines()[0].cells[3].ch, 'b');
    t.feed("\r\ne\u{301}".as_bytes());
    assert_eq!(row_text(&t, 1), "e\u{301}");
    assert_eq!(t.lines()[1].cells[0].text(), "e\u{301}");
    assert_eq!(row_text(&t, 0), "a中b");
    assert_eq!(t.cursor_position(), (1, 1));
    t.feed(b"\x1b[D");
    assert_eq!(t.cursor_position(), (0, 1));
    t.feed(b"\x1b[C");
    assert_eq!(t.cursor_position(), (1, 1));
}

#[test]
fn wraps_on_margin_and_handles_controls() {
    let mut t = Terminal::new(4, 3, 10);
    t.feed(b"abcdef");
    assert_eq!(row_text(&t, 0), "abcd");
    assert_eq!(row_text(&t, 1), "ef");
    assert_eq!(t.lines()[0].wrapped, true);
    assert_eq!(t.cursor_position(), (2, 1));
    t.feed(b"\r\nX");
    assert_eq!(row_text(&t, 2), "X");
    // Backspace moves the cursor without erasing; the next char overwrites.
    t.feed(b"\x08Y");
    assert_eq!(row_text(&t, 2), "Y");
    t.feed(b"\tZ");
    assert_eq!(row_text(&t, 2), "Y  Z");
    // Reverse index at the top of the screen cannot scroll the first row off.
    t.feed(b"\x1b[H\x1bM");
    assert_eq!(row_text(&t, 0), "");
    assert_eq!(row_text(&t, 1), "abcd");
}

#[test]
fn scrollback_retains_history_and_offset_views() {
    let mut t = Terminal::new(6, 2, 3);
    t.feed(b"one\r\ntwo\r\nthree\r\nfour\r\nfive");
    assert_eq!(t.rows, 2);
    assert_eq!(t.scrollback_len(), 3);
    assert_eq!(row_text(&t, 0), "four");
    assert_eq!(row_text(&t, 1), "five");
    let max = t.max_scroll_offset();
    assert_eq!(max, 3);
    assert_eq!(view_text(&t, 0, 0), "four");
    assert_eq!(view_text(&t, 0, max), "one");
    assert_eq!(view_text(&t, 1, max), "two");
    assert_eq!(view_text(&t, 0, max - 1), "two");
    assert_eq!(view_text(&t, 1, max - 1), "three");
    t.feed(b"\x1b[3J");
    // ED 3 clears scrollback but leaves the screen intact.
    assert_eq!(t.scrollback_len(), 0);
    assert_eq!(row_text(&t, 0), "four");
    assert_eq!(t.max_scroll_offset(), 0);
}

#[test]
fn sgr_attributes_and_extended_colors() {
    let mut t = Terminal::new(20, 2, 10);
    t.feed(b"\x1b[1;2;3;4;9;53;31;44mA\x1b[0m");
    t.feed(b"\x1b[38;2;1;2;3;48;5;200mB\x1b[0m");
    t.feed(b"\x1b[38:5:196;48:2::10:20:30mC\x1b[0m");
    t.feed(b"\x1b[4:2;58:5:33mD\x1b[0m");
    t.feed(b"\x1b[4:3mE\x1b[24mF\x1b[7;8;9mG\x1b[27;28;29mH");
    let cells = &t.lines()[0].cells;
    assert_eq!(cells[0].ch, 'A');
    let a = &cells[0];
    assert!(a.attrs.bold && a.attrs.dim && a.attrs.italic && a.attrs.strike && a.attrs.overline);
    assert_eq!(a.attrs.underline, UnderlineStyle::Single);
    assert_eq!(a.fg, Color::Indexed(1));
    assert_eq!(a.bg, Color::Indexed(4));
    let b = &cells[1];
    assert_eq!(b.fg, Color::Rgb(1, 2, 3));
    assert_eq!(b.bg, Color::Indexed(200));
    let c = &cells[2];
    assert_eq!(c.fg, Color::Indexed(196));
    assert_eq!(c.bg, Color::Rgb(10, 20, 30));
    let d = &cells[3];
    assert_eq!(d.attrs.underline, UnderlineStyle::Double);
    assert_eq!(d.underline_color, Color::Indexed(33));
    assert_eq!(cells[4].attrs.underline, UnderlineStyle::Curly);
    assert_eq!(cells[5].attrs.underline, UnderlineStyle::None);
    assert!(cells[6].attrs.reverse && cells[6].attrs.hidden && cells[6].attrs.strike);
    assert!(!cells[7].attrs.reverse && !cells[7].attrs.hidden && !cells[7].attrs.strike);
    // Default vs indexed vs RGB resolution against a custom theme.
    t.set_theme_colors([250, 250, 250], [10, 20, 30], [255, 0, 0], [[0u8; 3]; 16], false);
    assert_eq!(t.rgb_for(Color::Default), [250, 250, 250]);
    assert_eq!(t.bg_rgb_for(Color::Default), [10, 20, 30]);
    assert_eq!(t.rgb_for(Color::Rgb(1, 2, 3)), [1, 2, 3]);
    assert_eq!(t.rgb_for(Color::Indexed(1)), t.palette_color(1));
    assert_eq!(t.theme_cursor(), [255, 0, 0]);
}

#[test]
fn cursor_erase_and_edit_operations() {
    let mut t = Terminal::new(8, 4, 10);
    t.feed(b"abcdefgh\r\n12345678\r\nABCDEFGH\r\n");
    t.feed(b"\x1b[2;3H");
    assert_eq!(t.cursor_position(), (2, 1));
    t.feed(b"\x1b[2K");
    assert_eq!(row_text(&t, 1), "");
    t.feed(b"\x1b[2;1HABCDEFGH\x1b[2;4H\x1b[1K");
    assert_eq!(row_text(&t, 1), "    EFGH");
    t.feed(b"\x1b[2;1H\x1b[K");
    assert_eq!(row_text(&t, 1), "");
    t.feed(b"\x1b[1;1HX\x1b[1@Y\x1b[P");
    assert_eq!(row_text(&t, 0), "XYcdefg");
    t.feed(b"\x1b[2;1H\x1b[2L");
    assert_eq!(row_text(&t, 1), "");
    assert_eq!(row_text(&t, 2), "");
    t.feed(b"\x1b[1;1H\x1b[2M");
    assert_eq!(row_text(&t, 0), "");
    // Save/restore cursor and DECSCUSR.
    t.feed(b"\x1b[3;4H\x1b7\x1b[1;1H\x1b8");
    assert_eq!(t.cursor_position(), (3, 2));
    t.feed(b"\x1b[5 q");
    assert_eq!(t.cursor_shape, CursorShape::Bar);
    assert!(t.cursor_blink);
    t.feed(b"\x1b[2 q");
    assert_eq!(t.cursor_shape, CursorShape::Block);
    assert!(!t.cursor_blink);
    t.feed(b"\x1b[?25l");
    assert!(!t.cursor_visible);
    t.feed(b"\x1b[?25h");
    assert!(t.cursor_visible);
    // If/Else style cursor clamp on resize.
    t.resize(4, 2);
    assert!(t.cursor_position().0 < 4 && t.cursor_position().1 < 2);
}

#[test]
fn alt_screen_preserves_primary_and_restores_cursor() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"primary\x1b[2;3H");
    let saved_cursor = t.cursor_position();
    t.feed(b"\x1b[?1049h");
    assert!(t.alt_active());
    assert_eq!(row_text(&t, 0), "");
    t.feed(b"alt text\x1b[?1049l");
    assert!(!t.alt_active());
    assert_eq!(row_text(&t, 0), "primary");
    assert_eq!(t.cursor_position(), saved_cursor);
    // Mode 47 flips screens without touching the primary grid.
    t.feed(b"\x1b[?47halt\x1b[?47l");
    assert!(!t.alt_active());
    assert_eq!(row_text(&t, 0), "primary");
}

#[test]
fn scroll_region_scrolls_only_between_margins() {
    let mut t = Terminal::new(4, 4, 10);
    t.feed(b"1111\r\n2222\r\n3333\r\n4444");
    t.feed(b"\x1b[2;3r\x1b[3;1H\n");
    assert_eq!(row_text(&t, 0), "1111");
    assert_eq!(row_text(&t, 1), "3333");
    assert_eq!(row_text(&t, 2), "");
    assert_eq!(row_text(&t, 3), "4444");
    t.feed(b"\x1b[r");
    t.feed(b"\x1b[4;1H\nnew");
    assert_eq!(row_text(&t, 0), "3333");
    assert_eq!(row_text(&t, 3), "new");
}

#[test]
fn osc_title_cwd_hyperlinks_clipboard_and_shell_markers() {
    let mut t = Terminal::new(20, 3, 10);
    t.feed(b"\x1b]2;hello title\x07");
    assert_eq!(t.title, "hello title");
    t.feed(b"\x1b]7;file://host/tmp/some%20dir\x1b\\");
    assert_eq!(t.cwd.as_deref(), Some("/tmp/some dir"));
    t.feed(b"\x1b]8;id=7;https://example.com\x1b\\link\x1b]8;;\x1b\\ tail");
    assert_eq!(row_text(&t, 0), "link tail");
    let cell = &t.lines()[0].cells[0];
    assert_eq!(cell.hyperlink, Some(7));
    assert_eq!(t.hyperlinks.get(&7).map(String::as_str), Some("https://example.com"));
    assert_eq!(t.lines()[0].cells[5].hyperlink, None);
    t.feed(b"\x1b]52;c;aGVsbG8=\x07");
    assert_eq!(t.take_clipboard_requests(), vec![b"hello".to_vec()]);
    assert!(t.take_clipboard_requests().is_empty());
    t.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07echo hi\x1b]133;D;0\x07");
    assert!(!t.prompt_markers.is_empty());
    t.feed(b"\x07");
    assert!(t.take_bell());
    assert!(!t.take_bell());
    // Incomplete sequences do not leak into the grid.
    t.feed(b"\x1b]0;unterminated\x1b[31mred\x1b[0m");
    assert_eq!(t.title, "hello title");
    let grid: String = (0..t.rows).map(|r| row_text(&t, r)).collect();
    assert!(grid.contains("red"), "{grid:?}");
}

#[test]
fn private_modes_and_terminal_state() {
    let mut t = Terminal::new(10, 2, 10);
    t.feed(b"\x1b[?2004h\x1b[?1h\x1b[?1000h\x1b[?1006h\x1b[?1004h\x1b[?12l");
    assert!(t.bracketed_paste);
    assert!(t.app_cursor_keys);
    assert_eq!(t.mouse_mode, MouseMode::Click);
    assert_eq!(t.mouse_encoding, MouseEncoding::Sgr);
    assert!(t.focus_reporting);
    assert!(!t.cursor_blink);
    t.feed(b"\x1b[?1003h\x1b[?1015h");
    assert_eq!(t.mouse_mode, MouseMode::Move);
    assert_eq!(t.mouse_encoding, MouseEncoding::Urxvt);
    t.feed(b"\x1b[?1005h");
    assert_eq!(t.mouse_encoding, MouseEncoding::Utf8);
    t.feed(b"\x1b[?1000l\x1b[?1006h");
    assert_eq!(t.mouse_mode, MouseMode::Off);
    t.feed(b"\x1b[?2026h");
    assert!(t.synchronized_output);
    t.feed(b"\x1b[?2026l");
    assert!(!t.synchronized_output);
    t.feed(b"\x1b[?7l");
    assert!(!t.auto_wrap);
    t.feed(b"\x1b[20h");
    assert!(t.newline_mode);
    t.feed(b"\x1b[4h");
    assert!(t.insert_mode);
    let fg = t.theme_default_fg();
    let bg = t.theme_default_bg();
    t.feed(b"\x1b[?5h");
    assert_eq!(t.default_fg, bg);
    assert_eq!(t.default_bg, fg);
    t.feed(b"\x1b[?5l");
    assert_eq!(t.default_fg, fg);
    assert_eq!(t.default_bg, bg);
}

#[test]
fn parser_handles_utf8_and_invalid_bytes() {
    let mut t = Terminal::new(12, 2, 10);
    t.feed("سلام".as_bytes());
    assert_eq!(row_text(&t, 0), "سلام");
    t.feed(b"\xffA");
    assert_eq!(t.row_text_for_test(), "سلام\u{fffd}A");
    // Split UTF-8 sequence across feeds.
    t.feed(&"€".as_bytes()[..2]);
    t.feed(&"€".as_bytes()[2..]);
    assert_eq!(t.lines()[0].cells[6].ch, '€');
}

trait RowTextExt {
    fn row_text_for_test(&self) -> String;
}
impl RowTextExt for Terminal {
    fn row_text_for_test(&self) -> String {
        row_text(self, 0)
    }
}

#[test]
fn kitty_keyboard_stack_and_legacy_encoding() {
    let mut t = Terminal::new(10, 2, 10);
    // Legacy defaults.
    assert_eq!(t.encode_key(&key(KITTY_KEY_UP, 0, None)), b"\x1b[A");
    assert_eq!(
        t.encode_key(&key(KITTY_KEY_UP, KITTY_MOD_CTRL, None)),
        b"\x1b[1;5A"
    );
    assert_eq!(t.encode_key(&key('a' as u32, 0, Some("a"))), b"a");
    assert_eq!(
        t.encode_key(&key('a' as u32, KITTY_MOD_CTRL, Some("a"))),
        vec![1]
    );
    assert_eq!(
        t.encode_key(&key('b' as u32, KITTY_MOD_ALT, Some("b"))),
        b"\x1bb"
    );
    t.feed(b"\x1b[?1h");
    assert_eq!(t.encode_key(&key(KITTY_KEY_UP, 0, None)), b"\x1bOA");
    assert_eq!(
        t.encode_key(&key(KITTY_KEY_LEFT, KITTY_MOD_CTRL, None)),
        b"\x1b[1;5D"
    );

    // Query and push/pop.
    t.feed(b"\x1b[?u");
    assert_eq!(t.take_responses(), b"\x1b[?0u");
    t.feed(b"\x1b[>1u");
    assert_eq!(t.kitty_keyboard_flags(), KITTY_KB_DISAMBIGUATE);
    t.feed(b"\x1b[?u");
    assert_eq!(t.take_responses(), b"\x1b[?1u");
    t.feed(b"\x1b[>5u");
    assert_eq!(t.kitty_keyboard_flags(), 5);
    t.feed(b"\x1b[<u");
    assert_eq!(t.kitty_keyboard_flags(), 1);
    t.feed(b"\x1b[=13;2u");
    assert_eq!(t.kitty_keyboard_flags(), 1 | 13);
    t.feed(b"\x1b[=4;3u");
    assert_eq!(t.kitty_keyboard_flags(), 9);

    // Encoding under disambiguate + all keys + report events + alternate keys + associated text.
    t.feed(b"\x1b[=31;1u");
    assert_eq!(t.kitty_keyboard_flags(), 31);
    assert_eq!(
        t.encode_key(&key(KITTY_KEY_ESCAPE, 0, None)),
        b"\x1b[27;1:1u"
    );
    assert_eq!(
        t.encode_key(&key(KITTY_KEY_ENTER, 0, None)),
        b"\x1b[13;1:1u"
    );
    assert_eq!(
        t.encode_key(&KeyInput {
            code: 'a' as u32,
            text: Some("a".into()),
            ..Default::default()
        }),
        b"\x1b[97;1:1;97u"
    );
    assert_eq!(
        t.encode_key(&KeyInput {
            code: 'b' as u32,
            shifted: Some('B' as u32),
            base_layout: Some('b' as u32),
            text: Some("B".into()),
            mods: KITTY_MOD_SHIFT,
            ..Default::default()
        }),
        b"\x1b[98:66:98;2:1;66u"
    );
    assert_eq!(
        t.encode_key(&KeyInput {
            code: KITTY_KEY_BACKSPACE,
            event_type: KeyEventType::Release,
            ..Default::default()
        }),
        b"\x1b[127;1:3u"
    );
    // The stack only contains the earlier pushed values (0 then 1).
    t.feed(b"\x1b[<u");
    assert_eq!(t.kitty_keyboard_flags(), 0);
    t.feed(b"\x1b[<u");
    assert_eq!(t.kitty_keyboard_flags(), 0);
    t.feed(b"\x1b[<u");
    assert_eq!(t.kitty_keyboard_flags(), 0);
}

#[test]
fn responses_queries_and_dcs() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"\x1b[c");
    assert_eq!(t.take_responses(), b"\x1b[?62;c");
    t.feed(b"\x1b[>c");
    assert_eq!(t.take_responses(), b"\x1b[>0;2;0c");
    t.feed(b"\x1b[6n");
    assert_eq!(t.take_responses(), b"\x1b[1;1R");
    t.feed(b"\x1b[2;3H\x1b[?6n");
    assert_eq!(t.take_responses(), b"\x1b[?2;3R");
    t.feed(b"\x1b]10;?\x07");
    assert!(t.take_responses().starts_with(b"\x1b]10;rgb:"));
    t.feed(b"\x1b]11;#010203\x07\x1b]11;?\x07");
    let response = t.take_responses();
    assert!(response.starts_with(b"\x1b]11;rgb:0101/0202/0303\x1b\\"), "{response:?}");
    t.feed(b"\x1bP+q544e\x1b\\");
    let response = t.take_responses();
    assert!(response.starts_with(b"\x1bP1$r0;1m\x1b\\"), "{response:?}");
    t.set_theme_colors([1, 2, 3], [4, 5, 6], [7, 8, 9], [[0u8; 3]; 16], true);
    t.feed(b"\x1b[?996n");
    assert_eq!(t.take_responses(), b"\x1b[?996;2n");
}

#[test]
fn kitty_graphics_transfer_placement_and_delete() {
    let mut t = Terminal::new(10, 4, 10);
    t.feed(b"\x1b[2;2H");
    // Raw RGB 2x1 pixels: (255,0,0), (0,255,0).
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1;/wAAAP8A\x1b\\");
    assert_eq!(t.graphics.images.len(), 1);
    let image = t.graphics.images.values().next().unwrap();
    assert_eq!((image.width, image.height), (2, 1));
    assert_eq!(image.pixels, vec![255, 0, 0, 255, 0, 255, 0, 255]);
    assert_eq!(t.graphics.placements.len(), 1);
    let placement = &t.graphics.placements[0];
    assert_eq!((placement.cell_x, placement.cell_y), (1, 1));
    assert!(t.take_responses().starts_with(b"\x1b_Gi=1;OK\x1b\\"));

    // PNG transfer with explicit placement and chunked payload.
    let png = b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGPgEpH7DwABpAE8k4sOtwAAAABJRU5ErkJggg==";
    let (a, b) = png.split_at(20);
    let mut seq = b"\x1b_Ga=t,f=100,i=42,m=1;".to_vec();
    seq.extend_from_slice(a);
    seq.extend_from_slice(b"\x1b\\\x1b_Gm=0;");
    seq.extend_from_slice(b);
    seq.extend_from_slice(b"\x1b\\");
    t.feed(&seq);
    let img = t.graphics.images.get(&42).expect("png image stored");
    assert_eq!((img.width, img.height), (1, 1));
    assert_eq!(img.pixels, vec![10, 20, 30, 255]);
    t.feed(b"\x1b_Ga=p,i=42,c=2,r=1,x=1,y=2,z=-1;\x1b\\");
    assert_eq!(t.graphics.placements.len(), 2);
    let p = t.graphics.placements.last().unwrap();
    assert_eq!(p.image_id, 42);
    assert_eq!((p.cols, p.rows, p.x_offset, p.y_offset, p.z_index), (2, 1, 1, 2, -1));
    // Delete placements for image 42, keep image 1 + its placement.
    t.feed(b"\x1b_Ga=d,d=p,i=42\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
    assert!(t.graphics.images.contains_key(&42));
    // Delete image 1 entirely; image 42 remains.
    t.feed(b"\x1b_Ga=d,d=i,i=1\x1b\\");
    assert_eq!(t.graphics.images.len(), 1);
    assert!(t.graphics.images.contains_key(&42));
    assert!(t.graphics.placements.is_empty());
    t.feed(b"\x1b_Ga=d,d=i,i=42\x1b\\");
    assert!(t.graphics.images.is_empty());
    // Quiet mode suppresses successful replies.
    let _ = t.take_responses();
    t.feed(b"\x1b_Ga=q,i=9,q=1;\x1b\\");
    assert!(t.take_responses().is_empty());
    // Errors produce a response with an error code.
    t.feed(b"\x1b_Ga=t,f=24;i***\x1b\\");
    let response = t.take_responses();
    assert!(String::from_utf8_lossy(&response).contains("EBADB64"), "{response:?}");
}

#[test]
fn resize_preserves_content_and_tracks_dirty_state() {
    let mut t = Terminal::new(10, 2, 10);
    t.feed(b"hello\r\nwor");
    assert!(t.dirty);
    t.clear_dirty();
    assert!(!t.dirty);
    t.feed(b"!");
    assert!(t.dirty);
    t.clear_dirty();
    t.resize(4, 3);
    assert_eq!(t.cols, 4);
    assert_eq!(t.rows, 3);
    assert!(t.dirty);
    assert_eq!(row_text(&t, 0), "hell");
    assert_eq!(row_text(&t, 1), "wor!");
    assert_eq!(row_text(&t, 2), "");
    t.resize(2, 2);
    assert_eq!(t.cols, 2);
    assert_eq!(t.rows, 2);
    assert_eq!(row_text(&t, 0), "he");
    // Alternate character set maps ASCII to DEC line-drawing glyphs.
    t.feed(b"\x1b[1;1H\x1b(0q\x1b(Bq");
    assert_eq!(t.lines()[0].cells[0].ch, '─');
    assert_eq!(t.lines()[0].cells[1].ch, 'q');
}

#[test]
fn cursor_queries_origin_mode_and_tab_stops() {
    let mut t = Terminal::new(20, 5, 10);
    t.feed(b"\x1b[2;10r\x1b[?6h");
    // Origin mode homes the cursor at the scroll top (row 2, 1-based).
    assert_eq!(t.cursor_position(), (0, 1));
    t.feed(b"\x1b[2;3H");
    assert_eq!(t.cursor_position(), (2, 2));
    // Cursor position report in origin mode is relative to the margin.
    t.feed(b"\x1b[6n");
    assert!(String::from_utf8_lossy(&t.take_responses()).contains("2;3"));
    t.feed(b"\x1b[?6l\x1b[4;1H");
    assert_eq!(t.cursor_position(), (0, 3));
    t.feed(b"\x1b[3g");
    t.feed(b"\t");
    assert_eq!(t.cursor_position(), (19, 3));
}
