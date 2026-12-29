#![no_main]

use darky_render::theme::presets;
use darky_render::Config;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let presets = presets();
    let text = String::from_utf8_lossy(data);

    // JSON config parser.
    let mut config = Config::from_json(&text, &presets);
    let _ = config.to_json();
    let _ = config.to_json_merged(Some(&text));

    // Flat `darky.conf` parser layered on top of the JSON result.
    config.apply_conf(&text, &presets);
    let _ = config.to_conf();
    let _ = config.to_json();

    // Keybinding shortcut canonicalization (including arbitrary Unicode).
    let _ = darky_app::fuzz_api::normalize_shortcut_input(&text);
});
