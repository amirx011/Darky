#![no_main]

use darky_term::{InlineGraphics, Terminal};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Keep dimensions modest so a single input always finishes quickly.
    let mut terminal = Terminal::new(80, 24, 1000);
    terminal.feed(data);
    let _ = terminal.take_responses();
    let _ = terminal.take_clipboard_requests();
    let _ = terminal.take_bell();
    let _ = terminal.drain_input();

    // Exercise standalone APC graphics parsing with the same bytes.
    let mut graphics = InlineGraphics::new();
    let mut payload = Vec::with_capacity(data.len() + 1);
    payload.push(b'G');
    payload.extend_from_slice(data);
    let _ = graphics.handle_apc(&payload, (2, 3), 7, (10, 20), false);
    let _ = graphics.handle_apc(&payload, (0, 0), 0, (8, 16), true);

    // Resize after feeding/parsing to stress reflow and placement anchors.
    let cols = 1 + usize::from(*data.first().unwrap_or(&40)) % 120;
    let rows = 1 + usize::from(*data.get(1).unwrap_or(&12)) % 40;
    terminal.resize(cols, rows);
    let _ = terminal.take_responses();
});
