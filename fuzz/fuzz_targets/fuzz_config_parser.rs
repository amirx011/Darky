#![no_main]

use darky_render::theme::presets;
use darky_render::Config;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let presets = presets();
    let mut config = Config::defaults(&presets);
    let text = String::from_utf8_lossy(data);
    config.apply_conf(&text, &presets);
    // Exercise both serializers as part of the parser contract.
    let _ = config.to_conf();
    let _ = config.to_json();
    let _ = config.to_json_merged(Some("{\"unknownKey\":true}"));
});
