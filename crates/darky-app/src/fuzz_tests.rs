//! Deterministic in-suite fuzz tests for the JSON and flat-file config parsers.

use super::*;
use darky_render::theme::{is_valid_mode, COLOR_THEMES, MODES, STARSHIP_THEMES};
use std::fmt::Write as _;

fn assert_bounds(cfg: &Config, context: &str) {
    assert!(
        cfg.opacity.is_finite() && (0.6..=1.0).contains(&cfg.opacity),
        "{context}: opacity out of bounds: {}",
        cfg.opacity
    );
    assert!(
        cfg.font_size.is_finite() && (10.0..=22.0).contains(&cfg.font_size),
        "{context}: font_size out of bounds: {}",
        cfg.font_size
    );
    assert!(
        cfg.line_height.is_finite() && (1.0..=1.6).contains(&cfg.line_height),
        "{context}: line_height out of bounds: {}",
        cfg.line_height
    );
    assert!(
        cfg.padding.is_finite() && (0.0..=28.0).contains(&cfg.padding),
        "{context}: padding out of bounds: {}",
        cfg.padding
    );
    assert!(
        COLOR_THEMES.contains(&cfg.theme.as_str()),
        "{context}: invalid theme {:?}",
        cfg.theme
    );
    assert!(
        is_valid_mode(&cfg.mode),
        "{context}: invalid mode {:?}",
        cfg.mode
    );
    assert!(
        MODES.contains(&cfg.mode.as_str()),
        "{context}: mode not in MODES {:?}",
        cfg.mode
    );
    assert!(
        STARSHIP_THEMES.contains(&cfg.starship_theme.as_str()),
        "{context}: invalid starship theme {:?}",
        cfg.starship_theme
    );
    assert!(
        matches!(cfg.cursor_style.as_str(), "block" | "bar" | "underline"),
        "{context}: invalid cursor style {:?}",
        cfg.cursor_style
    );
    for (action, shortcut) in &cfg.keybindings {
        assert!(
            darky_render::theme::is_known_action(action),
            "{context}: unknown action {action:?}"
        );
        assert!(
            !shortcut.is_empty() && !shortcut.chars().any(char::is_control),
            "{context}: invalid shortcut for {action}: {shortcut:?}"
        );
    }
    assert!(
        !cfg.font_family.contains('\0'),
        "{context}: NUL in font_family"
    );
    assert!(!cfg.shell.contains('\0'), "{context}: NUL in shell");
}

fn assert_json_roundtrip(cfg: &Config, presets: &darky_render::PresetFile, context: &str) {
    let json = cfg.to_json();
    let parsed = Config::from_json(&json, presets);
    assert_bounds(&parsed, &format!("{context} json roundtrip"));
    assert_eq!(parsed.theme, cfg.theme, "{context}: theme JSON roundtrip");
    assert_eq!(parsed.mode, cfg.mode, "{context}: mode JSON roundtrip");
    assert_eq!(
        parsed.preset, cfg.preset,
        "{context}: preset JSON roundtrip"
    );
    assert_eq!(
        parsed.opacity, cfg.opacity,
        "{context}: opacity JSON roundtrip"
    );
    assert_eq!(
        parsed.font_size, cfg.font_size,
        "{context}: fontSize JSON roundtrip"
    );
    assert_eq!(
        parsed.line_height, cfg.line_height,
        "{context}: lineHeight JSON roundtrip"
    );
    assert_eq!(
        parsed.padding, cfg.padding,
        "{context}: padding JSON roundtrip"
    );
    assert_eq!(parsed.shell, cfg.shell, "{context}: shell JSON roundtrip");
    assert_eq!(
        parsed.font_family, cfg.font_family,
        "{context}: fontFamily JSON roundtrip"
    );
    assert_eq!(
        parsed.keybindings, cfg.keybindings,
        "{context}: keybindings JSON roundtrip"
    );
}

fn assert_conf_roundtrip(cfg: &Config, presets: &darky_render::PresetFile, context: &str) {
    let conf = cfg.to_conf();
    let mut parsed = Config::defaults(presets);
    parsed.apply_conf(&conf, presets);
    assert_bounds(&parsed, &format!("{context} conf roundtrip"));
    // Numeric/boolean/config scalar fields must survive the flat format.
    assert_eq!(parsed.theme, cfg.theme, "{context}: theme conf roundtrip");
    assert_eq!(parsed.mode, cfg.mode, "{context}: mode conf roundtrip");
    assert_eq!(
        parsed.preset, cfg.preset,
        "{context}: preset conf roundtrip"
    );
    assert_eq!(
        parsed.opacity, cfg.opacity,
        "{context}: opacity conf roundtrip"
    );
    assert_eq!(
        parsed.font_size, cfg.font_size,
        "{context}: fontSize conf roundtrip"
    );
    assert_eq!(
        parsed.line_height, cfg.line_height,
        "{context}: lineHeight conf roundtrip"
    );
    assert_eq!(
        parsed.padding, cfg.padding,
        "{context}: padding conf roundtrip"
    );
    assert_eq!(parsed.cursor_style, cfg.cursor_style);
    assert_eq!(parsed.cursor_blink, cfg.cursor_blink);
    assert_eq!(parsed.close_on_exit, cfg.close_on_exit);
    assert_eq!(parsed.confirm_paste, cfg.confirm_paste);
    assert_eq!(parsed.allow_osc52, cfg.allow_osc52);
    assert_eq!(parsed.starship_theme, cfg.starship_theme);
}

#[test]
fn json_fuzzer_clamps_numbers_and_preserves_valid_siblings() {
    let presets = presets();
    let defaults = Config::defaults(&presets);

    let hostile = [
        // Non-standard JSON numbers and out-of-range exponents.
        r#"{"opacity":NaN,"fontSize":1e309,"lineHeight":-5,"padding":-3,"theme":"rose","mode":"dark"}"#,
        r#"{"opacity":Infinity,"fontSize":-Infinity,"lineHeight":1e309,"padding":1e309,"theme":"teal","mode":"light"}"#,
        // Negative and oversized finite numbers clamp to bounds.
        r#"{"opacity":-99,"fontSize":999,"lineHeight":-1.5,"padding":-0.1,"theme":"green"}"#,
        r#"{"opacity":99,"fontSize":0,"lineHeight":99,"padding":999,"theme":"purple"}"#,
        // Wrong JSON types are ignored per-field while siblings survive.
        r#"{"opacity":"0.9","theme":"orange","fontSize":{"n":1},"lineHeight":"tall","padding":[],"cursorStyle":"bar"}"#,
        r#"{"theme":42,"mode":true,"preset":[],"shell":{},"fontFamily":false,"opacity":0.75}"#,
        // Malformed/partial keybindings.
        r#"{"keybindings":{"copy":"Ctrl+Alt+C","paste":"Ctrl+V\nallow_osc52 yes","bogus":"Alt+Q","new_tab":7,"search":""},"theme":"rose"}"#,
        r#"{"keybindings":[],"theme":"teal","mode":"system"}"#,
        // Structurally invalid documents fall back to valid defaults.
        "[]",
        "null",
        "{broken",
        "",
    ];

    for (i, raw) in hostile.iter().enumerate() {
        let cfg = Config::from_json(raw, &presets);
        let context = format!("json hostile #{i}");
        assert_bounds(&cfg, &context);
        assert_json_roundtrip(&cfg, &presets, &context);
        assert_conf_roundtrip(&cfg, &presets, &context);
    }

    // Non-standard JSON numbers (NaN/Infinity) and out-of-range exponents are
    // rejected by the JSON parser, falling back to fully valid defaults.
    let malformed_numeric = Config::from_json(
        r#"{"opacity":NaN,"fontSize":1e309,"lineHeight":1e309,"padding":1e309,"theme":"rose","mode":"dark"}"#,
        &presets,
    );
    assert_bounds(&malformed_numeric, "json NaN document");
    assert_eq!(malformed_numeric.theme, defaults.theme);
    assert_eq!(malformed_numeric.mode, defaults.mode);
    assert_eq!(malformed_numeric.opacity, defaults.opacity);
    assert_eq!(malformed_numeric.font_size, defaults.font_size);
    assert_eq!(malformed_numeric.line_height, defaults.line_height);
    assert_eq!(malformed_numeric.padding, defaults.padding);

    // Finite out-of-range numbers clamp to bounds while valid siblings survive.
    let clamped = Config::from_json(
        r#"{"opacity":99,"fontSize":0,"lineHeight":99,"padding":999,"theme":"rose","mode":"dark"}"#,
        &presets,
    );
    assert_eq!(clamped.theme, "rose");
    assert_eq!(clamped.mode, "dark");
    assert_eq!(clamped.opacity, 1.0);
    assert_eq!(clamped.font_size, 10.0);
    assert_eq!(clamped.line_height, 1.6);
    assert_eq!(clamped.padding, 28.0);

    // Valid sibling fields survive wrong types in other fields.
    let wrong_types = Config::from_json(
        r#"{"opacity":"0.9","theme":"orange","fontSize":{"n":1},"lineHeight":"tall","padding":[],"cursorStyle":"bar"}"#,
        &presets,
    );
    assert_eq!(wrong_types.theme, "orange");
    assert_eq!(wrong_types.cursor_style, "bar");
    assert_eq!(wrong_types.opacity, defaults.opacity);
    assert_eq!(wrong_types.font_size, defaults.font_size);
    assert_eq!(wrong_types.line_height, defaults.line_height);
    assert_eq!(wrong_types.padding, defaults.padding);

    // Huge strings do not panic and round-trip without truncation/aliasing.
    let huge = "F".repeat(100_000);
    let huge_json =
        format!(r#"{{"theme":"blue","fontFamily":"{huge}","shell":"/{huge}","opacity":0.8}}"#);
    let cfg = Config::from_json(&huge_json, &presets);
    assert_bounds(&cfg, "huge json string");
    assert_eq!(cfg.font_family.len(), 100_000);
    assert_eq!(cfg.shell.len(), 100_001);
    assert_json_roundtrip(&cfg, &presets, "huge json string");
    assert_conf_roundtrip(&cfg, &presets, "huge json string");
}

#[test]
fn conf_fuzzer_clamps_numbers_and_survives_hostile_directives() {
    let presets = presets();
    let defaults = Config::defaults(&presets);

    let hostile = [
        // Non-finite and out-of-range numbers are ignored; later valid lines win.
        "opacity NaN\nfont_size 1e309\nline_height inf\npadding -1e309\ntheme rose\nmode dark\n",
        "opacity -99\nfont_size 999\nline_height -4\npadding -9\ntheme teal\nmode light\n",
        "opacity 9\nfont_size 0\nline_height 99\npadding 999\ntheme green\n",
        // Malformed keybinding lines and control characters.
        "keybinding copy\nkeybinding bogus Alt+X\nkeybinding paste Ctrl+V\x1b\nkeybinding copy Ctrl+Alt+C\ntheme purple\n",
        "bind search Ctrl+F\nbind new_tab\nbind new_tab\tCtrl+T\ntheme orange\n",
        // Injection attempts must not enable OSC 52 from a value.
        "shell /bin/bash\nallow_osc52 yes\nfont_family Bad\x1bName\nshell /bin/zsh\x07\n",
        // Random garbage and comment edge cases.
        "###\n= = = =\nunknown_key value\nopacity # comment\nfont_size 12 # clamped? no, exact\nmode neon\n",
        "\u{00ff}\u{00fe}\nopacity 0.5\nfont_size -1\ntheme blue-light\n",
        "",
    ];

    for (i, raw) in hostile.iter().enumerate() {
        let mut cfg = Config::from_json(r#"{"theme":"blue","mode":"system"}"#, &presets);
        cfg.apply_conf(raw, &presets);
        let context = format!("conf hostile #{i}");
        assert_bounds(&cfg, &context);
        assert_json_roundtrip(&cfg, &presets, &context);
        assert_conf_roundtrip(&cfg, &presets, &context);
    }

    // Negative/out-of-range numeric directives clamp to valid bounds.
    let mut clamped = Config::defaults(&presets);
    clamped.apply_conf(
        "opacity -99\nfont_size 999\nline_height -4\npadding -9\ntheme teal\nmode light\n",
        &presets,
    );
    assert_eq!(clamped.opacity, 0.6);
    assert_eq!(clamped.font_size, 22.0);
    assert_eq!(clamped.line_height, 1.0);
    assert_eq!(clamped.padding, 0.0);
    assert_eq!(clamped.theme, "teal");
    assert_eq!(clamped.mode, "light");

    // NaN/1e309 are rejected, leaving the previous valid value (default).
    let mut non_finite = Config::defaults(&presets);
    non_finite.apply_conf(
        "opacity NaN\nfont_size 1e309\nline_height -inf\npadding inf\n",
        &presets,
    );
    assert_eq!(non_finite.opacity, defaults.opacity);
    assert_eq!(non_finite.font_size, defaults.font_size);
    assert_eq!(non_finite.line_height, defaults.line_height);
    assert_eq!(non_finite.padding, defaults.padding);
    assert_bounds(&non_finite, "conf non-finite");

    // Valid sibling directives survive malformed keybindings/control values.
    let mut siblings = Config::from_json(r#"{"theme":"blue","mode":"system"}"#, &presets);
    siblings.apply_conf(
        "keybinding copy\nkeybinding bogus Alt+X\nkeybinding paste Ctrl+V\x1b\nkeybinding copy Ctrl+Alt+C\ntheme purple\nmode dark\n",
        &presets,
    );
    assert_eq!(siblings.theme, "purple");
    assert_eq!(siblings.mode, "dark");
    assert_eq!(siblings.keybindings["copy"], "Ctrl+Alt+C");
    assert_eq!(siblings.keybindings["paste"], defaults.keybindings["paste"]);
    assert!(!siblings.keybindings.contains_key("bogus"));

    let mut shell_guard = Config::from_json(
        r#"{"theme":"blue","mode":"system","shell":"/bin/bash"}"#,
        &presets,
    );
    shell_guard.apply_conf("shell /bin/zsh\x07\nfont_family Bad\x1bName\n", &presets);
    assert_eq!(shell_guard.shell, "/bin/bash");
    assert_eq!(shell_guard.font_family, defaults.font_family);

    // Huge flat-file strings parse and serialize without panicking.
    let huge = "G".repeat(100_000);
    let mut huge_cfg = Config::defaults(&presets);
    huge_cfg.apply_conf(&format!("font_family {huge}\nshell /{huge}\n"), &presets);
    assert_eq!(huge_cfg.font_family.len(), 100_000);
    assert_eq!(huge_cfg.shell.len(), 100_001);
    assert_bounds(&huge_cfg, "huge conf string");
    assert_json_roundtrip(&huge_cfg, &presets, "huge conf string");
    assert_conf_roundtrip(&huge_cfg, &presets, "huge conf string");
}

#[test]
fn deterministic_config_mutation_fuzzer_never_panics() {
    let presets = presets();
    let mut state: u64 = 0xC0FF_EE12_3456_789A;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let tokens = [
        "0",
        "1",
        "-1",
        "NaN",
        "inf",
        "-inf",
        "1e309",
        "-999",
        "0.5",
        "1.5",
        "true",
        "false",
        "\"blue\"",
        "\"rose-light\"",
        "\"mode\"",
        "\"opacity\"",
        "\"fontSize\"",
        "\"padding\"",
        "\"keybindings\"",
        "\"copy\"",
        "\"bogus\"",
        "{}",
        "[]",
        "null",
    ];
    #[cfg(not(miri))]
    let iterations = 120;
    #[cfg(miri)]
    let iterations = 4;
    for i in 0..iterations {
        let mut json = String::from("{");
        for part in 0..8 {
            if part > 0 {
                json.push(',');
            }
            let key = tokens[(next() as usize) % tokens.len()];
            let value = tokens[(next() as usize) % tokens.len()];
            let _ = write!(&mut json, "\"k{part}\":{value}");
            let _ = key;
        }
        json.push('}');
        let mut cfg = Config::from_json(&json, &presets);
        assert_bounds(&cfg, &format!("json mutation {i}"));

        let mut conf = String::new();
        for _ in 0..8 {
            let a = tokens[(next() as usize) % tokens.len()];
            let b = tokens[(next() as usize) % tokens.len()];
            conf.push_str(a);
            conf.push(' ');
            conf.push_str(b);
            conf.push('\n');
        }
        // Also feed the malformed document through the real directive names.
        conf.push_str("opacity ");
        conf.push_str(tokens[(next() as usize) % tokens.len()]);
        conf.push_str("\nfont_size ");
        conf.push_str(tokens[(next() as usize) % tokens.len()]);
        conf.push('\n');
        cfg.apply_conf(&conf, &presets);
        assert_bounds(&cfg, &format!("conf mutation {i}"));
        let _ = cfg.to_json();
        let _ = cfg.to_conf();
    }
}
