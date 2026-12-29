#![no_main]

use darky_term::terminal::parse_osc7_cwd;
use darky_term::Terminal;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);

    // OSC 7 working-directory parsing.
    let _ = parse_osc7_cwd(&text);
    let mut terminal = Terminal::new(20, 4, 32);
    terminal.feed(b"\x1b]7;");
    terminal.feed(data);
    terminal.feed(b"\x1b\\");
    let _ = &terminal.cwd;
    let _ = terminal.take_responses();

    // Drag & Drop file:// URI decoding, percent decoding, and shell quoting.
    let _ = darky_app::fuzz_api::decode_file_uri(&text);
    let _ = darky_app::fuzz_api::quote_file_uri(&text);
    let _ = darky_app::fuzz_api::percent_decode(&text);
});
