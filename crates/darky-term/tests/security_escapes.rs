//! Security regression tests for hostile escape-sequence input (QA-4).

use darky_term::Terminal;

fn assert_title_clean(title: &str) {
    assert!(
        !title.chars().any(char::is_control),
        "control character survived in title: {title:?}"
    );
}

#[test]
fn osc_titles_strip_control_characters_for_0_1_and_2() {
    let hostile = "\r\n\x01\x08\x7fHIDDEN\x1b[31mTITLE";
    for code in ["0", "1", "2"] {
        let mut t = Terminal::new(20, 3, 100);
        let seq = format!("\x1b]{code};{hostile}\x07");
        t.feed(seq.as_bytes());
        assert_title_clean(&t.title);

        // Repeating the sequence with a BEL-terminated payload and a ST
        // terminator must keep the stored title clean as well.
        t.feed(format!("\x1b]{code};ok\r\n\x01title\x1b\\").as_bytes());
        assert_title_clean(&t.title);
    }

    let mut t = Terminal::new(20, 3, 100);
    t.feed(b"\x1b]2;safe\x07\x1b]1;evil\r\n\x01\x08\x7fpayload\x07");
    assert_eq!(t.title, "safe");
}

#[test]
fn window_reporting_and_decrqcra_do_not_emit_responses() {
    let mut t = Terminal::new(20, 3, 100);
    for seq in [
        b"\x1b[20t" as &[u8],
        b"\x1b[21t",
        b"\x1b[1;1;2;3*y",
        b"\x1b[0;0;80;24*y",
        b"\x1b[?1;1;2;3*y",
    ] {
        t.feed(seq);
        let responses = t.take_responses();
        assert!(
            responses.is_empty(),
            "sequence {:?} leaked response bytes: {:?}",
            String::from_utf8_lossy(seq),
            responses
        );
    }
    assert!(t.drain_input().is_empty());
}

#[test]
fn inline_graphics_rejects_indirect_transmission_mediums() {
    for medium in ["f", "t", "s"] {
        let mut t = Terminal::new(20, 3, 100);
        let payload = format!("\x1b_Ga=t,f=32,t={medium},i=1;AAAA\x1b\\");
        t.feed(payload.as_bytes());
        let responses = t.take_responses();
        let text = String::from_utf8_lossy(&responses);
        assert!(
            text.contains("ENOTSUP"),
            "medium t={medium} was not rejected with ENOTSUP: {text:?}"
        );
        assert!(
            t.graphics.images.is_empty(),
            "medium t={medium} must not create an image"
        );
        assert!(
            t.graphics.placements.is_empty(),
            "medium t={medium} must not create a placement"
        );
    }
}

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
fn oversized_osc_titles_are_capped_and_discarded() {
    let mut t = Terminal::new(20, 3, 100);
    let mut input = Vec::new();
    input.extend_from_slice(b"\x1b]0;");
    input.extend(std::iter::repeat_n(b'A', 1_100_000)); // > 1 MiB general OSC cap
    input.push(0x07);
    t.feed(&input);
    assert!(t.title.is_empty(), "oversized OSC title must be discarded");

    // The parser must recover and accept a normal title afterwards.
    t.feed(b"\x1b]2;ok-title\x07");
    assert_eq!(t.title, "ok-title");
}

#[test]
fn oversized_osc52_is_capped_without_panicking() {
    let mut t = Terminal::new(20, 3, 100);
    // More than the 1 MiB parser cap once the `52;` prefix is included.
    let mut huge = Vec::new();
    huge.extend_from_slice(b"\x1b]52;c;");
    huge.extend(std::iter::repeat_n(b'A', 1_600_000));
    huge.push(0x07);
    t.feed(&huge);
    assert!(t.take_clipboard_requests().is_empty());

    // Within the parser cap but above the 1.4 MB clipboard payload cap.
    let mut over_payload = Vec::new();
    over_payload.extend_from_slice(b"\x1b]52;c;");
    over_payload.extend(std::iter::repeat_n(b'A', 1_400_001));
    over_payload.push(0x07);
    t.feed(&over_payload);
    assert!(t.take_clipboard_requests().is_empty());

    // Still usable after the rejected payloads.
    t.feed(b"\x1b]52;c;Y2xpcA==\x07");
    assert_eq!(t.take_clipboard_requests(), vec![b"clip".to_vec()]);
}

#[test]
fn osc52_read_requests_are_ignored_and_writes_are_bounded() {
    let mut t = Terminal::new(20, 3, 100);
    // Read requests (`?`) must never enqueue clipboard data.
    t.feed(b"\x1b]52;c;?\x07\x1b]52;p;?\x07\x1b]52;?;?\x1b\\");
    assert!(t.take_clipboard_requests().is_empty());
    // Invalid base64 is ignored.
    t.feed(b"\x1b]52;c;!!!!\x07");
    assert!(t.take_clipboard_requests().is_empty());
    // Queue depth is capped at four pending writes.
    for _ in 0..6 {
        t.feed(b"\x1b]52;c;Y2xpcA==\x07");
    }
    let requests = t.take_clipboard_requests();
    assert_eq!(requests.len(), 4);
    assert!(requests.iter().all(|data| data == b"clip"));
    // Taking the queue clears it.
    assert!(t.take_clipboard_requests().is_empty());
}

#[test]
fn oversized_dcs_and_apc_payloads_are_discarded() {
    let mut t = Terminal::new(20, 3, 100);
    // Oversized DCS (> 64 KiB) must be ignored and not wedge the parser.
    let mut dcs = Vec::new();
    dcs.extend_from_slice(b"\x1bP+q");
    dcs.extend(std::iter::repeat_n(b'4', 70_000));
    dcs.extend_from_slice(b"\x1b\\");
    dcs.extend_from_slice(b"OK");
    t.feed(&dcs);
    assert!(t.take_responses().is_empty());
    assert!(row_text(&t, 0).contains("OK"));

    // Oversized APC (> 8 MiB) must not reach inline graphics or panic.
    let mut apc = Vec::new();
    apc.extend_from_slice(b"\x1b_Gf=32;");
    apc.extend(std::iter::repeat_n(b'A', 8 * 1024 * 1024 + 64));
    apc.extend_from_slice(b"\x1b\\");
    t.feed(&apc);
    assert!(t.graphics.images.is_empty());
    assert!(t.graphics.placements.is_empty());
    t.feed(b"\r\nZ");
    assert!(row_text(&t, 1).contains('Z'));
}

#[test]
fn malformed_utf8_and_escape_sequences_do_not_panic_or_wedge_parser() {
    let mut t = Terminal::new(24, 4, 100);
    t.feed(b"\xffA"); // invalid lead byte -> replacement, then A
    assert!(row_text(&t, 0).starts_with("\u{fffd}A"));
    t.feed(b"\r\n\xe2\x82"); // truncated 3-byte sequence
    t.feed(b"B"); // stray ASCII flushes replacement before printing B
    assert!(row_text(&t, 1).starts_with("\u{fffd}B"));
    // Overlong encodings and surrogate/out-of-range code points become U+FFFD.
    t.feed(b"\r\n\xc0\xaf\xed\xa0\x80\xf4\x90\x80\x80Z");
    let row2 = row_text(&t, 2);
    assert!(row2.contains('\u{fffd}'));
    assert!(row2.ends_with('Z'));

    // Malformed CSI parameter/intermediate floods are ignored as a unit and
    // the next printable byte still renders.
    let mut csi = Vec::new();
    csi.extend_from_slice(b"\x1b[");
    csi.extend(std::iter::repeat_n(b';', 300));
    csi.push(b'm');
    csi.extend_from_slice(b"X");
    t.feed(b"\r");
    t.feed(&csi);
    assert!(row_text(&t, 2).starts_with('X'));

    // Interrupted OSC/APC/ESC sequences resynchronise cleanly.
    t.feed(b"\r\x1b]0;unterminated\x1b[38;5;1mY");
    let row = row_text(&t, 2);
    assert!(row.contains('Y'));
    t.feed(b"\r\x1b_Gf=32;chunk\x1b[0mQ");
    t.feed(b"\r\x1b\\last");
    assert!(row_text(&t, 2).contains("last"));
}
