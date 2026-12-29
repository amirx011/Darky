use darky_term::terminal::{
    KB_DISAMBIGUATE, KEY_BACKSPACE, KEY_ENTER, KEY_ESCAPE, KEY_LEFT, KEY_MOD_ALT, KEY_MOD_CTRL,
    KEY_MOD_SHIFT, KEY_TAB, KEY_UP,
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
    assert!(t.lines()[0].wrapped);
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
    t.set_theme_colors(
        [250, 250, 250],
        [10, 20, 30],
        [255, 0, 0],
        [[0u8; 3]; 16],
        false,
    );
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
    let link_id = cell.hyperlink.expect("hyperlink id");
    assert_eq!(
        t.hyperlinks.get(&link_id).map(String::as_str),
        Some("https://example.com")
    );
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
    // Resetting 1000 while 1003 is active must leave Move mode enabled.
    t.feed(b"\x1b[?1000l\x1b[?1006h");
    assert_eq!(t.mouse_mode, MouseMode::Move);
    t.feed(b"\x1b[?1003l");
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
fn keyboard_protocol_stack_and_legacy_encoding() {
    let mut t = Terminal::new(10, 2, 10);
    // Legacy defaults.
    assert_eq!(t.encode_key(&key(KEY_UP, 0, None)), b"\x1b[A");
    assert_eq!(t.encode_key(&key(KEY_UP, KEY_MOD_CTRL, None)), b"\x1b[1;5A");
    assert_eq!(t.encode_key(&key('a' as u32, 0, Some("a"))), b"a");
    assert_eq!(
        t.encode_key(&key('a' as u32, KEY_MOD_CTRL, Some("a"))),
        vec![1]
    );
    assert_eq!(
        t.encode_key(&key('b' as u32, KEY_MOD_ALT, Some("b"))),
        b"\x1bb"
    );
    t.feed(b"\x1b[?1h");
    assert_eq!(t.encode_key(&key(KEY_UP, 0, None)), b"\x1bOA");
    assert_eq!(
        t.encode_key(&key(KEY_LEFT, KEY_MOD_CTRL, None)),
        b"\x1b[1;5D"
    );

    // Query and push/pop.
    t.feed(b"\x1b[?u");
    assert_eq!(t.take_responses(), b"\x1b[?0u");
    t.feed(b"\x1b[>1u");
    assert_eq!(t.keyboard_protocol_flags(), KB_DISAMBIGUATE);
    // Disambiguate-only keeps plain Enter/Tab/Backspace legacy while still
    // reporting Escape and modified keys through CSI-u.
    assert_eq!(t.encode_key(&key(KEY_ENTER, 0, None)), b"\r");
    assert_eq!(t.encode_key(&key(KEY_TAB, 0, None)), b"\t");
    assert_eq!(t.encode_key(&key(KEY_BACKSPACE, 0, None)), vec![0x7f]);
    assert_eq!(t.encode_key(&key(KEY_ESCAPE, 0, None)), b"\x1b[27u");
    t.feed(b"\x1b[?u");
    assert_eq!(t.take_responses(), b"\x1b[?1u");
    t.feed(b"\x1b[>5u");
    assert_eq!(t.keyboard_protocol_flags(), 5);
    t.feed(b"\x1b[<u");
    assert_eq!(t.keyboard_protocol_flags(), 1);
    t.feed(b"\x1b[=13;2u");
    assert_eq!(t.keyboard_protocol_flags(), 1 | 13);
    t.feed(b"\x1b[=4;3u");
    assert_eq!(t.keyboard_protocol_flags(), 9);

    // Encoding under disambiguate + all keys + report events + alternate keys + associated text.
    t.feed(b"\x1b[=31;1u");
    assert_eq!(t.keyboard_protocol_flags(), 31);
    assert_eq!(t.encode_key(&key(KEY_ESCAPE, 0, None)), b"\x1b[27;1:1u");
    assert_eq!(t.encode_key(&key(KEY_ENTER, 0, None)), b"\x1b[13;1:1u");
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
            mods: KEY_MOD_SHIFT,
            ..Default::default()
        }),
        b"\x1b[98:66:98;2:1;66u"
    );
    assert_eq!(
        t.encode_key(&KeyInput {
            code: KEY_BACKSPACE,
            event_type: KeyEventType::Release,
            ..Default::default()
        }),
        b"\x1b[127;1:3u"
    );
    // The stack only contains the earlier pushed values (0 then 1).
    t.feed(b"\x1b[<u");
    assert_eq!(t.keyboard_protocol_flags(), 0);
    t.feed(b"\x1b[<u");
    assert_eq!(t.keyboard_protocol_flags(), 0);
    t.feed(b"\x1b[<u");
    assert_eq!(t.keyboard_protocol_flags(), 0);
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
    assert!(
        response.starts_with(b"\x1b]11;rgb:0101/0202/0303\x1b\\"),
        "{response:?}"
    );
    t.feed(b"\x1bP+q544e\x1b\\");
    assert_eq!(t.take_responses(), b"\x1bP1+r544E=6461726B79\x1b\\");
    t.feed(b"\x1bP+q524742;5463;544e\x1b\\");
    let response = t.take_responses();
    // RGB -> 8/8/8, Tc is a boolean, unknown/other? Tn resolves too.
    let text = String::from_utf8_lossy(&response).into_owned();
    assert!(text.contains("\x1bP1+r524742=382F382F38\x1b\\"), "{text:?}");
    assert!(text.contains("\x1bP1+r5463\x1b\\"), "{text:?}");
    t.feed(b"\x1bP+q58595a\x1b\\");
    assert_eq!(t.take_responses(), b"\x1bP0+r58595A\x1b\\");
    t.set_theme_colors([1, 2, 3], [4, 5, 6], [7, 8, 9], [[0u8; 3]; 16], true);
    t.feed(b"\x1b[?996n");
    assert_eq!(t.take_responses(), b"\x1b[?996;2n");
}

#[test]
fn inline_graphics_transfer_placement_and_delete() {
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
    // The assigned image id is reported back so `a=p` can reference it later.
    let reply = String::from_utf8_lossy(&t.take_responses()).into_owned();
    assert!(reply.contains("i=1") && reply.contains("OK"), "{reply:?}");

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
    assert_eq!(
        (p.cols, p.rows, p.x_offset, p.y_offset, p.z_index),
        (2, 1, 1, 2, -1)
    );
    // Delete placements for image 42, keep image 1 + its placement.
    t.feed(b"\x1b_Ga=d,d=p,i=42\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
    assert!(t.graphics.images.contains_key(&42));
    // `d=i` removes placements only; `d=I` frees the image data too.
    t.feed(b"\x1b_Ga=d,d=i,i=1\x1b\\");
    assert_eq!(t.graphics.images.len(), 2);
    assert!(t.graphics.placements.is_empty());
    t.feed(b"\x1b_Ga=d,d=I,i=1\x1b\\");
    assert_eq!(t.graphics.images.len(), 1);
    assert!(t.graphics.images.contains_key(&42));
    t.feed(b"\x1b_Ga=d,d=I,i=42\x1b\\");
    assert!(t.graphics.images.is_empty());
    // Quiet mode suppresses successful replies.
    let _ = t.take_responses();
    t.feed(b"\x1b_Ga=q,i=9,q=1;\x1b\\");
    assert!(t.take_responses().is_empty());
    // Errors produce a response with an error code.
    t.feed(b"\x1b_Ga=t,f=24;i***\x1b\\");
    let response = t.take_responses();
    assert!(
        String::from_utf8_lossy(&response).contains("EBADB64"),
        "{response:?}"
    );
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

#[test]
fn osc7_requires_an_absolute_clean_path() {
    let mut t = Terminal::new(20, 3, 10);
    t.feed(b"\x1b]7;file:///tmp/valid%20dir\x1b\\");
    assert_eq!(t.cwd.as_deref(), Some("/tmp/valid dir"));

    for sequence in [
        "\x1b]7;relative/path\x1b\\",
        "\x1b]7;file://host\x1b\\",
        "\x1b]7;file://\x1b\\",
        "\x1b]7;file:///tmp/bad%00path\x1b\\",
        "\x1b]7;file:///tmp/bad%1bpath\x1b\\",
    ] {
        t.feed(sequence.as_bytes());
        assert_eq!(t.cwd.as_deref(), Some("/tmp/valid dir"), "{sequence:?}");
    }
}

#[test]
fn rep_is_bounded() {
    let mut t = Terminal::new(4, 1100, 10);
    t.feed(b"x\x1b[5000b");
    assert_eq!(row_text(&t, 1023), "xxxx");
    assert_eq!(row_text(&t, 1024), "x");
    assert_eq!(row_text(&t, 1025), "");
}

#[test]
fn hostile_osc_strings_do_not_panic() {
    let mut t = Terminal::new(80, 24, 100);
    // Multibyte UTF-8 must never be split inside percent or hex decoding.
    t.feed("\x1b]7;file:///tmp/%aé\x07".as_bytes());
    t.feed("\x1b]11;#aébcd\x07".as_bytes());
    t.feed("\x1b]4;1;#ééé\x07".as_bytes());
    t.feed("\x1b]10;rgb:é/12/34\x07".as_bytes());
    t.feed(b"\x1b]52;c;not-base64!\x07");
    assert!(t.cwd.is_some());
    assert!(t.default_bg == [0x15, 0x1c, 0x24] || t.default_bg != [0, 0, 0]);
}

#[test]
fn inline_graphics_rejects_oversized_images() {
    let mut t = Terminal::new(80, 24, 100);
    // 60000×60000 RGBA PNG header: valid signature/IHDR, but far beyond the cap.
    t.feed(b"\x1b_Ga=t,f=100;");
    t.feed(b"iVBORw0KGgoAAAANSUhEUgAA6mAAAOpgCAYAAACA0nVCAAAAAElFTkSuQmCC");
    t.feed(b"\x1b\\");
    assert!(t.graphics.images.is_empty());
    // Raw RGBA with an enormous declared size is rejected before allocating.
    t.feed(b"\x1b_Ga=t,f=32,s=20000,v=20000;AAAA\x1b\\");
    assert!(t.graphics.images.is_empty());
}

#[test]
fn ctrl_symbol_keys_map_to_control_bytes() {
    let t = Terminal::new(10, 2, 10);
    // Legacy encoding of Ctrl+<symbol> follows the C0 mapping, not xterm's
    // `1;<mod><char>` fallback.
    for (ch, byte) in [
        (' ', 0x00u8),
        ('/', 0x1f),
        ('[', 0x1b),
        ('\\', 0x1c),
        (']', 0x1d),
        ('^', 0x1e),
        ('_', 0x1f),
        ('@', 0x00),
        ('?', 0x7f),
        ('2', 0x00),
        ('6', 0x1e),
    ] {
        let encoded = t.encode_key(&key(ch as u32, KEY_MOD_CTRL, Some(&ch.to_string())));
        assert_eq!(encoded, vec![byte], "Ctrl+{ch:?}");
    }
}

#[test]
fn window_pixel_queries_report_cell_and_screen_size() {
    let mut t = Terminal::new(80, 24, 10);
    t.cell_px = (9, 19);
    t.screen_px = (720, 456);
    t.feed(b"\x1b[14t");
    assert_eq!(t.take_responses(), b"\x1b[4;456;720t");
    t.feed(b"\x1b[16t");
    assert_eq!(t.take_responses(), b"\x1b[6;19;9t");
}

#[test]
fn inline_placement_is_pinned_to_its_absolute_line() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"\x1b[3;1H");
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1;/wAAAP8A\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
    let placed = t.graphics.placements[0].abs_row;
    assert_eq!(placed, 2);
    // Printing at the bottom pushes a line into the scrollback: the placement's
    // absolute line stays valid while the viewport start moves.
    t.feed(b"\x1b[3;1H\r\n\r\n");
    assert_eq!(t.scrolled_lines, 2);
    assert_eq!(t.graphics.placements[0].abs_row, placed);
    // C=1 keeps the cursor in place; the default (C=0) advances past it.
    t.feed(b"\x1b[1;1H");
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,C=1,c=4;/wAAAP8A\x1b\\");
    assert_eq!(t.cursor_position(), (0, 0));
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,c=4;/wAAAP8A\x1b\\");
    assert_eq!(t.cursor_position(), (4, 0));
}

#[test]
fn hyperlinks_are_dropped_when_their_cells_are_gone() {
    let mut t = Terminal::new(20, 2, 2);
    for id in 0..4200u32 {
        t.feed(format!("\x1b]8;id={id};https://example.com/{id}\x1b\\x\x1b]8;;\x1b\\").as_bytes());
    }
    assert!(
        t.hyperlinks.len() < 4200,
        "stale hyperlink targets were kept: {}",
        t.hyperlinks.len()
    );
}

#[test]
fn hyperlink_pruning_caps_live_scrollback_links() {
    let mut t = Terminal::new(20, 2, 20_000);
    let started = std::time::Instant::now();
    for id in 0..6000u32 {
        t.feed(format!("\x1b]8;;https://example.com/{id}\x1b\\x\x1b]8;;\x1b\\\r\n").as_bytes());
    }
    assert!(
        t.hyperlinks.len() <= 4096,
        "live scrollback links exceeded cap: {}",
        t.hyperlinks.len()
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "hyperlink pruning took too long: {:?}",
        started.elapsed()
    );
}

fn assert_wide_consistent(t: &Terminal) {
    for line in t.lines() {
        let len = line.cells.len();
        for (i, cell) in line.cells.iter().enumerate() {
            if cell.width == 2 {
                assert!(
                    i + 1 < len && line.cells[i + 1].is_spacer(),
                    "orphan wide head at {i}"
                );
            } else if cell.width == 0 {
                assert!(
                    i > 0 && line.cells[i - 1].width == 2,
                    "orphan spacer at {i}"
                );
            }
        }
    }
}

#[test]
fn inline_cursor_advance_natural_size_and_scroll() {
    let mut t = Terminal::new(10, 3, 10);
    t.cell_px = (10, 20);
    // 20x40 raw RGBA is 2 cells wide and 2 rows tall.
    let raw = [255u8, 0, 0, 255].repeat(20 * 40);
    let payload = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(raw)
    };
    t.feed(format!("\x1b_Ga=T,f=32,s=20,v=40,i=9;{payload}\x1b\\").as_bytes());
    assert_eq!(t.cursor_position(), (2, 1));
    // At the bottom row the advance scrolls instead of clamping.
    t.feed(b"\x1b[3;9H");
    t.feed(format!("\x1b_Ga=T,f=32,s=20,v=40,i=9,C=1;{payload}\x1b\\").as_bytes());
    assert_eq!(t.cursor_position(), (8, 2));
    t.feed(format!("\x1b_Ga=T,f=32,s=20,v=40,i=9;{payload}\x1b\\").as_bytes());
    assert_eq!(t.cursor_position(), (0, 2));
    assert!(!t.dirty_rows.is_empty());
}

#[test]
fn inline_non_display_commands_do_not_advance_cursor() {
    let mut t = Terminal::new(10, 3, 10);
    t.cell_px = (10, 20);
    t.feed(b"\x1b[2;3H");
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=5,c=1,r=1;/wAAAP8A\x1b\\");
    let after_place = t.cursor_position();
    assert_eq!(after_place, (3, 1));
    let _ = t.take_responses();
    // Query, transmit without display and delete do not move the cursor.
    t.feed(b"\x1b_Ga=q,i=5;\x1b\\");
    t.feed(b"\x1b_Ga=t,f=24,s=2,v=1,i=6,c=1,r=1;/wAAAP8A\x1b\\");
    t.feed(b"\x1b_Ga=d,d=p,i=5;\x1b\\");
    assert_eq!(t.cursor_position(), after_place);
}

#[test]
fn inline_abandoned_chunk_does_not_pollute_next_command() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"\x1b_Ga=t,f=24,s=2,v=1,i=5,m=1;AAAA\x1b\\");
    assert!(t.graphics.images.is_empty());
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=6,q=1,c=1,r=1;/wAAAP8A\x1b\\");
    assert!(t.graphics.images.contains_key(&6));
    assert!(!t.graphics.images.contains_key(&5));
    assert_eq!(t.graphics.placements.len(), 1);
    assert!(t.take_responses().is_empty());
}

#[test]
fn inline_chunk_errors_clear_stale_chunk_state() {
    // Overlong control section on a continuation/new command must abandon the
    // pending chunk instead of concatenating it onto the next clean transfer.
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"\x1b_Gf=24,s=2,v=1,m=1;AAAA\x1b\\");
    let overlong = "x".repeat(4100);
    t.feed(format!("\x1b_G{overlong};\x1b\\").as_bytes());
    t.feed(b"\x1b_Gf=24,s=2,v=1,m=0,i=8;/wAAAP8A\x1b\\");
    assert!(t.graphics.images.contains_key(&8));
    let image = &t.graphics.images[&8];
    assert_eq!((image.width, image.height), (2, 1));
    assert_eq!(image.pixels, vec![255, 0, 0, 255, 0, 255, 0, 255]);

    // Too many control entries must likewise clear the pending chunk.
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"\x1b_Gf=24,s=2,v=1,m=1;AAAA\x1b\\");
    let many = (0..65)
        .map(|i| format!("k{i}={i}"))
        .collect::<Vec<_>>()
        .join(",");
    t.feed(format!("\x1b_G{many};\x1b\\").as_bytes());
    let reply = String::from_utf8_lossy(&t.take_responses()).into_owned();
    assert!(reply.contains("EINVAL"), "{reply:?}");
    t.feed(b"\x1b_Gf=24,s=2,v=1,m=0,i=9;/wAAAP8A\x1b\\");
    assert!(t.graphics.images.contains_key(&9));
    let image = &t.graphics.images[&9];
    assert_eq!((image.width, image.height), (2, 1));
    assert_eq!(image.pixels, vec![255, 0, 0, 255, 0, 255, 0, 255]);
}

#[test]
fn inline_plot_requires_image_id() {
    let mut t = Terminal::new(10, 3, 10);
    let _ = t.take_responses();
    t.feed(b"\x1b_Ga=p,i=0;\x1b\\");
    let reply = String::from_utf8_lossy(&t.take_responses()).into_owned();
    assert!(reply.contains("EINVAL"), "{reply:?}");
    assert!(t.graphics.images.is_empty());
    assert!(t.graphics.placements.is_empty());
}

#[test]
fn inline_delete_cursor_uses_absolute_line() {
    let mut t = Terminal::new(10, 4, 10);
    t.feed(b"\x1b[2;1H");
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=1,C=1,c=1,r=1;/wAAAP8A\x1b\\");
    assert_eq!(t.graphics.placements[0].abs_row, 1);
    // Scroll two lines: the image stays on absolute line 1 (now scrollback).
    t.feed(b"\x1b[4;1H\r\n\r\n");
    assert_eq!(t.scrolled_lines, 2);
    // Same viewport cell as the old buggy compare, but a different abs line.
    t.feed(b"\x1b[2;1H\x1b_Ga=d,d=c;\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
    // A placement on the current absolute line is removed as expected.
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=1,C=1,c=1,r=1;/wAAAP8A\x1b\\");
    assert_eq!(t.graphics.placements.len(), 2);
    t.feed(b"\x1b_Ga=d,d=c;\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
}

#[test]
fn resize_pulls_history_back_without_drifting_absolute_lines() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"1\r\n2\r\n3\r\n4");
    assert_eq!(t.scrolled_lines, 1);
    t.resize(10, 4);
    assert_eq!(t.scrolled_lines, 0);
    assert_eq!(t.scrollback_len(), 0);
    assert_eq!(row_text(&t, 0), "1");
    t.resize(10, 5);
    assert_eq!(t.scrolled_lines, 0);
    assert_eq!(row_text(&t, 0), "1");
}

#[test]
fn erase_saved_lines_keeps_visible_placements() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"1\r\n2\r\n3\r\n4\r\n5");
    assert!(t.scrolled_lines >= 2);
    let before = t.scrolled_lines;
    t.feed(b"\x1b[1;1H\x1b_Ga=T,f=24,s=2,v=1,i=1,C=1,c=1,r=1;/wAAAP8A\x1b\\");
    let abs = t.graphics.placements[0].abs_row;
    assert_eq!(abs, before);
    // Fake a placement living in the scrollback.
    let mut old = t.graphics.placements[0].clone();
    old.abs_row = 0;
    t.graphics.placements.push(old);
    t.feed(b"\x1b[3J");
    assert_eq!(t.scrolled_lines, 0);
    assert_eq!(t.scrollback_len(), 0);
    assert_eq!(t.graphics.placements.len(), 1);
    assert_eq!(t.graphics.placements[0].abs_row, 0);
    assert_eq!(row_text(&t, 0), "3");
    assert_eq!(row_text(&t, 1), "4");
    assert_eq!(row_text(&t, 2), "5");
}

#[test]
fn osc8_client_ids_are_strings_and_isolated() {
    let mut t = Terminal::new(20, 2, 10);
    t.feed(b"\x1b]8;id=client-1;https://a\x1b\\A\x1b]8;;\x1b\\");
    t.feed(b"\x1b]8;;https://internal\x1b\\B\x1b]8;;\x1b\\");
    t.feed(b"\x1b]8;id=client-1;https://a2\x1b\\C\x1b]8;;\x1b\\");
    t.feed(b"\x1b]8;id=1;https://numeric\x1b\\D\x1b]8;;\x1b\\");
    let cells = &t.lines()[0].cells;
    let a = cells[0].hyperlink.unwrap();
    let b = cells[1].hyperlink.unwrap();
    let c = cells[2].hyperlink.unwrap();
    let d = cells[3].hyperlink.unwrap();
    assert_eq!(a, c);
    assert_ne!(a, b);
    assert_ne!(a, d);
    assert_ne!(b, d);
    assert_eq!(t.hyperlinks[&a], "https://a2");
    assert_eq!(t.hyperlinks[&b], "https://internal");
    assert_eq!(t.hyperlinks[&d], "https://numeric");
}

#[test]
fn prompt_markers_are_absolute_lines() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"1\r\n2\r\n3\r\n4");
    assert_eq!(t.scrolled_lines, 1);
    t.feed(b"\x1b[2;1H\x1b]133;A\x07");
    let marker = *t.prompt_markers.last().unwrap();
    assert_eq!(marker, t.scrolled_lines + 1);
    t.feed(b"\x1b[3;1H\r\n\r\n");
    assert!(t.scrolled_lines > 1);
    assert_eq!(*t.prompt_markers.last().unwrap(), marker);
}

#[test]
fn shell_integration_marks_track_prompt_command_and_output() {
    let mut t = Terminal::new(20, 4, 10);
    t.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07echo hi\r\n\x1b]133;C\x07hi\r\n\x1b]133;D;0\x07");
    let kinds: Vec<char> = t.shell_marks().iter().map(|(kind, _)| *kind).collect();
    assert_eq!(kinds, vec!['A', 'B', 'C', 'D']);
    let c_line = t.shell_marks().iter().find(|(k, _)| *k == 'C').unwrap().1;
    let d_line = t.shell_marks().iter().find(|(k, _)| *k == 'D').unwrap().1;
    assert!(d_line > c_line);
    assert!(!t.prompt_markers.contains(&c_line));
    assert!(t.prompt_markers.contains(&0));
    // Only prompt start marks are tracked for prompt navigation (not D/B/C).
    assert_eq!(t.prompt_markers, vec![0]);
}

#[test]
fn wide_cells_never_leave_orphans_after_edits() {
    let mut t = Terminal::new(8, 2, 10);
    t.feed("a中b".as_bytes());
    assert_wide_consistent(&t);
    // Delete the spacer half of the wide cell.
    t.feed(b"\x1b[1;3H\x1b[P");
    assert_wide_consistent(&t);
    assert_eq!(t.lines()[0].cells[1].ch, ' ');
    t.feed("中中".as_bytes());
    assert_wide_consistent(&t);
    // Insert in the middle of a wide glyph.
    t.feed(b"\x1b[1;1H\x1b[2@");
    assert_wide_consistent(&t);
    t.feed("中".as_bytes());
    assert_wide_consistent(&t);
    // Erase only the head half with ECH.
    t.feed(b"\x1b[1;2H\x1b[X");
    assert_wide_consistent(&t);
    // Erase range cutting a wide glyph from EL.
    t.feed("z中".as_bytes());
    t.feed(b"\x1b[1;2H\x1b[K");
    assert_wide_consistent(&t);
}

#[test]
fn xtgettcap_reports_implemented_capabilities() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"\x1bP+q536D756C78\x1b\\");
    let response = String::from_utf8_lossy(&t.take_responses()).into_owned();
    // Smulx (wavy underline) exposes a value.
    assert!(response.starts_with("\x1bP1+r536D756C78="), "{response:?}");
    t.feed(b"\x1bP+q544e\x1b\\");
    assert_eq!(t.take_responses(), b"\x1bP1+r544E=6461726B79\x1b\\");
}

#[test]
fn decslrm_margins_bound_editing_and_cursor() {
    let mut t = Terminal::new(10, 2, 10);
    t.feed(b"\x1b[1;1H0123456789");
    t.feed(b"\x1b[?69h\x1b[3;7s");
    assert_eq!(t.cursor_position(), (2, 0));
    t.feed(b"\x1b[?69$p");
    let response = String::from_utf8_lossy(&t.take_responses()).into_owned();
    assert_eq!(response, "\x1b[?69;1$y");
    // ICH inside the margins shifts only columns 3..7.
    t.feed(b"\x1b[2@");
    assert_eq!(row_text(&t, 0), "01  234789");
    // EL 2 clears only the margins, keeping columns outside them.
    t.feed(b"\x1b[1;1H\x1b[2K");
    assert_eq!(row_text(&t, 0), "01     789");
    // Cursor left/right clamp to the margins while active once inside them.
    t.feed(b"\x1b[1;3H\x1b[C\x1b[D\x1b[D");
    assert_eq!(t.cursor_position(), (2, 0));
    t.feed(b"\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C");
    assert_eq!(t.cursor_position(), (6, 0));
    // CR returns to the left margin.
    t.feed(b"\r");
    assert_eq!(t.cursor_position(), (2, 0));
    // Disabling ?69 restores the full width.
    t.feed(b"\x1b[?69l\x1b[1;1H\x1b[2K");
    assert_eq!(row_text(&t, 0), "");
}

#[test]
fn decslrm_rejects_invalid_or_disabled_margins() {
    let mut t = Terminal::new(10, 2, 10);
    // Without ?69 the CSI s is treated as save-cursor, margins stay full.
    t.feed(b"\x1b[1;1H\x1b[3;7sX");
    assert_eq!(row_text(&t, 0), "X");
    // Inverted margins are ignored.
    t.feed(b"\x1b[?69h\x1b[7;3sY");
    assert_eq!(row_text(&t, 0), "XY");
    // Resize resets margins.
    t.feed(b"\x1b[3;7s");
    t.resize(10, 3);
    t.feed(b"\x1b[1;1H\x1b[2K");
    assert_eq!(row_text(&t, 0), "");
}

#[test]
fn random_input_never_panics() {
    // Deterministic pseudo-random stream: a cheap stand-in for a fuzzer that
    // runs in normal CI. Everything except panic-freedom is undefined here.
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut t = Terminal::new(40, 10, 200);
    let mut scratch = Vec::new();
    for round in 0..400 {
        let len = (next() % 2048) as usize;
        scratch.clear();
        for _ in 0..len {
            scratch.push((next() & 0xff) as u8);
        }
        // Sprinkle in real escape-sequence heads so more of the parser is hit.
        if round % 3 == 0 {
            scratch.extend_from_slice(b"\x1b]8;id=1;https://x\x1b\\");
        }
        if round % 5 == 0 {
            scratch.extend_from_slice(b"\x1b_Ga=t,f=32,s=2,v=2;AAAA\x1b\\");
        }
        if round % 7 == 0 {
            scratch.extend_from_slice(b"\x1b[?1049h\x1b[2J\x1b[3;4r\x1b[1;31m");
        }
        t.feed(&scratch);
        if round % 11 == 0 {
            t.resize(1 + (next() % 120) as usize, 1 + (next() % 40) as usize);
        }
        if round % 13 == 0 {
            t.feed(b"\x1b[S\x1b[T\n\x1bM");
        }
        t.take_responses();
    }
}

#[test]
fn decslrm_scrolls_only_inside_margins() {
    let initial = b"0123456789\r\nabcdefghij\r\nABCDEFGHIJ\r\nklmnopqrst";
    let mut t = Terminal::new(10, 4, 10);
    t.feed(initial);
    t.feed(b"\x1b[?69h\x1b[3;7s\x1b[S");
    assert_eq!(row_text(&t, 0), "01cdefg789");
    assert_eq!(row_text(&t, 1), "abCDEFGhij");
    assert_eq!(row_text(&t, 2), "ABmnopqHIJ");
    assert_eq!(row_text(&t, 3), "kl     rst");

    let mut t = Terminal::new(10, 4, 10);
    t.feed(initial);
    t.feed(b"\x1b[?69h\x1b[3;7s\x1b[T");
    assert_eq!(row_text(&t, 0), "01     789");
    assert_eq!(row_text(&t, 1), "ab23456hij");
    assert_eq!(row_text(&t, 2), "ABcdefgHIJ");
    assert_eq!(row_text(&t, 3), "klCDEFGrst");

    let mut t = Terminal::new(10, 4, 10);
    t.feed(initial);
    t.feed(b"\x1b[?69h\x1b[3;7s\x1b[2;1H\x1b[L");
    assert_eq!(row_text(&t, 0), "0123456789");
    assert_eq!(row_text(&t, 1), "ab     hij");
    assert_eq!(row_text(&t, 2), "ABcdefgHIJ");
    assert_eq!(row_text(&t, 3), "klCDEFGrst");
    assert_eq!(t.cursor_position(), (2, 1));

    let mut t = Terminal::new(10, 4, 10);
    t.feed(initial);
    t.feed(b"\x1b[?69h\x1b[3;7s\x1b[2;1H\x1b[M");
    assert_eq!(row_text(&t, 0), "0123456789");
    assert_eq!(row_text(&t, 1), "abCDEFGhij");
    assert_eq!(row_text(&t, 2), "ABmnopqHIJ");
    assert_eq!(row_text(&t, 3), "kl     rst");
    assert_eq!(t.cursor_position(), (2, 1));
}

#[test]
fn decslrm_origin_cursor_and_backspace_respect_left_margin() {
    let mut t = Terminal::new(10, 4, 10);
    t.feed(b"\x1b[?69h\x1b[3;7s");
    t.feed(b"\x1b[?6h");
    t.feed(b"\x1b[1;1H");
    assert_eq!(t.cursor_position(), (2, 0));
    t.feed(b"\x1b[1;4H");
    assert_eq!(t.cursor_position(), (5, 0));
    t.feed(b"\x1b[1;99H");
    assert_eq!(t.cursor_position(), (6, 0));
    // Vertical origin is relative to the scroll region.
    t.feed(b"\x1b[2;3r\x1b[1;1H");
    assert_eq!(t.cursor_position(), (2, 1));
    t.feed(b"\x1b[2;1H");
    assert_eq!(t.cursor_position(), (2, 2));
    // Backspace stops at the left margin.
    t.feed(b"\x08\x08\x08X");
    assert_eq!(t.cursor_position(), (3, 2));
    assert_eq!(row_text(&t, 2), "  X");
    // Disabling origin and margins restores column zero.
    t.feed(b"\x1b[?6l\x1b[?69l\x1b[1;1H\x08Y");
    assert_eq!(t.cursor_position(), (1, 0));
    assert_eq!(row_text(&t, 0), "Y");
}

#[test]
fn erase_saved_lines_resets_scroll_offset() {
    let mut t = Terminal::new(10, 2, 10);
    t.feed(b"one\r\ntwo\r\nthree\r\nfour");
    assert!(t.scrolled_lines >= 2);
    t.scroll_offset = 1;
    t.feed(b"\x1b[3J");
    assert_eq!(t.scrolled_lines, 0);
    assert_eq!(t.scroll_offset, 0);
    assert_eq!(t.scrollback_len(), 0);
}

#[test]
fn inline_placements_are_capped_oldest_first() {
    let mut t = Terminal::new(10, 4, 10);
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=1;/wAAAP8A\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
    let original_y = t.graphics.placements[0].cell_y;
    t.feed(b"\x1b[4;1H");
    for _ in 0..1025 {
        t.feed(b"\x1b_Ga=p,i=1,c=1,r=1,C=1\x1b\\");
    }
    assert_eq!(t.graphics.placements.len(), 1024);
    assert!(t.graphics.placements.iter().all(|p| p.cell_y != original_y));
}

#[test]
fn parser_rejects_overlong_utf8_and_flushes_on_esc() {
    let mut t = Terminal::new(20, 3, 10);
    for bytes in [
        &[0xc0u8, 0xaf][..],
        &[0xe0, 0x80, 0xaf][..],
        &[0xf0, 0x80, 0x80, 0xaf][..],
        &[0xf5, 0x80, 0x80, 0x80][..],
    ] {
        t.feed(bytes);
    }
    // Truncated sequence followed by ESC must flush a replacement and still
    // process the escape sequence.
    t.feed(b"\x1b[31m");
    t.feed(b"\xe2\x82");
    t.feed(b"\x1b[0mA");
    assert!(row_text(&t, 0).ends_with('A'));
    assert!(row_text(&t, 0).contains('\u{fffd}'));
}

#[test]
fn parser_bounds_escape_intermediates_and_overflow_strings() {
    let mut t = Terminal::new(20, 3, 10);
    // Huge escape intermediate run must stay bounded and still dispatch.
    let mut seq = Vec::from(b"\x1b".as_slice());
    seq.extend(std::iter::repeat_n(b' ', 100_000));
    seq.push(b'A');
    t.feed(&seq);
    // Oversized OSC/APC/DCS payloads are discarded instead of dispatched.
    let mut osc = Vec::from(b"\x1b]0;".as_slice());
    osc.extend(std::iter::repeat_n(b'x', 1024 * 1024 + 16));
    osc.extend_from_slice(b"\x07");
    t.feed(&osc);
    assert!(t.title.is_empty());
    let mut dcs = Vec::from(b"\x1bP+q".as_slice());
    dcs.extend(std::iter::repeat_n(b'A', 64 * 1024 + 16));
    dcs.extend_from_slice(b"\x1b\\");
    t.feed(&dcs);
    let mut apc = Vec::from(b"\x1b_Ga=t,f=24,s=2,v=1,i=1;".as_slice());
    apc.extend(std::iter::repeat_n(b'A', 8 * 1024 * 1024 + 16));
    apc.extend_from_slice(b"\x1b\\");
    t.feed(&apc);
    assert!(t.graphics.images.is_empty());
    assert_eq!(row_text(&t, 0), "");
}

#[test]
fn parser_csi_private_marker_in_params_ignored() {
    let mut t = Terminal::new(10, 2, 10);
    t.feed(b"a\x1b[1?2hb");
    assert_eq!(row_text(&t, 0), "ab");
}

#[test]
fn cell_combining_marks_capped() {
    let mut t = Terminal::new(10, 2, 10);
    t.feed(b"a");
    for _ in 0..10_000 {
        t.feed("\u{0301}".as_bytes());
    }
    let extra = t.lines()[0].cells[0].extra.as_deref().unwrap_or("");
    assert!(extra.len() <= 64, "extra was {} bytes", extra.len());
}

#[test]
fn osc_color_rejects_oversized_or_signed_hex() {
    let mut t = Terminal::new(10, 2, 10);
    let before = t.default_fg;
    t.feed(b"\x1b]10;rgb:ffffffff/0/0\x1b\\");
    t.feed(b"\x1b]10;rgb:+f/0/0\x1b\\");
    assert_eq!(t.default_fg, before);
}

#[test]
fn inline_huge_rows_advance_clamped() {
    let mut t = Terminal::new(5, 3, 10);
    t.feed(b"\x1b_Ga=T,f=32,s=1,v=1,i=7,r=4294967295;/wAAAQ==\x1b\\");
    let (x, y) = t.cursor_position();
    assert!(x < t.cols && y < t.rows);
    assert!(t.scrolled_lines <= 3);
}

#[test]
fn inline_png_grayscale_quota_enforced() {
    let mut t = Terminal::new(10, 3, 10);
    // Valid PNG header: 20000x20000 grayscale, RGBA expansion is 1.6 GB.
    t.feed(b"\x1b_Ga=t,f=100;iVBORw0KGgoAAAANSUhEUgAATiAAAE4gCAAAAADGGxnl\x1b\\");
    assert!(t.graphics.images.is_empty());
    let reply = String::from_utf8_lossy(&t.take_responses()).into_owned();
    assert!(reply.contains("EDECODE"), "{reply:?}");
}

#[test]
fn inline_quiet_mode_2_and_delete_variants() {
    let mut t = Terminal::new(10, 4, 10);
    // q=2 suppresses both success and error replies.
    t.feed(b"\x1b_Ga=t,f=24,q=2;***\x1b\\");
    assert!(t.take_responses().is_empty());
    t.feed(b"\x1b_Ga=q,i=1,q=2\x1b\\");
    assert!(t.take_responses().is_empty());
    // Two images with explicit placement ids.
    t.feed(b"\x1b_Ga=t,f=24,s=2,v=1,i=10;/wAAAP8A\x1b\\");
    t.feed(b"\x1b_Ga=t,f=24,s=2,v=1,i=20;/wAAAP8A\x1b\\");
    let _ = t.take_responses();
    t.feed(b"\x1b_Ga=p,i=10,p=5,c=2,r=1\x1b\\");
    t.feed(b"\x1b_Ga=p,i=10,p=5,c=2,r=1\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
    t.feed(b"\x1b_Ga=p,i=20,p=5,c=2,r=1\x1b\\");
    assert_eq!(t.graphics.placements.len(), 2);
    // d=p with both image and placement id only removes the matching pair.
    t.feed(b"\x1b_Ga=d,d=p,i=10,p=5\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
    assert_eq!(t.graphics.placements[0].image_id, 20);
    // src_w/src_h clamp to the remaining image.
    t.feed(b"\x1b_Ga=p,i=20,p=6,X=1,Y=0,w=99,h=99,c=1,r=1\x1b\\");
    let p = t.graphics.placements.last().unwrap();
    assert_eq!((p.src_w, p.src_h), (1, 1));
    // d=I frees image data and its placements.
    t.feed(b"\x1b_Ga=d,d=I,i=20\x1b\\");
    assert!(!t.graphics.images.contains_key(&20));
    assert!(t.graphics.placements.iter().all(|p| p.image_id != 20));
}

#[test]
fn keyboard_protocol_stack_bounded() {
    let mut t = Terminal::new(10, 2, 10);
    for i in 1..=200u8 {
        t.feed(format!("\x1b[>{}u", i % 32).as_bytes());
    }
    for _ in 0..64 {
        t.feed(b"\x1b[<u");
    }
    assert_eq!(t.keyboard_protocol_flags(), 200 % 32);
    t.feed(b"\x1b[<u");
    assert_eq!(t.keyboard_protocol_flags(), 0);
}

#[test]
fn wide_cells_overwritten_at_decslrm_boundaries_leave_no_orphans() {
    let mut t = Terminal::new(10, 2, 10);
    t.feed("界界界界界".as_bytes());
    // Margins split wide glyphs at both boundaries: left0=1, right=7.
    t.feed(b"\x1b[?69h\x1b[2;7s");
    assert_eq!(t.cursor_position(), (1, 0));
    // Overwriting the spacer at the left margin must clear its head outside.
    t.feed(b"A");
    // Overwriting the head at the right edge must clear its spacer outside.
    t.feed(b"\x1b[1;7HB");
    assert_eq!(row_text(&t, 0), " A界界B 界");
    for (i, cell) in t.lines()[0].cells.iter().enumerate() {
        if cell.width == 2 {
            assert!(
                t.lines()[0].cells.get(i + 1).is_some_and(|c| c.is_spacer()),
                "orphan wide head at {i}"
            );
        } else if cell.width == 0 {
            assert!(
                i > 0 && t.lines()[0].cells[i - 1].width == 2,
                "orphan spacer at {i}"
            );
        }
    }
    assert_wide_consistent(&t);
}

#[test]
fn wide_char_overwriting_spacer_cleans_head() {
    let mut t = Terminal::new(4, 1, 10);
    t.feed("中".as_bytes());
    assert_eq!(t.lines()[0].cells[0].width, 2);
    assert!(t.lines()[0].cells[1].is_spacer());
    t.feed(b"\x1b[1G\x1b[1C");
    t.feed("文".as_bytes());
    assert_eq!(row_text(&t, 0), " 文");
    assert_eq!(t.lines()[0].cells[0].width, 1);
    assert_eq!(t.lines()[0].cells[1].width, 2);
    assert!(t.lines()[0].cells[2].is_spacer());
    assert_wide_consistent(&t);

    // One column cannot hold a two-cell glyph.
    let mut narrow = Terminal::new(1, 1, 10);
    narrow.feed("中".as_bytes());
    assert_eq!(narrow.lines()[0].cells[0].width, 1);
    assert_wide_consistent(&narrow);
}

#[test]
fn combining_mark_at_last_column_wrap_next() {
    let mut t = Terminal::new(4, 1, 10);
    t.feed("abce".as_bytes());
    t.feed("\u{0301}".as_bytes());
    assert_eq!(t.lines()[0].cells[3].text(), "e\u{0301}");
    assert_eq!(t.lines()[0].cells[2].text(), "c");
}

#[test]
fn screen_resize_clamps_saved_cursor() {
    let mut t = Terminal::new(5, 3, 10);
    t.feed(b"\x1b[3;5H\x1b7");
    t.resize(2, 2);
    t.feed(b"\x1b8");
    let (x, y) = t.cursor_position();
    assert!(x < 2 && y < 2, "cursor out of bounds: {x},{y}");
}

#[test]
fn resize_height_adjusts_saved_cursor_by_scroll_delta() {
    // Shrinking moves two top rows into scrollback (cursor -2); the saved
    // cursor must shift by the same delta even though it remains in bounds.
    let mut t = Terminal::new(5, 6, 10);
    t.feed(b"1\r\n2\r\n3\r\n4\r\n5\r\n6");
    t.feed(b"\x1b[3;1H\x1b7");
    t.feed(b"\x1b[6;1H");
    t.resize(5, 4);
    t.feed(b"\x1b8");
    assert_eq!(t.cursor_position().1, 0);

    // Growing pulls one scrollback row above the screen; saved cursor +1.
    let mut t = Terminal::new(5, 4, 10);
    t.feed(b"1\r\n2\r\n3\r\n4\n");
    assert_eq!(t.scrolled_lines, 1);
    t.feed(b"\x1b[3;1H\x1b7");
    t.resize(5, 5);
    t.feed(b"\x1b8");
    assert_eq!(t.cursor_position().1, 3);
}

#[test]
fn decslrm_insert_mode_and_cnl_cpl_respect_margins() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"\x1b[?69h\x1b[3;7s\x1b[?6h");
    // CNL/CPL/NEL return to the left margin.
    t.feed(b"\x1b[1;1H\x1b[2E");
    assert_eq!(t.cursor_position(), (2, 2));
    t.feed(b"\x1b[1F");
    assert_eq!(t.cursor_position(), (2, 1));
    t.feed(b"\x1bE");
    assert_eq!(t.cursor_position(), (2, 2));
    // DSR 6n subtracts the left margin under origin mode.
    t.feed(b"\x1b[6n");
    let reply = String::from_utf8_lossy(&t.take_responses()).into_owned();
    assert!(reply.starts_with("\x1b[3;1R"), "{reply:?}");
    // IRM shifts only within the horizontal margins.
    t.feed(b"\x1b[1;1H1234567890");
    t.feed(b"\x1b[1;1H\x1b[4hX");
    // Only columns inside the margins shift; columns 0..1 are untouched.
    assert_eq!(row_text(&t, 0), "  X1234");
    assert_eq!(row_text(&t, 1), "  67890");
    t.feed(b"\x1b[4l");
}

#[test]
fn ed2_preserves_scrollback_inline_placements() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"1\r\n2\r\n3\r\n4\r\n5");
    t.feed(b"\x1b[3;1H\x1b_Ga=T,f=24,s=2,v=1,i=1,C=1,c=1,r=1;/wAAAP8A\x1b\\");
    let abs = t.graphics.placements[0].abs_row;
    t.feed(b"\x1b[3;1H\r\n\r\n\r\n");
    let scrolled = t.scrolled_lines;
    assert!(
        abs < scrolled,
        "placement {abs} not in scrollback {scrolled}"
    );
    t.feed(b"\x1b[2J");
    assert!(t.graphics.placements.iter().any(|p| p.abs_row == abs));
}

#[test]
fn inline_delete_uppercase_p_frees_unused_image() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=1,p=1;/wAAAP8A\x1b\\");
    assert!(t.graphics.images.contains_key(&1));
    assert_eq!(t.graphics.placements.len(), 1);
    t.feed(b"\x1b_Ga=d,d=P,i=1,p=1\x1b\\");
    assert!(t.graphics.placements.is_empty());
    assert!(!t.graphics.images.contains_key(&1));
}

#[test]
fn inline_abandoned_implicit_chunk_cleared_by_delete() {
    let mut t = Terminal::new(10, 3, 10);
    let _ = t.take_responses();
    t.feed(b"\x1b_Gf=32,s=1,v=1,m=1;AAAA\x1b\\");
    t.feed(b"\x1b_Ga=d,d=a\x1b\\");
    let reply = String::from_utf8_lossy(&t.take_responses()).into_owned();
    assert!(reply.contains("OK"), "{reply:?}");
    assert!(t.graphics.images.is_empty());
    assert!(t.graphics.placements.is_empty());
    // The next transfer must start cleanly instead of inheriting stale chunk state.
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=9,q=2;/wAAAP8A\x1b\\");
    assert!(t.graphics.images.contains_key(&9));
}

#[test]
fn decaln_fills_screen_and_resets_margins() {
    let mut t = Terminal::new(6, 3, 10);
    t.feed(b"abc\r\n\x1b[2;3r\x1b[?6h\x1b[?69h\x1b[2;5s\x1b[3;2H");
    t.feed(b"\x1b#8");
    for row in 0..3 {
        assert_eq!(row_text(&t, row), "EEEEEE");
    }
    assert_eq!(t.cursor_position(), (0, 0));
    // Origin mode and vertical margins are reset, so a line feed scrolls full screen.
    t.feed(b"\x1b[3;1H\nX");
    assert_eq!(row_text(&t, 0), "EEEEEE");
    assert_eq!(row_text(&t, 1), "EEEEEE");
    assert_eq!(row_text(&t, 2), "X");
    // Horizontal margins are reset, so output can reach the final column.
    t.feed(b"\x1b[1;1H123456");
    assert_eq!(row_text(&t, 0), "123456");
}

#[test]
fn insert_delete_lines_with_oversized_count_clear_instead_of_panicking() {
    let mut t = Terminal::new(5, 3, 10);
    t.feed(b"aaaaa\r\nbbbbb\r\nccccc");
    t.feed(b"\x1b[1;1H\x1b[999L");
    for row in 0..3 {
        assert_eq!(row_text(&t, row), "", "IL row {row}");
    }
    t.feed(b"ddddd\r\neeeee\r\nfffff\x1b[1;1H\x1b[999M");
    for row in 0..3 {
        assert_eq!(row_text(&t, row), "", "DL row {row}");
    }
}

#[test]
fn insert_delete_lines_with_oversized_count_respect_horizontal_margins() {
    let mut t = Terminal::new(6, 3, 10);
    t.feed(b"abcdef\r\nghijkl\r\nmnopqr");
    t.feed(b"\x1b[?69h\x1b[2;5s");
    t.feed(b"\x1b[1;1H\x1b[999L");
    assert_eq!(row_text(&t, 0), "a    f");
    assert_eq!(row_text(&t, 1), "g    l");
    assert_eq!(row_text(&t, 2), "m    r");
    let mut t = Terminal::new(6, 3, 10);
    t.feed(b"abcdef\r\nghijkl\r\nmnopqr");
    t.feed(b"\x1b[?69h\x1b[2;5s");
    t.feed(b"\x1b[2;2H\x1b[999M");
    assert_eq!(row_text(&t, 0), "abcdef");
    assert_eq!(row_text(&t, 1), "g    l");
    assert_eq!(row_text(&t, 2), "m    r");
}

#[test]
fn decslrm_tabs_and_erase_stay_inside_margins() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"\x1b[?69h\x1b[2;4s\x1b[1;3H\t\x1b[0K\x1b[1;9H\x1b[X\x1b[1G\x1b[Z");
    let (x, _) = t.cursor_position();
    assert!((1..=3).contains(&x), "cursor escaped margins: {x}");
}

#[test]
fn line_feed_clears_pending_wrap_and_stays_below_scroll_region() {
    let mut t = Terminal::new(4, 3, 10);
    t.feed(b"abcd\nX");
    assert_eq!(row_text(&t, 1), "   X");
    assert_eq!(row_text(&t, 2), "");

    let mut t = Terminal::new(5, 4, 10);
    t.feed(b"\x1b[1;2r\x1b[4;1H\n");
    assert_eq!(t.cursor_position().1, 3);
}

#[test]
fn wide_chars_respect_autowrap_off_and_narrow_margins() {
    let mut t = Terminal::new(5, 2, 10);
    t.feed(b"\x1b[?7labcd");
    assert_eq!(t.cursor_position(), (4, 0));
    t.feed("中".as_bytes());
    assert_eq!(t.lines()[0].cells[3].ch, 'd');
    assert_eq!(row_text(&t, 0), "abcd");
    assert_eq!(t.cursor_position(), (4, 0));

    let mut t = Terminal::new(6, 2, 10);
    t.feed(b"\x1b[?69h\x1b[2;2s\x1b[1;2H");
    t.feed("中".as_bytes());
    assert_eq!(t.lines()[0].cells[2].ch, ' ');
}

#[test]
fn resize_during_alt_screen_preserves_primary_scrollback() {
    let mut t = Terminal::new(6, 4, 10);
    t.feed(b"a\r\nb\r\nc\r\nd");
    t.feed(b"\x1b[?1049h");
    t.resize(6, 2);
    t.feed(b"\x1b[?1049l");
    assert_eq!(t.scrollback_len(), 2);
    assert_eq!(row_text(&t, 0), "c");
    assert_eq!(row_text(&t, 1), "d");
}

#[test]
fn keyboard_protocol_functional_keys_keep_legacy_encodings() {
    let mut t = Terminal::new(10, 2, 10);
    t.feed(b"\x1b[>1u");
    let plain = KeyInput {
        code: KEY_UP,
        ..Default::default()
    };
    assert_eq!(t.encode_key(&plain), b"\x1b[A");
    let shifted = KeyInput {
        code: KEY_UP,
        mods: KEY_MOD_SHIFT,
        ..Default::default()
    };
    assert_eq!(t.encode_key(&shifted), b"\x1b[1;2A");
    let f5 = KeyInput {
        code: 57368,
        ..Default::default()
    };
    assert_eq!(t.encode_key(&f5), b"\x1b[15~");
}

#[test]
fn app_keypad_mode_emits_ss3_sequences() {
    let mut t = Terminal::new(8, 2, 10);
    t.feed(b"\x1b=");
    let five = KeyInput {
        code: '5' as u32,
        text: Some("5".to_string()),
        keypad: true,
        ..Default::default()
    };
    assert_eq!(t.encode_key(&five), b"\x1bOu");
    let enter = KeyInput {
        code: 13,
        text: Some("\r".to_string()),
        keypad: true,
        ..Default::default()
    };
    assert_eq!(t.encode_key(&enter), b"\x1bOM");
    t.feed(b"\x1b>");
    assert_eq!(t.encode_key(&five), b"5");
}

#[test]
fn decscusr_zero_preserves_cursor_blink_override() {
    let mut t = Terminal::new(8, 2, 10);
    t.feed(b"\x1b[?12l\x1b[0 q");
    assert!(!t.cursor_blink);
}

#[test]
fn reverse_video_survives_osc_color_reset() {
    let mut t = Terminal::new(8, 2, 10);
    t.feed(b"\x1b[?5h");
    t.feed(b"\x1b]110\x07\x1b]111\x07");
    assert_ne!(t.default_fg, t.default_bg);
}

#[test]
fn sgr_rejects_out_of_range_extended_colors() {
    let mut t = Terminal::new(8, 2, 10);
    t.feed(b"\x1b[38;5;300mA\x1b[38;2;300;0;0mB");
    assert_eq!(t.lines()[0].cells[0].fg, Color::Default);
    assert_eq!(t.lines()[0].cells[1].fg, Color::Default);
}

#[test]
fn inline_graphics_caps_image_count() {
    let mut t = Terminal::new(10, 2, 10);
    for id in 1..=600u32 {
        let seq = format!("\x1b_Ga=t,f=32,s=1,v=1,i={id};/wAAAA==\x1b\\");
        t.feed(seq.as_bytes());
    }
    assert!(t.graphics.images.len() <= 512);
}

#[test]
fn malformed_extended_colors_do_not_leak_sgr_parameters() {
    let mut t = Terminal::new(8, 2, 10);
    t.feed(b"\x1b[38;5mA\x1b[0m");
    t.feed(b"\x1b[48;2;1;2mB\x1b[0m");
    t.feed(b"\x1b[38;2;300;0;0;1mC\x1b[0m");
    t.feed(b"\x1b[58;5mD\x1b[0m");
    let cells = &t.lines()[0].cells;
    assert_eq!(cells[0].fg, Color::Default);
    assert!(!cells[0].attrs.blink);
    assert_eq!(cells[1].bg, Color::Default);
    assert!(!cells[1].attrs.blink);
    assert_eq!(cells[2].fg, Color::Default);
    assert!(cells[2].attrs.bold);
    assert_eq!(cells[3].underline_color, Color::Default);
    assert!(!cells[3].attrs.blink);
}

#[test]
fn osc8_rejects_oversized_uris_and_client_ids() {
    let mut t = Terminal::new(20, 2, 10);
    let long_uri = format!("https://example.com/{}", "a".repeat(9000));
    t.feed(format!("\x1b]8;;{long_uri}\x1b\\x\x1b]8;;\x1b\\").as_bytes());
    assert!(t.hyperlinks.is_empty());
    assert_eq!(t.lines()[0].cells[0].hyperlink, None);

    let long_id = "i".repeat(300);
    t.feed(format!("\x1b]8;id={long_id};https://ok.example/\x1b\\y\x1b]8;;\x1b\\").as_bytes());
    assert_eq!(t.hyperlinks.len(), 1);
    let id = t.lines()[0].cells[1].hyperlink.expect("hyperlink id");
    assert_eq!(
        t.hyperlinks.get(&id).map(String::as_str),
        Some("https://ok.example/")
    );
}

#[test]
fn response_buffering_is_atomic_at_capacity() {
    let mut probe = Terminal::new(10, 2, 10);
    probe.feed(b"\x1b]10;?\x07");
    let response = probe.responses.clone();
    assert!(!response.is_empty());

    let mut t = Terminal::new(10, 2, 10);
    let mut stopped = false;
    for _ in 0..10_000 {
        let before = t.responses.len();
        t.feed(b"\x1b]10;?\x07");
        let after = t.responses.len();
        if after == before {
            stopped = true;
            break;
        }
        assert_eq!(
            after - before,
            response.len(),
            "response was truncated at capacity (before={before}, after={after})"
        );
        assert!(after <= 64 * 1024);
    }
    assert!(stopped, "response buffer never reached capacity");
    assert!(t.responses.len() > 64 * 1024 - response.len());
    assert!(t.responses.len() <= 64 * 1024);
    let full_responses = t.responses.len() / response.len();
    assert_eq!(t.responses.len(), full_responses * response.len());
}

#[test]
fn osc_titles_and_hyperlinks_strip_controls_and_cap_length() {
    let mut t = Terminal::new(20, 2, 10);
    t.feed(b"\x1b]2;he\r\nl\x01l\x08\x7fo\x07");
    assert_eq!(t.title, "hello");
    t.feed(b"\x1b]0;other title\x1b\\");
    assert_eq!(t.title, "other title");
    let huge = "A".repeat(12_000);
    t.feed(format!("\x1b]2;{huge}\x07").as_bytes());
    assert_eq!(t.title.chars().count(), 256);
    assert!(t.title.bytes().all(|b| b == b'A'));

    t.feed(b"\x1b]8;;https://exa\nmple.com\r\x01\x1b\\x\x1b]8;;\x1b\\");
    let id = t.lines()[0].cells[0].hyperlink.expect("hyperlink id");
    let url = t.hyperlinks.get(&id).expect("hyperlink target");
    assert_eq!(url, "https://example.com");
    assert!(!url.chars().any(char::is_control));
}

#[test]
fn restore_cursor_without_saved_state_resets_charset_and_origin() {
    let mut t = Terminal::new(8, 2, 10);
    t.feed(b"\x1b[3;1H\x1b[?6h\x1b(0\x1b8q");
    assert_eq!(t.cursor_position(), (1, 0));
    assert_eq!(row_text(&t, 0), "q");
}

#[test]
fn charsets_g0_and_g1_are_independent() {
    let mut t = Terminal::new(8, 2, 10);
    // G0 is graphics, G1 is still ASCII: SO must print plain ASCII.
    t.feed(b"\x1b(0\x0eq");
    assert_eq!(row_text(&t, 0), "q");
    // SI selects G0 again, which still maps 'q' to a line-drawing glyph.
    t.feed(b"\x0fq");
    assert_eq!(row_text(&t, 0), "q\u{2500}");

    let mut t = Terminal::new(8, 2, 10);
    // Designating G1 as graphics leaves G0 ASCII.
    t.feed(b"\x1b)0\x0eq\x0fq");
    assert_eq!(row_text(&t, 0), "\u{2500}q");
}

#[test]
fn del_inside_escape_and_csi_sequences_is_ignored() {
    let mut t = Terminal::new(8, 2, 10);
    t.feed(b"\x1b[31\x7f;1mX");
    let cell = &t.lines()[0].cells[0];
    assert_eq!(cell.ch, 'X');
    assert_eq!(cell.fg, Color::Indexed(1));
    assert!(cell.attrs.bold);

    let mut t = Terminal::new(8, 2, 10);
    t.feed(b"\x1b\x7f[32mY");
    let cell = &t.lines()[0].cells[0];
    assert_eq!(cell.ch, 'Y');
    assert_eq!(cell.fg, Color::Indexed(2));
}

#[test]
fn osc133_on_alt_screen_does_not_leak_to_primary() {
    let mut t = Terminal::new(10, 3, 10);
    t.feed(b"\x1b[?1049h\x1b]133;A\x07\x1b]133;C\x07\x1b[?1049l");
    assert!(t.prompt_markers.is_empty());
    assert!(t.shell_marks().is_empty());
}

#[test]
fn hyperlink_pruning_keeps_saved_cursor_link() {
    let mut t = Terminal::new(10, 2, 10);
    t.feed(b"\x1b]8;;https://saved.example\x1b\\\x1b7\x1b]8;;\x1b\\");
    for i in 0..4096u32 {
        t.feed(format!("\x1b]8;;https://example.com/{i}\x1b\\\x1b]8;;\x1b\\").as_bytes());
    }
    assert!(t.hyperlinks.len() <= 2, "len={}", t.hyperlinks.len());
    t.feed(b"\x1b8Z");
    let id = t.lines()[0].cells[0]
        .hyperlink
        .expect("restored cursor keeps its hyperlink");
    assert_eq!(
        t.hyperlinks.get(&id).map(String::as_str),
        Some("https://saved.example")
    );
}

#[test]
fn scrollback_trim_prunes_stale_placements_and_markers() {
    let mut t = Terminal::new(10, 2, 2);
    t.feed(b"\x1b]133;A\x07");
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=1,C=1,c=1,r=1;/wAAAP8A\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
    assert_eq!(t.prompt_markers, vec![0]);
    t.feed(b"x\r\n1\r\n2\r\n3\r\n4");
    let oldest = t.scrolled_lines.saturating_sub(t.scrollback_len() as u64);
    assert!(oldest > 0);
    assert!(t.graphics.placements.is_empty());
    assert!(t.prompt_markers.iter().all(|&m| m >= oldest));
    assert!(t.shell_marks().iter().all(|(_, m)| *m >= oldest));
}

#[test]
fn alt_screen_placements_scroll_with_text_and_survive_ed3_rebase() {
    let mut t = Terminal::new(10, 4, 10);
    // Give primary a scrollback line so scrolled_lines is non-zero.
    t.feed(b"1\r\n2\r\n3\r\n4\n");
    assert_eq!(t.scrolled_lines, 1);
    t.feed(b"\x1b[?1049h\x1b[2;1H");
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=1,C=1,c=1,r=1;/wAAAP8A\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
    assert_eq!(t.graphics.placements[0].abs_row - t.scrolled_lines, 1);

    // Alt-screen scroll-up moves the image anchor up one row.
    t.feed(b"\x1b[4;1H\n");
    assert_eq!(t.graphics.placements.len(), 1);
    assert_eq!(t.graphics.placements[0].abs_row - t.scrolled_lines, 0);

    // Scroll-down moves it back down.
    t.feed(b"\x1b[1T");
    assert_eq!(t.graphics.placements.len(), 1);
    assert_eq!(t.graphics.placements[0].abs_row - t.scrolled_lines, 1);

    // ED 3 rebases absolute rows; the alt-screen image must stay on row 1.
    t.feed(b"\x1b[3J");
    assert_eq!(t.scrolled_lines, 0);
    assert_eq!(t.graphics.placements.len(), 1);
    assert_eq!(t.graphics.placements[0].abs_row, 1);
}

#[test]
fn ech_does_not_erase_outside_decslrm_margins() {
    let mut t = Terminal::new(10, 2, 10);
    t.feed(b"abcdefghij\r\nklmnopqrst");
    t.feed(b"\x1b[?69h\x1b[3;7s");
    // Cursor left of the left margin: columns 0..2 must be untouched, and
    // erasure stops at the right margin.
    t.feed(b"\x1b[1;1H\x1b[99X");
    assert_eq!(row_text(&t, 0), "ab     hij");
    // Cursor right of the right margin: nothing may be erased past it.
    t.feed(b"\x1b[2;9H\x1b[99X");
    assert_eq!(row_text(&t, 1), "klmnopqrst");
}

#[test]
fn resize_resizes_scrollback_and_preserves_alt_placement_row() {
    let mut t = Terminal::new(8, 4, 10);
    t.feed(b"11111111\r\n22222222\r\n33333333\r\n44444444\r\n55555555");
    assert!(t.scrollback_len() >= 1);
    t.resize(4, 4);
    for i in 0..t.scrollback_len() {
        let line = t.view_line(i, t.max_scroll_offset()).unwrap();
        assert_eq!(line.cells.len(), 4);
    }

    let mut t = Terminal::new(10, 4, 10);
    t.feed(b"1\r\n2\r\n3\r\n4");
    t.feed(b"\x1b[?1049h\x1b[3;1H");
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=1,C=1,c=1,r=1;/wAAAP8A\x1b\\");
    let placement = &t.graphics.placements[0];
    assert!(placement.alt_screen);
    let row_before = placement.abs_row - t.scrolled_lines;
    t.resize(10, 2);
    assert_eq!(t.scrolled_lines, 2);
    let placement = &t.graphics.placements[0];
    assert_eq!(placement.abs_row - t.scrolled_lines, row_before);
    t.resize(10, 4);
    assert_eq!(t.scrolled_lines, 0);
    let placement = &t.graphics.placements[0];
    assert_eq!(placement.abs_row - t.scrolled_lines, row_before);
}

#[test]
fn origin_mode_cha_vpa_and_inline_cursor_move_once() {
    let mut t = Terminal::new(10, 5, 10);
    t.feed(b"\x1b[2;4r\x1b[?69h\x1b[3;8s\x1b[?6h");
    assert_eq!(t.cursor_position(), (2, 1));
    // CHA is relative to the left margin but must keep the absolute row.
    t.feed(b"\x1b[5G");
    assert_eq!(t.cursor_position(), (6, 1));
    // VPA is relative to scroll top but must keep the absolute column.
    t.feed(b"\x1b[2d");
    assert_eq!(t.cursor_position(), (6, 2));
    // Inline graphics cursor advancement is already an absolute cell.
    t.feed(b"\x1b[1;2H");
    assert_eq!(t.cursor_position(), (3, 1));
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=7,c=1,r=1;/wAAAP8A\x1b\\");
    assert_eq!(t.cursor_position(), (4, 1));
}

#[test]
fn overlong_escape_intermediates_are_ignored() {
    let mut t = Terminal::new(6, 2, 10);
    t.feed(b"A");
    let mut seq = b"\x1b#".to_vec();
    seq.extend(std::iter::repeat_n(b'*', 16));
    seq.push(b'8');
    t.feed(&seq);
    // The malformed DECALN must not fill the screen with 'E'. The parser
    // ignores through the next final byte, so B terminates the ignored
    // sequence and C prints normally.
    assert_eq!(row_text(&t, 0), "A");
    t.feed(b"BC");
    assert_eq!(row_text(&t, 0), "AC");
}

#[test]
fn disabling_autowrap_does_not_wrap_pending_character() {
    let mut t = Terminal::new(4, 1, 10);
    t.feed(b"abcd");
    assert_eq!(t.cursor_position(), (3, 0));
    t.feed(b"\x1b[?7l");
    t.feed(b"e");
    assert_eq!(row_text(&t, 0), "abce");
    assert_eq!(t.cursor_position(), (3, 0));
    assert_eq!(t.scrollback_len(), 0);
}

#[test]
fn alt_screen_placements_are_isolated_from_primary_and_leave() {
    let mut t = Terminal::new(10, 4, 10);
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=1,C=1,c=1,r=1;/wAAAP8A\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
    assert!(!t.graphics.placements[0].alt_screen);
    t.feed(b"\x1b[?1049h\x1b_Ga=T,f=24,s=2,v=1,i=1,C=1,c=1,r=1;/wAAAP8A\x1b\\");
    assert_eq!(t.graphics.placements.len(), 2);
    // ED2 on the alt screen must leave the primary placement alone.
    t.feed(b"\x1b[2J");
    assert_eq!(t.graphics.placements.len(), 1);
    assert!(!t.graphics.placements[0].alt_screen);
    // A new alt placement disappears on leave and re-entry.
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=1,C=1,c=1,r=1;/wAAAP8A\x1b\\");
    assert_eq!(t.graphics.placements.len(), 2);
    t.feed(b"\x1b[?1049l");
    assert_eq!(t.graphics.placements.len(), 1);
    t.feed(b"\x1b[?1049h");
    assert_eq!(t.graphics.placements.len(), 1);
    assert!(t.graphics.placements.iter().all(|p| !p.alt_screen));
}

#[test]
fn alt_screen_placement_eviction_and_delete_do_not_touch_primary() {
    let mut t = Terminal::new(10, 4, 10);
    t.feed(b"\x1b_Ga=T,f=24,s=2,v=1,i=1,p=1,C=1,c=1,r=1;/wAAAP8A\x1b\\");
    t.feed(b"\x1b[?1049h");
    for id in 2..=1025u32 {
        let seq = format!("\x1b_Ga=p,i=1,p={id},c=1,r=1,q=1\x1b\\");
        t.feed(seq.as_bytes());
    }
    assert_eq!(t.graphics.placements.len(), 1025);
    assert!(t
        .graphics
        .placements
        .iter()
        .any(|p| p.placement_id == 1 && !p.alt_screen));
    // Delete commands on alt affect only the alt screen.
    t.feed(b"\x1b_Ga=d,d=p,p=2,q=1\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1024);
    assert!(t.graphics.placements.iter().all(|p| p.placement_id != 2));
    t.feed(b"\x1b_Ga=d,d=I,i=1,q=1\x1b\\");
    assert_eq!(t.graphics.placements.len(), 1);
    assert!(t.graphics.images.contains_key(&1));
    t.feed(b"\x1b[?1049l");
    assert_eq!(t.graphics.placements.len(), 1);
    assert_eq!(t.graphics.placements[0].placement_id, 1);
    assert!(!t.graphics.placements[0].alt_screen);
}

#[test]
fn inline_graphics_responses_obey_terminal_cap() {
    let mut t = Terminal::new(10, 4, 10);
    for _ in 0..5000 {
        t.feed(b"\x1b_Ga=q,i=1;\x1b\\");
    }
    let replies = t.take_responses();
    assert!(!replies.is_empty());
    assert!(replies.len() <= 64 * 1024, "len={}", replies.len());
    // Replies are still delivered normally when under the cap.
    t.feed(b"\x1b_Ga=q,i=1,q=0;\x1b\\");
    assert_eq!(t.take_responses(), b"\x1b_Gi=1;OK\x1b\\");
}

#[test]
fn combining_mark_marks_target_row_dirty() {
    let mut t = Terminal::new(4, 2, 10);
    t.feed("a".as_bytes());
    t.clear_dirty();
    t.feed("\u{0301}".as_bytes());
    assert!(t.dirty);
    assert!(t.dirty_rows[0]);
    assert!(!t.dirty_rows[1]);
    assert_eq!(t.lines()[0].cells[0].text(), "a\u{0301}");
}

#[test]
fn malformed_osc4_pairs_do_not_desync_indices() {
    let mut t = Terminal::new(8, 2, 10);
    let original = t.palette_color(1);
    t.feed(b"\x1b]4;bad;1;rgb:ff/00/00\x1b\\");
    assert_eq!(t.palette_color(1), original);
    t.feed(b"\x1b]4;bad;1;2;rgb:ff/00/00\x1b\\");
    assert_eq!(t.palette_color(2), [255, 0, 0]);
    assert_eq!(t.palette_color(1), original);
}

#[test]
fn alt_screen_preserves_primary_scroll_offset() {
    let mut t = Terminal::new(4, 2, 10);
    t.feed(b"1\r\n2\r\n3\r\n4\r\n5");
    assert!(t.scrollback_len() >= 2);
    t.scroll_offset = 1;
    t.feed(b"\x1b[?1049h");
    assert_eq!(t.scroll_offset, 0);
    t.feed(b"alt");
    t.feed(b"\x1b[?1049l");
    assert_eq!(t.scroll_offset, 1);
}

#[test]
fn decslrm_under_origin_mode_keeps_cursor_in_scroll_region() {
    let mut t = Terminal::new(10, 5, 10);
    t.feed(b"\x1b[2;4r\x1b[?6h\x1b[?69h\x1b[3;8s");
    assert_eq!(t.cursor_position(), (2, 1));
}

#[test]
fn il_and_dl_outside_scroll_region_leave_cursor_unchanged() {
    let mut t = Terminal::new(6, 4, 10);
    t.feed(b"\x1b[2;3r\x1b[4;3H");
    assert_eq!(t.cursor_position(), (2, 3));
    t.feed(b"\x1b[2L");
    assert_eq!(t.cursor_position(), (2, 3));
    t.feed(b"\x1b[2M");
    assert_eq!(t.cursor_position(), (2, 3));
    // Above the scrolling region as well.
    t.feed(b"\x1b[1;3H\x1b[L");
    assert_eq!(t.cursor_position(), (2, 0));
    t.feed(b"\x1b[M");
    assert_eq!(t.cursor_position(), (2, 0));
}
