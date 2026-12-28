#![no_main]

use darky_term::InlineGraphics;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut graphics = InlineGraphics::new();
    // Most APC graphics payloads begin with `G`; keep that prefix so the
    // fuzzer spends its mutations inside the control/payload parser.
    let mut payload = Vec::with_capacity(data.len() + 1);
    payload.push(b'G');
    payload.extend_from_slice(data);
    let _ = graphics.handle_apc(&payload, (2, 3), 7, (10, 20), false);
    let _ = graphics.handle_apc(&payload, (0, 0), 0, (8, 16), true);
    let _ = graphics.images.len();
    let _ = graphics.placements.len();
});
