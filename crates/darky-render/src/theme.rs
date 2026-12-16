//! Built-in themes and appearance presets shared by the native app.

use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeDef {
    pub name: String,
    pub light: bool,
    pub background: String,
    pub foreground: String,
    pub cursor: String,
    pub selection_background: String,
    pub selection_foreground: String,
    pub accent: String,
    pub secondary: String,
    pub palette: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LookDef {
    pub name: String,
    pub opacity: f32,
    pub description: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Defaults {
    pub theme: String,
    pub preset: String,
    pub opacity: f32,
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    pub padding: f32,
    pub cursor_style: String,
    pub cursor_blink: bool,
    pub shell: String,
    pub starship_theme: String,
    pub splash_seen: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PresetFile {
    pub defaults: Defaults,
    pub looks: BTreeMap<String, LookDef>,
    pub themes: BTreeMap<String, ThemeDef>,
}

pub fn presets() -> PresetFile {
    serde_json::from_str(include_str!("../../../assets/presets.json"))
        .expect("embedded presets.json must be valid")
}

/// Parse `#rrggbb` (or `#rgb`) into 8-bit RGB.
pub fn hex_to_rgb(hex: &str) -> [u8; 3] {
    let value = hex.trim().trim_start_matches('#');
    let expand = |s: &str| u8::from_str_radix(s, 16).unwrap_or(0);
    if value.len() >= 6 {
        [
            expand(&value[0..2]),
            expand(&value[2..4]),
            expand(&value[4..6]),
        ]
    } else if value.len() == 3 {
        [
            expand(&value[0..1]).saturating_mul(17),
            expand(&value[1..2]).saturating_mul(17),
            expand(&value[2..3]).saturating_mul(17),
        ]
    } else {
        [0, 0, 0]
    }
}

pub fn rgb_f32(rgb: [u8; 3]) -> [f32; 3] {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
    ]
}

pub fn rgba(hex: &str, alpha: f32) -> [f32; 4] {
    let c = rgb_f32(hex_to_rgb(hex));
    [c[0], c[1], c[2], alpha]
}

/// The active configuration persisted to `~/.config/darky/config.json`.
#[derive(Clone, Debug)]
pub struct Config {
    pub theme: String,
    pub preset: String,
    pub opacity: f32,
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    pub padding: f32,
    pub cursor_style: String,
    pub cursor_blink: bool,
    pub shell: String,
    /// Starship palette name (`darky-blue`, `darky-purple`, ...).
    pub starship_theme: String,
    pub splash_seen: bool,
    pub close_on_exit: bool,
    /// User-overridable shortcuts, keyed by action name.
    pub keybindings: std::collections::BTreeMap<String, String>,
    pub restore_session: bool,
    pub confirm_paste: bool,
    /// OSC 52 clipboard writes are opt-in because terminal output is untrusted.
    pub allow_osc52: bool,
}

pub const STARSHIP_THEMES: [&str; 8] = [
    "darky-blue",
    "darky-orange",
    "darky-purple",
    "darky-green",
    "darky-blue-light",
    "darky-orange-light",
    "darky-purple-light",
    "darky-green-light",
];

pub const KEYBINDING_ACTIONS: [&str; 19] = [
    "copy",
    "paste",
    "new_tab",
    "close_tab",
    "search",
    "palette",
    "split_right",
    "split_down",
    "settings",
    "clear_scrollback",
    "zoom_in",
    "zoom_out",
    "zoom_reset",
    "focus_left",
    "focus_right",
    "focus_up",
    "focus_down",
    "prompt_prev",
    "prompt_next",
];

pub fn default_keybindings() -> std::collections::BTreeMap<String, String> {
    [
        ("copy", "Ctrl+Shift+C"),
        ("paste", "Ctrl+Shift+V"),
        ("new_tab", "Ctrl+Shift+T"),
        ("close_tab", "Ctrl+Shift+W"),
        ("search", "Ctrl+Shift+F"),
        ("palette", "Ctrl+Shift+P"),
        ("split_right", "Ctrl+Shift+D"),
        ("split_down", "Ctrl+Shift+E"),
        ("settings", "Ctrl+,"),
        ("clear_scrollback", "Ctrl+Shift+K"),
        ("zoom_in", "Ctrl+="),
        ("zoom_out", "Ctrl+-"),
        ("zoom_reset", "Ctrl+0"),
        ("focus_left", "Ctrl+Alt+Left"),
        ("focus_right", "Ctrl+Alt+Right"),
        ("focus_up", "Ctrl+Alt+Up"),
        ("focus_down", "Ctrl+Alt+Down"),
        ("prompt_prev", "Ctrl+Shift+Up"),
        ("prompt_next", "Ctrl+Shift+Down"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

pub fn is_known_action(action: &str) -> bool {
    default_keybindings().contains_key(action)
}

impl Config {
    pub fn defaults(presets: &PresetFile) -> Self {
        let d = &presets.defaults;
        Self {
            theme: d.theme.clone(),
            preset: d.preset.clone(),
            opacity: d.opacity,
            font_family: d.font_family.clone(),
            font_size: d.font_size,
            line_height: d.line_height,
            padding: d.padding,
            cursor_style: d.cursor_style.clone(),
            cursor_blink: d.cursor_blink,
            shell: d.shell.clone(),
            starship_theme: d.starship_theme.clone(),
            splash_seen: d.splash_seen,
            close_on_exit: false,
            keybindings: default_keybindings(),
            restore_session: true,
            confirm_paste: true,
            allow_osc52: false,
        }
    }

    /// Merge a persisted JSON object (unknown or missing fields use defaults).
    pub fn from_json(raw: &str, presets: &PresetFile) -> Self {
        let mut cfg = Self::defaults(presets);
        let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
            return cfg;
        };
        let Some(obj) = value.as_object() else {
            return cfg;
        };
        if let Some(v) = obj.get("theme").and_then(|v| v.as_str()) {
            if presets.themes.contains_key(v) {
                cfg.theme = v.to_string();
            }
        }
        if let Some(v) = obj.get("preset").and_then(|v| v.as_str()) {
            if presets.looks.contains_key(v) || v == "custom" {
                cfg.preset = v.to_string();
            }
        }
        if let Some(v) = obj.get("opacity").and_then(|v| v.as_f64()) {
            cfg.opacity = (v as f32).clamp(0.6, 1.0);
        }
        if let Some(v) = obj.get("fontFamily").and_then(|v| v.as_str()) {
            if !v.trim().is_empty() {
                cfg.font_family = v.to_string();
            }
        }
        if let Some(v) = obj.get("fontSize").and_then(|v| v.as_f64()) {
            cfg.font_size = (v as f32).round().clamp(10.0, 22.0);
        }
        if let Some(v) = obj.get("lineHeight").and_then(|v| v.as_f64()) {
            cfg.line_height = (v as f32).clamp(1.0, 1.6);
        }
        if let Some(v) = obj.get("padding").and_then(|v| v.as_f64()) {
            cfg.padding = (v as f32).round().clamp(0.0, 28.0);
        }
        if let Some(v) = obj.get("cursorStyle").and_then(|v| v.as_str()) {
            if matches!(v, "block" | "bar" | "underline") {
                cfg.cursor_style = v.to_string();
            }
        }
        if let Some(v) = obj.get("cursorBlink").and_then(|v| v.as_bool()) {
            cfg.cursor_blink = v;
        }
        if let Some(v) = obj.get("shell").and_then(|v| v.as_str()) {
            cfg.shell = v.to_string();
        }
        if let Some(v) = obj.get("starshipTheme").and_then(|v| v.as_str()) {
            if STARSHIP_THEMES.contains(&v) {
                cfg.starship_theme = v.to_string();
            }
        }
        if let Some(v) = obj.get("splashSeen").and_then(|v| v.as_bool()) {
            cfg.splash_seen = v;
        }
        if let Some(v) = obj.get("closeOnExit").and_then(|v| v.as_bool()) {
            cfg.close_on_exit = v;
        }
        if let Some(v) = obj.get("restoreSession").and_then(|v| v.as_bool()) {
            cfg.restore_session = v;
        }
        if let Some(v) = obj.get("confirmPaste").and_then(|v| v.as_bool()) {
            cfg.confirm_paste = v;
        }
        if let Some(v) = obj.get("allowOsc52").and_then(|v| v.as_bool()) {
            cfg.allow_osc52 = v;
        }
        if let Some(map) = obj.get("keybindings").and_then(|v| v.as_object()) {
            for (action, value) in map {
                if let Some(shortcut) = value.as_str() {
                    if !shortcut.trim().is_empty() && is_known_action(action) {
                        cfg.keybindings
                            .insert(action.clone(), shortcut.trim().to_string());
                    }
                }
            }
        }
        cfg
    }

    pub fn to_json(&self) -> String {
        let round = |value: f32, decimals: i32| -> f64 {
            let factor = 10f64.powi(decimals);
            ((value as f64) * factor).round() / factor
        };
        let integer = |value: f32| -> serde_json::Value {
            let r = value.round();
            if (value - r).abs() < 1e-4 {
                serde_json::json!(r as i64)
            } else {
                serde_json::json!(round(value, 2))
            }
        };
        let value = serde_json::json!({
            "theme": self.theme,
            "preset": self.preset,
            "opacity": round(self.opacity, 2),
            "fontFamily": self.font_family,
            "fontSize": integer(self.font_size),
            "lineHeight": round(self.line_height, 2),
            "padding": integer(self.padding),
            "cursorStyle": self.cursor_style,
            "cursorBlink": self.cursor_blink,
            "shell": self.shell,
            "starshipTheme": self.starship_theme,
            "splashSeen": self.splash_seen,
            "closeOnExit": self.close_on_exit,
            "restoreSession": self.restore_session,
            "confirmPaste": self.confirm_paste,
            "allowOsc52": self.allow_osc52,
            "keybindings": serde_json::Value::Object(
                self.keybindings
                    .iter()
                    .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
                    .collect()
            ),
        });
        serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string())
    }

    /// Like `to_json`, but keeps keys this version does not know about.
    pub fn to_json_merged(&self, existing: Option<&str>) -> String {
        let mut root = existing
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
            .and_then(|v| match v {
                serde_json::Value::Object(map) => Some(map),
                _ => None,
            })
            .unwrap_or_default();
        if let Ok(serde_json::Value::Object(known)) =
            serde_json::from_str::<serde_json::Value>(&self.to_json())
        {
            for (k, v) in known {
                root.insert(k, v);
            }
        }
        serde_json::to_string(&serde_json::Value::Object(root)).unwrap_or_else(|_| self.to_json())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_presets_parse_and_have_all_themes() {
        let p = presets();
        for id in [
            "blue",
            "orange",
            "purple",
            "green",
            "blue-light",
            "orange-light",
            "purple-light",
            "green-light",
        ] {
            let theme = p.themes.get(id).expect("theme exists");
            assert_eq!(theme.palette.len(), 16);
            assert!(theme.background.starts_with('#'));
        }
        assert_eq!(p.looks.len(), 3);
    }

    #[test]
    fn defaults_match_darky_legacy_surface_and_starship() {
        let p = presets();
        let cfg = Config::defaults(&p);
        assert_eq!(cfg.theme, "blue");
        assert_eq!(cfg.preset, "matte");
        assert!((cfg.opacity - 0.88).abs() < 1e-6);
        assert_eq!(cfg.starship_theme, "darky-blue");
        assert_eq!(cfg.shell, "");
        assert_eq!(p.defaults.starship_theme, "darky-blue");
        // Dark themes were darkened for the new UI; light themes stay light.
        assert_eq!(p.themes["blue"].background, "#10161D");
        assert_eq!(p.themes["purple"].background, "#1F212C");
        assert_eq!(p.themes["blue-light"].background, "#F4F7FC");
    }

    #[test]
    fn config_roundtrips_and_clamps() {
        let p = presets();
        let mut cfg = Config::defaults(&p);
        cfg.theme = "purple".into();
        cfg.opacity = 0.75;
        cfg.font_size = 16.0;
        let parsed = Config::from_json(&cfg.to_json(), &p);
        assert_eq!(parsed.theme, "purple");
        assert!((parsed.opacity - 0.75).abs() < 1e-6);
        assert_eq!(parsed.font_size, 16.0);
        let clamped = Config::from_json(r#"{"opacity":9,"fontSize":99,"theme":"nope"}"#, &p);
        assert_eq!(clamped.opacity, 1.0);
        assert_eq!(clamped.font_size, 22.0);
        assert_eq!(clamped.theme, p.defaults.theme);
    }

    #[test]
    fn keybindings_and_new_options_roundtrip() {
        let p = presets();
        let mut cfg = Config::defaults(&p);
        cfg.keybindings.insert("copy".into(), "Ctrl+Alt+C".into());
        cfg.restore_session = false;
        cfg.confirm_paste = false;
        cfg.allow_osc52 = true;
        cfg.starship_theme = "darky-purple".into();
        let parsed = Config::from_json(&cfg.to_json(), &p);
        assert_eq!(parsed.starship_theme, "darky-purple");
        assert_eq!(parsed.keybindings["copy"], "Ctrl+Alt+C");
        assert_eq!(parsed.keybindings["new_tab"], "Ctrl+Shift+T");
        assert_eq!(parsed.keybindings["focus_left"], "Ctrl+Alt+Left");
        assert_eq!(parsed.keybindings["focus_down"], "Ctrl+Alt+Down");
        assert!(!parsed.restore_session);
        assert!(!parsed.confirm_paste);
        assert!(parsed.allow_osc52);
        assert!(!Config::defaults(&p).allow_osc52);
        let unknown = Config::from_json(r#"{"theme":"blue","futureKey":{"nested":true}}"#, &p);
        let merged =
            unknown.to_json_merged(Some(r#"{"theme":"blue","futureKey":{"nested":true}}"#));
        assert!(merged.contains("futureKey"), "{merged}");
        assert_eq!(parsed.keybindings.len(), cfg.keybindings.len());
        // Unknown actions and empty shortcuts are ignored.
        let raw = r#"{"keybindings":{"copy":"","bogus":"Ctrl+X"}}"#;
        let parsed = Config::from_json(raw, &p);
        assert_eq!(parsed.keybindings["copy"], "Ctrl+Shift+C");
        assert!(!parsed.keybindings.contains_key("bogus"));
    }

    #[test]
    fn serializes_clean_numbers() {
        let p = presets();
        let cfg = Config::defaults(&p);
        let raw = cfg.to_json();
        assert!(raw.contains("\"lineHeight\":1.2"), "{raw}");
        assert!(raw.contains("\"opacity\":0.88"), "{raw}");
        assert!(raw.contains("\"fontSize\":13"), "{raw}");
        assert!(raw.contains("\"starshipTheme\":\"darky-blue\""), "{raw}");
        assert!(!raw.contains("0000"), "{raw}");
        let bad = Config::from_json(r#"{"starshipTheme":"nope"}"#, &p);
        assert_eq!(bad.starship_theme, "darky-blue");
    }

    #[test]
    fn parses_hex_variants() {
        assert_eq!(hex_to_rgb("#ff8000"), [255, 128, 0]);
        assert_eq!(hex_to_rgb("#f80"), [255, 136, 0]);
    }
}
