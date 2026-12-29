#![no_main]

use darky_term::inline_graphics::{decode_png, decode_raw};
use darky_term::InlineGraphics;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // PNG and direct raw decoders (app-side PNG + terminal-side decoders).
    let _ = darky_app::fuzz_api::decode_png(data);
    let _ = decode_png(data);
    let width = data.get(0).map(|b| (b % 32).to_string());
    let height = data.get(1).map(|b| (b % 32).to_string());
    let payload = data.get(2..).unwrap_or(&[]);
    let _ = decode_raw(payload, 24, width.as_deref(), height.as_deref());
    let _ = decode_raw(payload, 32, width.as_deref(), height.as_deref());

    // APC chunking: split the input across `m=1` continuation chunks and a
    // final `m=0` chunk, then also parse it as a complete direct payload.
    let mut graphics = InlineGraphics::new();
    let split = data.len() / 2;
    let (first, second) = data.split_at(split);
    let controls = format!(
        "G a=t,f=32,s=1,v=1,i={},m=1;",
        data.first().copied().unwrap_or(1) | 1
    );
    let _ = graphics.handle_apc(controls.as_bytes(), (0, 0), 0, (8, 16), false);
    let _ = graphics.handle_apc(first, (0, 0), 0, (8, 16), false);
    let _ = graphics.handle_apc(b"Gm=0;", (0, 0), 0, (8, 16), false);
    let _ = graphics.handle_apc(second, (0, 0), 0, (8, 16), false);

    let mut complete = Vec::with_capacity(data.len() + 6);
    complete.extend_from_slice(b"G");
    complete.extend_from_slice(data);
    let _ = graphics.handle_apc(&complete, (1, 2), 3, (8, 16), true);
    let _ = graphics.handle_apc(b"Ga=d,d=a;", (0, 0), 0, (8, 16), false);
});
