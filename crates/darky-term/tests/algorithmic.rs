//! Algorithmic edge-case regression tests for the VT emulator.

use darky_term::{Cell, Terminal};

fn assert_wide_consistent(t: &Terminal) {
    for (row_index, line) in t.lines().iter().enumerate() {
        for (i, cell) in line.cells.iter().enumerate() {
            if cell.width == 2 {
                assert!(
                    line.cells.get(i + 1).is_some_and(Cell::is_spacer),
                    "row {row_index}: wide head at column {i} has no trailing spacer"
                );
            } else if cell.width == 0 {
                assert!(
                    i > 0 && line.cells[i - 1].width == 2,
                    "row {row_index}: orphaned wide spacer at column {i}"
                );
            }
        }
    }
}

fn place_image(t: &mut Terminal, id: u32) {
    let seq = format!("\x1b_Ga=T,f=24,s=2,v=1,i={id},C=1,c=1,r=1;/wAAAP8A\x1b\\");
    t.feed(seq.as_bytes());
    let _ = t.take_responses();
    assert!(
        t.graphics.placements.iter().any(|p| p.image_id == id),
        "placement {id} was not created"
    );
}

#[test]
fn alt_screen_image_anchors_track_scroll_resize_and_ed3() {
    let mut t = Terminal::new(12, 4, 10);
    // Establish primary scrollback so scrolled_lines is non-zero.
    t.feed(b"p1\r\np2\r\np3\r\np4\n");
    assert_eq!(t.scrolled_lines, 1);
    t.feed(b"\x1b[?1049h");
    assert!(t.alt_active());

    // Anchor one placement on row 1 and another on the bottom row.
    t.feed(b"\x1b[2;1H");
    place_image(&mut t, 1);
    t.feed(b"\x1b[4;1H");
    place_image(&mut t, 2);

    let anchor = |t: &Terminal, id: u32| -> u64 {
        let p = t
            .graphics
            .placements
            .iter()
            .find(|p| p.image_id == id)
            .expect("placement exists");
        assert!(p.alt_screen, "alt placement flag lost");
        p.abs_row.saturating_sub(t.scrolled_lines)
    };
    assert_eq!(anchor(&t, 1), 1);
    assert_eq!(anchor(&t, 2), 3);

    // Scroll up one row: row 1 moves to row 0; bottom placement moves to row 2.
    t.feed(b"\x1b[4;1H\n");
    assert_eq!(anchor(&t, 1), 0);
    assert_eq!(anchor(&t, 2), 2);

    // Scroll down one row: anchors move back down.
    t.feed(b"\x1b[1T");
    assert_eq!(anchor(&t, 1), 1);
    assert_eq!(anchor(&t, 2), 3);

    // Scrolling a placement off the region hides it without dropping the entry
    // (id-based delete/eviction bookkeeping stays consistent).
    for _ in 0..4 {
        t.feed(b"\x1b[4;1H\n");
    }
    let bottom = t
        .graphics
        .placements
        .iter()
        .find(|p| p.image_id == 2)
        .expect("scrolled-off placement kept");
    assert!(
        bottom.hidden,
        "placement scrolled past the bottom must hide"
    );

    // Place a fresh visible anchor for the resize/ED3 checks.
    t.feed(b"\x1b[2;1H");
    place_image(&mut t, 3);

    // Resizing shrinks primary height, pushing a primary line into scrollback
    // and changing scrolled_lines; the alt anchor keeps its screen row.
    let row_before = anchor(&t, 3);
    let scrolled_before = t.scrolled_lines;
    t.resize(12, 2);
    assert_ne!(
        t.scrolled_lines, scrolled_before,
        "resize should change primary scrollback"
    );
    assert_eq!(anchor(&t, 3), row_before);
    // Growing back pulls history from scrollback and must preserve the row too.
    t.resize(12, 4);
    assert_eq!(anchor(&t, 3), row_before);
    // Width-only resize leaves absolute-page anchors unchanged.
    t.resize(16, 4);
    t.resize(12, 4);
    assert_eq!(anchor(&t, 3), row_before);

    // ED 3 clears primary scrollback and rebases absolute lines; the alt
    // placement stays pinned to the same visible row after rebasing.
    let visible_row = anchor(&t, 3);
    t.feed(b"\x1b[3J");
    assert_eq!(t.scrolled_lines, 0);
    assert_eq!(t.scrollback_len(), 0);
    assert_eq!(anchor(&t, 3), visible_row);
    assert!(
        !t.graphics
            .placements
            .iter()
            .find(|p| p.image_id == 3)
            .unwrap()
            .hidden
    );
}

fn margin_terminal() -> Terminal {
    let mut t = Terminal::new(12, 6, 10);
    let rows = [
        "aa界界界界zz".to_string(),
        "bb界A界B界zz".to_string(),
        "cc😀ab😀cdzz".to_string(),
        "dd界界abcdzz".to_string(),
        "ee界界界界zz".to_string(),
        "ff界界界界zz".to_string(),
    ];
    // Write rows without letting the terminal wrap the final columns away.
    for (i, row) in rows.iter().enumerate() {
        t.feed(format!("\x1b[{};1H{}", i + 1, row).as_bytes());
    }
    assert_wide_consistent(&t);
    // Vertical scroll region rows 1..=3 (0-based), horizontal columns 2..=9.
    t.feed(b"\x1b[2;4r");
    t.feed(b"\x1b[?69h");
    t.feed(b"\x1b[3;10s");
    t
}

fn snapshot_outside(t: &Terminal) -> Vec<Vec<Cell>> {
    fn masked(line: &darky_term::Line) -> Vec<Cell> {
        let mut out = line.cells.clone();
        // Mask the active rectangle: rows checked separately, columns 2..10 here.
        for cell in out.iter_mut().take(10).skip(2) {
            *cell = Cell::default();
        }
        out
    }
    let mut snap = Vec::new();
    for (row, line) in t.lines().iter().enumerate() {
        if row == 1 || row == 2 || row == 3 {
            snap.push(masked(line));
        } else {
            snap.push(line.cells.clone());
        }
    }
    snap
}

fn assert_outside_unchanged(t: &Terminal, before: &[Vec<Cell>]) {
    let after = snapshot_outside(t);
    assert_eq!(before.len(), after.len());
    for (row, (want, got)) in before.iter().zip(after.iter()).enumerate() {
        assert_eq!(
            want, got,
            "cells outside the active margins changed on row {row}"
        );
    }
}

fn assert_in_margin_rows_wide(t: &Terminal) {
    assert_wide_consistent(t);
}

#[test]
fn margins_with_wide_characters_preserve_invariants_for_edit_operations() {
    // Each operation runs on a fresh terminal so failures are isolated and the
    // outside-region snapshot compares against the original content.
    let operations: &[(&str, &[u8])] = &[
        ("ICH", b"\x1b[2;3H\x1b[2@"),
        ("DCH", b"\x1b[2;3H\x1b[2P"),
        ("IL", b"\x1b[2;3H\x1b[2L"),
        ("DL", b"\x1b[2;3H\x1b[2M"),
        ("ECH", b"\x1b[2;3H\x1b[20X"),
        ("insert wide", "\x1b[2;4H\x1b[4h界中".as_bytes()),
        ("insert emoji", "\x1b[3;4H\x1b[4h😀文".as_bytes()),
    ];

    for (name, seq) in operations {
        let mut t = margin_terminal();
        let before = snapshot_outside(&t);
        t.feed(seq);
        assert_in_margin_rows_wide(&t);
        assert_outside_unchanged(&t, &before);
        // Repeat the operation to exercise shifted edge cells as well.
        t.feed(seq);
        assert_in_margin_rows_wide(&t);
        assert_outside_unchanged(&t, &before);
        assert!(
            t.lines()
                .iter()
                .any(|l| l.cells[2..10].iter().any(|c| c.width == 2)),
            "{name}: expected wide glyphs to remain inside the margins"
        );
    }
}

#[test]
fn margins_wide_characters_stay_consistent_across_boundary_edits() {
    let mut t = margin_terminal();
    let before = snapshot_outside(&t);
    // Move to the last column inside the right margin and erase/insert so a
    // wide glyph can be split at the boundary; the outside columns must remain
    // untouched and the row must normalize to paired wide cells.
    t.feed(b"\x1b[2;10H\x1b[1P");
    assert_in_margin_rows_wide(&t);
    assert_outside_unchanged(&t, &before);
    t.feed(b"\x1b[2;3H\x1b[1@");
    assert_in_margin_rows_wide(&t);
    assert_outside_unchanged(&t, &before);
    // Insert mode at the left margin boundary widens into the region only.
    t.feed("\x1b[2;3H\x1b[4h界".as_bytes());
    assert_in_margin_rows_wide(&t);
    assert_outside_unchanged(&t, &before);
    // Toggle off insert mode and repeat IL/DL over the wide rows.
    t.feed(b"\x1b[4l\x1b[2;3H\x1b[L\x1b[2;3H\x1b[M");
    assert_in_margin_rows_wide(&t);
    assert_outside_unchanged(&t, &before);
}
