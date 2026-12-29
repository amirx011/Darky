//! Deterministic property-based resize/reflow tests.

use darky_term::{Cell, Terminal};

/// Dependency-free deterministic Xorshift64 PRNG with a fixed non-zero seed.
struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn range(&mut self, lo: usize, hi_inclusive: usize) -> usize {
        let span = (hi_inclusive - lo + 1) as u64;
        lo + (self.next() % span) as usize
    }
}

fn assert_wide_invariants(t: &Terminal, context: &str) {
    for (abs_row, line) in t.searchable_lines() {
        for (i, cell) in line.cells.iter().enumerate() {
            if cell.width == 2 {
                assert!(
                    line.cells.get(i + 1).is_some_and(Cell::is_spacer),
                    "{context}: row {abs_row} wide head at {i} lacks a spacer"
                );
            } else if cell.width == 0 {
                assert!(
                    i > 0 && line.cells[i - 1].width == 2,
                    "{context}: row {abs_row} orphaned spacer at {i}"
                );
            }
        }
    }
}

fn populate_mixed(t: &mut Terminal) {
    let segments = [
        "ASCII text 12345",
        "سلام دنیا",
        "天地玄黄宇宙洪荒",
        "👨‍👩‍👧‍👦👩‍💻🧑‍🚀",
        "e\u{0301}a\u{0308}o\u{0302}",
        "mixed عرب界😀 end",
    ];
    for i in 0..80 {
        let seg = segments[i % segments.len()];
        t.feed(format!("{i:02} {seg}\r\n").as_bytes());
    }
    // Leave a partial line at the cursor so reflow also sees non-empty
    // trailing cells and a non-zero cursor position.
    t.feed("界e\u{0301}سلام".as_bytes());
}

#[test]
fn randomized_resizes_keep_cursor_and_wide_cells_valid() {
    let mut t = Terminal::new(37, 13, 5_000);
    populate_mixed(&mut t);
    let mut rng = XorShift64::new(0x0D41_2C7E_5A17_93B5);

    #[cfg(not(miri))]
    let iterations = 180;
    #[cfg(miri)]
    let iterations = 6;

    for step in 0..iterations {
        let cols = rng.range(4, 120);
        let rows = rng.range(1, 40);
        t.resize(cols, rows);
        assert_eq!(t.cols, cols);
        assert_eq!(t.rows, rows);
        let (x, y) = t.cursor_position();
        assert!(
            x < cols && y < rows,
            "step {step}: cursor ({x},{y}) outside {cols}x{rows}"
        );
        assert_wide_invariants(&t, &format!("step {step} -> {cols}x{rows}"));

        // Occasional output between resizes exercises reflow of live cells.
        if step % 7 == 0 {
            t.feed("界\u{0301}xسلام\r\n".as_bytes());
            let (x, y) = t.cursor_position();
            assert!(x < t.cols && y < t.rows);
            assert_wide_invariants(&t, &format!("step {step} after feed"));
        }
    }

    // Extreme shrinking still produces a valid single-column/row grid.
    t.resize(4, 1);
    assert_eq!(t.lines().len(), 1);
    assert_eq!(t.lines()[0].cells.len(), 4);
    assert_wide_invariants(&t, "extreme shrink 4x1");
    let (x, y) = t.cursor_position();
    assert!(x < 4 && y < 1);
}

fn line_texts(t: &Terminal) -> Vec<String> {
    t.searchable_lines()
        .into_iter()
        .map(|(_, line)| {
            line.cells
                .iter()
                .map(Cell::text)
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .filter(|line| !line.is_empty())
        .collect()
}

#[test]
fn alt_screen_resizes_do_not_corrupt_primary_scrollback() {
    let mut t = Terminal::new(20, 6, 1_000);
    for i in 0..40 {
        t.feed(format!("p{i:02}\r\n").as_bytes());
    }
    t.feed(b"end");
    let before = line_texts(&t);
    assert_eq!(before.len(), 41, "expected scrollback content");
    assert_wide_invariants(&t, "primary before alt");

    t.feed(b"\x1b[?1049h");
    assert!(t.alt_active());
    t.feed("alt content 界😀\r\nsecond alt line".as_bytes());
    assert_wide_invariants(&t, "alt populated");

    // Multiple resizes while the alternate screen is active. Lines are short
    // enough to survive width changes without truncation.
    let resizes = [(20, 4), (5, 3), (30, 10), (4, 2), (20, 12), (20, 6)];
    for (cols, rows) in resizes {
        t.resize(cols, rows);
        let (x, y) = t.cursor_position();
        assert!(
            x < cols && y < rows,
            "cursor out of bounds after {cols}x{rows}"
        );
        assert_wide_invariants(&t, &format!("alt resize {cols}x{rows}"));
    }

    t.feed(b"\x1b[?1049l");
    assert!(!t.alt_active());
    assert_eq!(t.cols, 20);
    assert_eq!(t.rows, 6);
    assert_wide_invariants(&t, "primary after alt");
    assert_eq!(
        line_texts(&t),
        before,
        "primary scrollback/screen content changed while alt screen was active"
    );
}
