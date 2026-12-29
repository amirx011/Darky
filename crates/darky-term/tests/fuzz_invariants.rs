//! Deterministic in-suite terminal invariant fuzzer (runs on every PR).

use darky_term::{Cell, Terminal};

const EDGE_PARAMS: [u32; 9] = [0, 1, 2, 7, 80, 255, 65535, 1_000_000, 999_999_999];

const EDGE_SEQUENCES: &[&[u8]] = &[
    b"\x1b[0;0H",
    b"\x1b[65535;65535H",
    b"\x1b[999999999;999999999;999999999m",
    b"\x1b[999999999@",
    b"\x1b[999999999P",
    b"\x1b[999999999L",
    b"\x1b[999999999M",
    b"\x1b[999999999X",
    b"\x1b[999999999b",
    b"\x1b[999999999S",
    b"\x1b[999999999T",
    b"\x1b[999999999;999999999r",
    b"\x1b[?69h\x1b[999999999;999999999s",
    b"\x1b[?69l",
    b"\x1b[?999999999h\x1b[?999999999l",
    b"\x1b[?1049h\x1b[?1049l",
    b"\x1b]0;\x01\x02\x7f\x07",
    b"\x1b]2;\r\n\x1b[31m\x1b\\",
    b"\x1b]8;;https://example.com/\x07x\x1b]8;;\x1b\\",
    b"\x1b]7;file://host/tmp/a%20b\x1b\\",
    b"\x1b]52;c;!!!!\x07",
    b"\x1b]10;rgb:0/0/0\x1b\\\x1b]10;?\x1b\\",
    b"\x1b]133;A\x07$\x1b]133;B\x07cmd\x1b]133;D;0\x07",
    b"\x1bP+q544e;524742\x1b\\",
    b"\x1bP+qzzzz\x1b\\",
    b"\x1b_Ga=t,f=24,s=1,v=1,i=1;/wAAAP8A\x1b\\",
    b"\x1b_Ga=T,f=24,s=1,v=1,i=2;/wAAAP8A\x1b\\",
    b"\x1b_Ga=t,f=100,i=3;iVBORw0KGgo=\x1b\\",
    b"\x1b_Ga=t,f=32,t=f,i=4;AAAA\x1b\\",
    b"\x1b_Ga=t,f=32,t=t,i=5;AAAA\x1b\\",
    b"\x1b_Ga=t,f=32,t=s,i=6;AAAA\x1b\\",
    b"\x1b_Ga=d,d=a\x1b\\",
    b"\x1b_Gi=1,a=p,i=1\x1b\\",
    b"\x1b_Ga=T,f=24,s=1,v=1,i=7,m=1;/wAA\x1b\\",
    b"\x1b_Gm=0;AP8A\x1b\\",
    b"\x1b_Gm=0;AP8A\x1b\\",
    b"\x1b(0\x1b)0\x0eq\x0fq",
    b"\x1b#8\x1bc",
    b"\x1b[20t\x1b[21t\x1b[1;1;2;3*y",
    b"\x1b[?2004h\x1b[>5u\x1b[<u",
    b"\xff\xfe\xe2\x82\xc0\xaf\xed\xa0\x80\xf4\x90\x80\x80",
];

struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0xA076_1D64_78BD_642F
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

    fn byte(&mut self) -> u8 {
        (self.next() & 0xff) as u8
    }
}

fn assert_wide_consistent(t: &Terminal) {
    for (abs_row, line) in t.searchable_lines() {
        for (i, cell) in line.cells.iter().enumerate() {
            if cell.width == 2 {
                assert!(
                    line.cells.get(i + 1).is_some_and(Cell::is_spacer),
                    "row {abs_row}: wide head at {i} lacks spacer"
                );
            } else if cell.width == 0 {
                assert!(
                    i > 0 && line.cells[i - 1].width == 2,
                    "row {abs_row}: orphaned spacer at {i}"
                );
            }
        }
    }
}

fn assert_invariants(t: &Terminal, step: usize, scrollback_limit: usize) {
    let (x, y) = t.cursor_position();
    assert!(
        x < t.cols && y < t.rows,
        "step {step}: cursor ({x},{y}) outside {}x{}",
        t.cols,
        t.rows
    );
    assert!(
        t.scrollback_len() <= scrollback_limit,
        "step {step}: scrollback {} exceeded cap {scrollback_limit}",
        t.scrollback_len()
    );
    assert!(
        t.hyperlinks.len() <= 4096,
        "step {step}: hyperlinks {} exceeded 4096",
        t.hyperlinks.len()
    );
    let alt_placements = t
        .graphics
        .placements
        .iter()
        .filter(|p| p.alt_screen)
        .count();
    let primary_placements = t.graphics.placements.len() - alt_placements;
    assert!(
        alt_placements <= 1024,
        "step {step}: {alt_placements} alt placements exceeded 1024"
    );
    assert!(
        primary_placements <= 1024,
        "step {step}: {primary_placements} primary placements exceeded 1024"
    );
    assert!(
        t.graphics.images.len() <= 512,
        "step {step}: {} images exceeded 512",
        t.graphics.images.len()
    );
    let bytes: usize = t.graphics.images.values().map(|img| img.pixels.len()).sum();
    assert!(
        bytes <= 320 * 1024 * 1024,
        "step {step}: inline graphics used {bytes} bytes (> 320 MiB)"
    );
    assert_wide_consistent(t);
}

fn random_sequence(rng: &mut XorShift64) -> Vec<u8> {
    let mut seq = Vec::new();
    match rng.range(0, 9) {
        0..=2 => {
            // CSI with extreme numeric params and random final/intermediate.
            let a = EDGE_PARAMS[rng.range(0, EDGE_PARAMS.len() - 1)];
            let b = EDGE_PARAMS[rng.range(0, EDGE_PARAMS.len() - 1)];
            let c = EDGE_PARAMS[rng.range(0, EDGE_PARAMS.len() - 1)];
            const FINAL_BYTES: &[u8] = b"@ABCDEFGHJKLMNPSTXZ`abcdefghlmnpqrstuy";
            let final_byte = FINAL_BYTES[rng.range(0, FINAL_BYTES.len() - 1)];
            let prefix: &[u8] =
                [&b""[..], &b"?"[..], &b">"[..], &b"<"[..], &b"="[..]][rng.range(0, 4)];
            seq.extend_from_slice(b"\x1b[");
            seq.extend_from_slice(prefix);
            seq.extend_from_slice(format!("{a};{b};{c}").as_bytes());
            if rng.range(0, 5) == 0 {
                seq.extend_from_slice(b";1:2:3");
            }
            seq.push(final_byte);
        }
        3 => {
            // OSC with hostile payload bytes (valid UTF-8-ish controls/markers).
            let code = ["0", "1", "2", "7", "8", "52", "133", "10", "4"][rng.range(0, 8)];
            seq.extend_from_slice(b"\x1b]");
            seq.extend_from_slice(code.as_bytes());
            seq.push(b';');
            let len = rng.range(0, 40);
            for _ in 0..len {
                let ch = match rng.range(0, 5) {
                    0 => b'\r',
                    1 => b'\n',
                    2 => rng.byte(),
                    3 => b'%',
                    _ => b'a' + (rng.byte() % 26),
                };
                seq.push(ch);
            }
            if rng.range(0, 1) == 0 {
                seq.push(0x07);
            } else {
                seq.extend_from_slice(b"\x1b\\");
            }
        }
        4 => {
            // DCS query with random names.
            seq.extend_from_slice(b"\x1bP+q");
            let len = rng.range(0, 24);
            for _ in 0..len {
                seq.push(b"0129AF;G"[rng.range(0, 7)]);
            }
            seq.extend_from_slice(b"\x1b\\");
        }
        5 => {
            // APC Kitty graphics: chunked/malformed/valid payloads.
            seq.extend_from_slice(b"\x1b_G");
            let controls = [
                "a=t,f=32",
                "a=T,f=24,s=1,v=1,i=9",
                "a=t,f=100",
                "a=t,f=32,t=f,i=1",
                "a=t,f=32,t=t,i=2",
                "a=t,f=32,t=s,i=3",
                "a=p,i=9,p=1",
                "a=d,d=a",
                "a=t,f=24,s=1,v=1,m=1",
                "m=0",
                "a=t,f=32,q=2",
                "garbage",
            ][rng.range(0, 11)];
            seq.extend_from_slice(controls.as_bytes());
            seq.push(b';');
            let len = rng.range(0, 24);
            for _ in 0..len {
                let ch = match rng.range(0, 4) {
                    0 => b'/',
                    1 => b'+',
                    2 => b'A' + (rng.byte() % 26),
                    _ => rng.byte(),
                };
                seq.push(ch);
            }
            seq.extend_from_slice(b"\x1b\\");
        }
        6 => {
            // Raw malformed UTF-8 and arbitrary control bytes.
            let len = rng.range(1, 64);
            for _ in 0..len {
                seq.push(rng.byte());
            }
        }
        7 => {
            // SGR / paste / text edits with wide and combining content.
            let choices = [
                "界",
                "😀",
                "سلام",
                "e\u{0301}",
                "\x1b[31m",
                "\x1b[0m",
                "\x1b[4h",
                "\x1b[4l",
                "\x1b[?2004h",
                "\x1b]8;;https://example.com/\x07",
                "\x1b]8;;\x1b\\",
                "\r\n",
                "\n",
                "\t",
                "\x08",
            ];
            for _ in 0..rng.range(1, 8) {
                seq.extend_from_slice(choices[rng.range(0, choices.len() - 1)].as_bytes());
            }
        }
        _ => {
            seq.extend_from_slice(EDGE_SEQUENCES[rng.range(0, EDGE_SEQUENCES.len() - 1)]);
        }
    }
    seq
}

#[test]
fn deterministic_terminal_fuzz_stream_preserves_invariants() {
    let scrollback_limit = 1_000;
    let mut t = Terminal::new(40, 12, scrollback_limit);
    let mut rng = XorShift64::new(0x5EED_D417_C0DE_2026);

    #[cfg(not(miri))]
    let iterations = 400;
    #[cfg(miri)]
    let iterations = 5;

    for step in 0..iterations {
        match rng.range(0, 15) {
            0 => {
                let cols = rng.range(1, 120);
                let rows = rng.range(1, 40);
                t.resize(cols, rows);
            }
            1 => {
                // Scroll the active screen/region.
                let n = rng.range(1, 6);
                match rng.range(0, 3) {
                    0 => t.feed(format!("\x1b[{n}S").as_bytes()),
                    1 => t.feed(format!("\x1b[{n}T").as_bytes()),
                    _ => {
                        for _ in 0..n {
                            t.feed(b"\n");
                        }
                    }
                }
            }
            2 => {
                // Random scroll margins.
                let top = rng.range(1, t.rows.max(1));
                let bottom = rng.range(top, t.rows.max(1));
                t.feed(format!("\x1b[{top};{bottom}r").as_bytes());
                if rng.range(0, 1) == 0 {
                    t.feed(b"\x1b[?69h");
                    let left = rng.range(1, t.cols.max(1));
                    let right = rng.range(left, t.cols.max(1));
                    t.feed(format!("\x1b[{left};{right}s").as_bytes());
                } else {
                    t.feed(b"\x1b[?69l");
                }
            }
            _ => t.feed(&random_sequence(&mut rng)),
        }
        let _ = t.take_responses();
        let _ = t.take_clipboard_requests();
        let _ = t.take_bell();
        t.clear_dirty();
        assert_invariants(&t, step, scrollback_limit);
    }
}
