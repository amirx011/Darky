#![no_main]

use darky_term::Terminal;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Keep dimensions modest so a single input always finishes quickly.
    let mut terminal = Terminal::new(80, 24, 1000);
    terminal.feed(data);
    let _ = terminal.take_responses();
    let _ = terminal.take_clipboard_requests();
    let _ = terminal.take_bell();
    let _ = terminal.drain_input();
});
