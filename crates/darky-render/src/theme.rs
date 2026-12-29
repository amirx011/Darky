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
    /// `dark`, `light` or `system`.
    pub mode: String,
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

/// Parse `#rrggbb` (or `#rgb`) into 8-bit RGB. Malformed input yields black
/// instead of silently truncating or zeroing individual channels.
pub fn hex_to_rgb(hex: &str) -> [u8; 3] {
    let value = hex.trim().trim_start_matches('#');
    if !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return [0, 0, 0];
    }
    let expand = |s: &str| u8::from_str_radix(s, 16).unwrap_or(0);
    if value.len() == 6 {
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
    /// Base colour name (`blue`, `orange`, `purple`, `green`, `teal`, `rose`).
    pub theme: String,
    /// Appearance mode: `dark`, `light` or `system` (follow the desktop).
    pub mode: String,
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
    pub close_on_exit: bool,
    /// User-overridable shortcuts, keyed by action name.
    pub keybindings: std::collections::BTreeMap<String, String>,
    pub confirm_paste: bool,
    /// OSC 52 clipboard writes are opt-in because terminal output is untrusted.
    pub allow_osc52: bool,
}

/// Colour families offered in appearance settings. Each has a dark table
/// (`blue`) and a light table (`blue-light`) in `presets.json`.
pub const COLOR_THEMES: [&str; 6] = ["blue", "orange", "purple", "green", "teal", "rose"];

/// The three-way appearance switch: explicit dark/light or follow the desktop.
pub const MODES: [&str; 3] = ["light", "dark", "system"];

pub const STARSHIP_THEMES: [&str; 12] = [
    "darky-blue",
    "darky-orange",
    "darky-purple",
    "darky-green",
    "darky-teal",
    "darky-rose",
    "darky-blue-light",
    "darky-orange-light",
    "darky-purple-light",
    "darky-green-light",
    "darky-teal-light",
    "darky-rose-light",
];

pub fn is_valid_mode(mode: &str) -> bool {
    MODES.contains(&mode)
}

fn parse_conf_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn strip_conf_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut prev_ws = true;
    for (index, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            prev_ws = ch.is_whitespace();
            continue;
        }
        if let Some(active) = quote {
            if ch == '\\' {
                escaped = true;
            } else if ch == active {
                quote = None;
            }
            prev_ws = false;
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            prev_ws = false;
        } else if ch == '\\' {
            escaped = true;
            prev_ws = false;
        } else if ch == '#' && prev_ws {
            return line[..index].trim();
        } else {
            prev_ws = ch.is_whitespace();
        }
    }
    line.trim()
}

/// Reject config values that could inject extra `darky.conf` lines or embed
/// terminal control characters. Empty values are handled by each field.
fn has_control_chars(value: &str) -> bool {
    value.chars().any(char::is_control)
}

/// Defense in depth for programmatically-constructed `Config` values written
/// to `darky.conf`: keep each emitted directive on a single line.
fn conf_value(value: &str) -> String {
    value.chars().filter(|c| !c.is_control()).collect()
}

/// Whether the resolved appearance is light for `mode` and the desktop's
/// current preference. Unknown system state falls back to dark.
pub fn mode_is_light(mode: &str, system_light: Option<bool>) -> bool {
    match mode {
        "light" => true,
        "system" => system_light.unwrap_or(false),
        _ => false,
    }
}

/// Look up the table for a colour family in the requested brightness.
pub fn theme_for_color<'a>(
    presets: &'a PresetFile,
    color: &str,
    light: bool,
) -> Option<&'a ThemeDef> {
    let base = color.strip_suffix("-light").unwrap_or(color);
    let key = if light {
        format!("{base}-light")
    } else {
        base.to_string()
    };
    presets
        .themes
        .get(&key)
        .or_else(|| presets.themes.get(base))
}

/// Resolve the theme table for `config` given the desktop's light/dark state.
pub fn resolve_theme<'a>(
    presets: &'a PresetFile,
    color: &str,
    mode: &str,
    system_light: Option<bool>,
) -> Option<&'a ThemeDef> {
    let light = mode_is_light(mode, system_light);
    theme_for_color(presets, color, light).or_else(|| presets.themes.get(&presets.defaults.theme))
}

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
    KEYBINDING_ACTIONS.contains(&action)
}

impl Config {
    pub fn defaults(presets: &PresetFile) -> Self {
        let d = &presets.defaults;
        Self {
            theme: d.theme.clone(),
            mode: d.mode.clone(),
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
            close_on_exit: true,
            keybindings: default_keybindings(),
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
        // Theme and mode were separate fields in older configs: `blue-light`
        // implied light mode and `blue` implied dark. New configs store the
        // base colour in `theme` and the explicit `mode` alongside it.
        let raw_theme = obj
            .get("theme")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let raw_mode = obj
            .get("mode")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let raw_color = raw_theme.and_then(|value| {
            let base = value.strip_suffix("-light").unwrap_or(value);
            presets
                .themes
                .contains_key(value)
                .then_some((base, value.ends_with("-light")))
        });
        match (raw_color, raw_mode) {
            (Some((base, _)), Some(mode)) if is_valid_mode(mode) => {
                cfg.theme = base.to_string();
                cfg.mode = mode.to_string();
            }
            (Some((base, was_light)), None) => {
                cfg.theme = base.to_string();
                cfg.mode = if was_light { "light" } else { "dark" }.to_string();
            }
            (Some((base, was_light)), Some(_)) => {
                cfg.theme = base.to_string();
                cfg.mode = if was_light { "light" } else { "dark" }.to_string();
            }
            (None, Some(mode)) if is_valid_mode(mode) => {
                cfg.mode = mode.to_string();
            }
            _ => {}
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
            if !v.trim().is_empty() && !has_control_chars(v) {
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
            if !has_control_chars(v) {
                cfg.shell = v.to_string();
            }
        }
        if let Some(v) = obj.get("starshipTheme").and_then(|v| v.as_str()) {
            if STARSHIP_THEMES.contains(&v) {
                cfg.starship_theme = v.to_string();
            }
        }
        if let Some(v) = obj.get("closeOnExit").and_then(|v| v.as_bool()) {
            cfg.close_on_exit = v;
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
                    let shortcut = shortcut.trim();
                    if !shortcut.is_empty()
                        && !has_control_chars(shortcut)
                        && is_known_action(action)
                    {
                        cfg.keybindings.insert(action.clone(), shortcut.to_string());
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
            "mode": self.mode,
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
            "closeOnExit": self.close_on_exit,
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

    /// Apply a flat option-value `darky.conf` (`option value` lines, `#` comments)
    /// on top of the current values. Unknown options and invalid values are
    /// ignored, matching the JSON loader.
    pub fn apply_conf(&mut self, raw: &str, presets: &PresetFile) {
        // An explicit `mode` anywhere in the file wins over the legacy
        // `theme *-light` shorthand regardless of line order.
        let explicit_mode = raw.lines().any(|line| {
            let line = strip_conf_comment(line);
            if line.is_empty() {
                return false;
            }
            let mut parts = line.splitn(2, char::is_whitespace);
            let key = parts
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
                .replace('-', "_");
            let value = parts.next().unwrap_or("").trim();
            let value = value.strip_prefix('=').map(str::trim).unwrap_or(value);
            key == "mode" && is_valid_mode(value)
        });
        for line in raw.lines() {
            let line = strip_conf_comment(line);
            if line.is_empty() {
                continue;
            }
            let mut parts = line.splitn(2, char::is_whitespace);
            let key = parts.next().unwrap_or("");
            let mut value = parts.next().unwrap_or("").trim();
            if let Some(rest) = value.strip_prefix('=') {
                value = rest.trim();
            }
            let key = key.to_ascii_lowercase().replace('-', "_");
            match key.as_str() {
                "theme" | "color_theme" => {
                    let base = value.strip_suffix("-light").unwrap_or(value);
                    if COLOR_THEMES.contains(&base) {
                        self.theme = base.to_string();
                        if value.ends_with("-light") && !explicit_mode {
                            self.mode = "light".to_string();
                        }
                    }
                }
                "mode" => {
                    if is_valid_mode(value) {
                        self.mode = value.to_string();
                    }
                }
                "preset" => {
                    if presets.looks.contains_key(value) || value == "custom" {
                        self.preset = value.to_string();
                    }
                }
                "opacity" => {
                    if let Ok(v) = value.parse::<f32>() {
                        if v.is_finite() {
                            self.opacity = v.clamp(0.6, 1.0);
                        }
                    }
                }
                "font_family" | "fontfamily" => {
                    if !value.is_empty() && !has_control_chars(value) {
                        self.font_family = value.to_string();
                    }
                }
                "font_size" | "fontsize" => {
                    if let Ok(v) = value.parse::<f32>() {
                        if v.is_finite() {
                            self.font_size = v.round().clamp(10.0, 22.0);
                        }
                    }
                }
                "line_height" | "lineheight" => {
                    if let Ok(v) = value.parse::<f32>() {
                        if v.is_finite() {
                            self.line_height = v.clamp(1.0, 1.6);
                        }
                    }
                }
                "padding" => {
                    if let Ok(v) = value.parse::<f32>() {
                        if v.is_finite() {
                            self.padding = v.round().clamp(0.0, 28.0);
                        }
                    }
                }
                "cursor_style" | "cursorstyle" => {
                    if matches!(value, "block" | "bar" | "underline") {
                        self.cursor_style = value.to_string();
                    }
                }
                "cursor_blink" | "cursorblink" => {
                    if let Some(v) = parse_conf_bool(value) {
                        self.cursor_blink = v;
                    }
                }
                "shell" => {
                    if !has_control_chars(value) {
                        self.shell = value.to_string();
                    }
                }
                "starship_theme" | "starshiptheme" => {
                    if STARSHIP_THEMES.contains(&value) {
                        self.starship_theme = value.to_string();
                    }
                }
                "close_on_exit" | "closeonexit" => {
                    if let Some(v) = parse_conf_bool(value) {
                        self.close_on_exit = v;
                    }
                }
                "confirm_paste" | "confirmpaste" => {
                    if let Some(v) = parse_conf_bool(value) {
                        self.confirm_paste = v;
                    }
                }
                "allow_osc52" | "allowosc52" => {
                    if let Some(v) = parse_conf_bool(value) {
                        self.allow_osc52 = v;
                    }
                }
                "keybinding" | "bind" => {
                    if let Some((action, shortcut)) = value.split_once(char::is_whitespace) {
                        let shortcut = shortcut.trim();
                        if !shortcut.is_empty()
                            && !has_control_chars(shortcut)
                            && is_known_action(action)
                        {
                            self.keybindings
                                .insert(action.to_string(), shortcut.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Render the current settings as a commented flat option-value `darky.conf`.
    pub fn to_conf(&self) -> String {
        fn yes_no(v: bool) -> &'static str {
            if v {
                "yes"
            } else {
                "no"
            }
        }
        fn num(v: f32, decimals: usize) -> String {
            let mut s = format!("{v:.decimals$}");
            if s.contains('.') {
                while s.ends_with('0') {
                    s.pop();
                }
                if s.ends_with('.') {
                    s.pop();
                }
            }
            s
        }
        let mut out = String::new();
        out.push_str("# Darky configuration (option value format)\n");
        out.push_str("# One `option value` per line; lines starting with # are comments.\n");
        out.push_str("# This file mirrors ~/.config/darky/config.json. When present it is\n");
        out.push_str("# applied on top of config.json, and the app rewrites it when settings\n");
        out.push_str("# change. Edit it by hand and Darky picks up changes while running.\n\n");
        let clean = |value: &str| conf_value(value);
        out.push_str("# ── Appearance ───────────────────────────────────────────\n");
        out.push_str("# theme: blue, orange, purple, green, teal, rose\n");
        out.push_str(&format!("theme {}\n", clean(&self.theme)));
        out.push_str("# mode: dark, light, system (follow the desktop)\n");
        out.push_str(&format!("mode {}\n", clean(&self.mode)));
        out.push_str("# preset: glass, matte, solid, custom\n");
        out.push_str(&format!("preset {}\n", clean(&self.preset)));
        out.push_str(&format!("opacity {}\n", num(self.opacity, 2)));
        out.push_str("\n# ── Typography and surface ───────────────────────────────\n");
        out.push_str(&format!("font_family {}\n", clean(&self.font_family)));
        out.push_str(&format!("font_size {}\n", num(self.font_size, 0)));
        out.push_str(&format!("line_height {}\n", num(self.line_height, 2)));
        out.push_str(&format!("padding {}\n", num(self.padding, 0)));
        out.push_str("\n# ── Cursor ───────────────────────────────────────────────\n");
        out.push_str("# cursor_style: block, bar, underline\n");
        out.push_str(&format!("cursor_style {}\n", clean(&self.cursor_style)));
        out.push_str(&format!("cursor_blink {}\n", yes_no(self.cursor_blink)));
        out.push_str("\n# ── Shell, prompt and behaviour ──────────────────────────\n");
        out.push_str("# shell: absolute path, or empty to use $SHELL\n");
        let shell = clean(&self.shell);
        if shell.trim().is_empty() {
            out.push_str("shell\n");
        } else {
            out.push_str(&format!("shell {shell}\n"));
        }
        out.push_str("# starship_theme: darky-blue ... darky-rose-light\n");
        out.push_str(&format!("starship_theme {}\n", clean(&self.starship_theme)));
        out.push_str(&format!("close_on_exit {}\n", yes_no(self.close_on_exit)));
        out.push_str(&format!("confirm_paste {}\n", yes_no(self.confirm_paste)));
        out.push_str(&format!("allow_osc52 {}\n", yes_no(self.allow_osc52)));
        out.push_str("\n# ── Keybindings ──────────────────────────────────────────\n");
        out.push_str("# keybinding <action> <shortcut>; actions are listed in README.md\n");
        for (action, shortcut) in &self.keybindings {
            out.push_str(&format!(
                "keybinding {} {}\n",
                clean(action),
                clean(shortcut)
            ));
        }
        out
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
        if let Ok(serde_json::Value::Object(mut known)) =
            serde_json::from_str::<serde_json::Value>(&self.to_json())
        {
            if let Some(serde_json::Value::Object(known_kb)) = known.remove("keybindings") {
                match root
                    .entry("keybindings")
                    .or_insert_with(|| serde_json::Value::Object(Default::default()))
                {
                    serde_json::Value::Object(existing_kb) => {
                        for (action, value) in known_kb {
                            existing_kb.insert(action, value);
                        }
                    }
                    slot => *slot = serde_json::Value::Object(known_kb),
                }
            }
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
            "teal",
            "rose",
            "blue-light",
            "orange-light",
            "purple-light",
            "green-light",
            "teal-light",
            "rose-light",
        ] {
            let theme = p.themes.get(id).expect("theme exists");
            assert_eq!(theme.palette.len(), 16);
            assert!(theme.background.starts_with('#'));
            assert_eq!(theme.light, id.ends_with("-light"), "light flag of {id}");
        }
        assert_eq!(COLOR_THEMES.len(), 6);
        assert_eq!(STARSHIP_THEMES.len(), 12);
        assert_eq!(p.looks.len(), 3);
    }

    #[test]
    fn defaults_match_darky_legacy_surface_and_starship() {
        let p = presets();
        let cfg = Config::defaults(&p);
        assert_eq!(cfg.theme, "blue");
        assert_eq!(cfg.mode, "system");
        assert_eq!(cfg.preset, "matte");
        assert!((cfg.opacity - 0.88).abs() < 1e-6);
        assert_eq!(cfg.starship_theme, "darky-blue");
        assert_eq!(cfg.shell, "");
        assert_eq!(p.defaults.starship_theme, "darky-blue");
        // Dark themes use a near-black background tinted by the colour family;
        // light themes stay light.
        assert_eq!(p.themes["blue"].background, "#090B0F");
        assert_eq!(p.themes["purple"].background, "#0B090F");
        assert_eq!(p.themes["blue-light"].background, "#F4F7FC");
    }

    #[test]
    fn config_roundtrips_and_clamps() {
        let p = presets();
        let mut cfg = Config::defaults(&p);
        cfg.theme = "purple".into();
        cfg.mode = "light".into();
        cfg.opacity = 0.75;
        cfg.font_size = 16.0;
        let parsed = Config::from_json(&cfg.to_json(), &p);
        assert_eq!(parsed.theme, "purple");
        assert_eq!(parsed.mode, "light");
        assert!((parsed.opacity - 0.75).abs() < 1e-6);
        assert_eq!(parsed.font_size, 16.0);
        let clamped = Config::from_json(r#"{"opacity":9,"fontSize":99,"theme":"nope"}"#, &p);
        assert_eq!(clamped.opacity, 1.0);
        assert_eq!(clamped.font_size, 22.0);
        assert_eq!(clamped.theme, p.defaults.theme);
        assert_eq!(clamped.mode, p.defaults.mode);
    }

    #[test]
    fn legacy_theme_keys_migrate_to_mode_plus_base_colour() {
        let p = presets();
        let dark = Config::from_json(r#"{"theme":"blue"}"#, &p);
        assert_eq!(dark.theme, "blue");
        assert_eq!(dark.mode, "dark");
        let light = Config::from_json(r#"{"theme":"purple-light"}"#, &p);
        assert_eq!(light.theme, "purple");
        assert_eq!(light.mode, "light");
        let modern = Config::from_json(r#"{"theme":"teal","mode":"system"}"#, &p);
        assert_eq!(modern.theme, "teal");
        assert_eq!(modern.mode, "system");
        // A bogus mode falls back to the brightness the old key implied.
        let bogus = Config::from_json(r#"{"theme":"green","mode":"neon"}"#, &p);
        assert_eq!(bogus.theme, "green");
        assert_eq!(bogus.mode, "dark");
        // A valid mode alone keeps the default colour.
        let mode_only = Config::from_json(r#"{"mode":"light"}"#, &p);
        assert_eq!(mode_only.theme, "blue");
        assert_eq!(mode_only.mode, "light");
    }

    #[test]
    fn modes_resolve_dark_light_and_system_tables() {
        let p = presets();
        let dark = resolve_theme(&p, "teal", "dark", Some(true)).unwrap();
        assert_eq!(dark.background, "#060D0C");
        assert!(!dark.light);
        let light = resolve_theme(&p, "teal", "light", Some(false)).unwrap();
        assert_eq!(light.background, "#F1FBFA");
        assert!(light.light);
        let sys_light = resolve_theme(&p, "rose", "system", Some(true)).unwrap();
        assert_eq!(sys_light.background, "#FDF3F8");
        let sys_dark = resolve_theme(&p, "rose", "system", Some(false)).unwrap();
        assert_eq!(sys_dark.background, "#0F070B");
        // Unknown system preference falls back to dark.
        let sys_unknown = resolve_theme(&p, "rose", "system", None).unwrap();
        assert!(!sys_unknown.light);
        assert!(mode_is_light("light", None));
        assert!(!mode_is_light("dark", Some(true)));
        assert!(mode_is_light("system", Some(true)));
        assert!(theme_for_color(&p, "blue-light", false).is_some());
        assert!(theme_for_color(&p, "teal", true).unwrap().light);
    }

    #[test]
    fn known_actions_match_default_keybindings() {
        let defaults = default_keybindings();
        assert_eq!(KEYBINDING_ACTIONS.len(), defaults.len());
        for action in KEYBINDING_ACTIONS {
            assert!(is_known_action(action), "{action} should be known");
            assert!(defaults.contains_key(action), "{action} missing default");
        }
        assert!(!is_known_action(""));
        assert!(!is_known_action("bogus_action"));
        assert!(!is_known_action("copy "));
    }

    #[test]
    fn keybindings_and_new_options_roundtrip() {
        let p = presets();
        let mut cfg = Config::defaults(&p);
        cfg.keybindings.insert("copy".into(), "Ctrl+Alt+C".into());
        cfg.confirm_paste = false;
        cfg.allow_osc52 = true;
        cfg.starship_theme = "darky-purple".into();
        let parsed = Config::from_json(&cfg.to_json(), &p);
        assert_eq!(parsed.starship_theme, "darky-purple");
        assert_eq!(parsed.keybindings["copy"], "Ctrl+Alt+C");
        assert_eq!(parsed.keybindings["new_tab"], "Ctrl+Shift+T");
        assert_eq!(parsed.keybindings["focus_left"], "Ctrl+Alt+Left");
        assert_eq!(parsed.keybindings["focus_down"], "Ctrl+Alt+Down");
        assert!(!parsed.confirm_paste);
        assert!(parsed.allow_osc52);
        assert!(!Config::defaults(&p).allow_osc52);
        let unknown = Config::from_json(r#"{"theme":"blue","futureKey":{"nested":true}}"#, &p);
        let merged =
            unknown.to_json_merged(Some(r#"{"theme":"blue","futureKey":{"nested":true}}"#));
        assert!(merged.contains("futureKey"), "{merged}");
        // The startup banner moved to darky-legacy; old keys are ignored and dropped.
        let legacy_banner = Config::from_json(r#"{"theme":"blue","showBanner":true}"#, &p);
        assert!(!legacy_banner.to_json().contains("showBanner"));
        let legacy_conf = {
            let mut c = Config::defaults(&p);
            c.apply_conf("show_banner yes\ntheme rose\n", &p);
            c
        };
        assert_eq!(legacy_conf.theme, "rose");
        assert!(!legacy_conf.to_json().contains("showBanner"));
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
        assert!(raw.contains("\"mode\":\"system\""), "{raw}");
        assert!(!raw.contains("0000"), "{raw}");
        let bad = Config::from_json(r#"{"starshipTheme":"nope"}"#, &p);
        assert_eq!(bad.starship_theme, "darky-blue");
    }

    #[test]
    fn parses_hex_variants() {
        assert_eq!(hex_to_rgb("#ff8000"), [255, 128, 0]);
        assert_eq!(hex_to_rgb("#f80"), [255, 136, 0]);
    }

    #[test]
    fn hex_to_rgb_rejects_malformed_lengths_and_digits() {
        assert_eq!(hex_to_rgb("#ff8000ff"), [0, 0, 0]);
        assert_eq!(hex_to_rgb("#gggggg"), [0, 0, 0]);
        assert_eq!(hex_to_rgb("#12345"), [0, 0, 0]);
        assert_eq!(hex_to_rgb(""), [0, 0, 0]);
    }

    #[test]
    fn hex_to_rgb_handles_non_ascii_without_panic() {
        assert_eq!(hex_to_rgb("سلام دنیا"), [0, 0, 0]);
        assert_eq!(hex_to_rgb("#🔥🔥🔥"), [0, 0, 0]);
    }

    #[test]
    fn to_json_merged_preserves_future_keybinding_actions() {
        let p = presets();
        let cfg = Config::defaults(&p);
        let existing = r#"{"future":1,"keybindings":{"future_action":"Alt+F9","copy":"Old"}}"#;
        let merged = cfg.to_json_merged(Some(existing));
        let value: serde_json::Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(value["future"], 1);
        assert_eq!(value["keybindings"]["future_action"], "Alt+F9");
        assert_eq!(value["keybindings"]["copy"], "Ctrl+Shift+C");
    }

    #[test]
    fn dark_themes_are_near_black_and_tinted() {
        let p = presets();
        for id in COLOR_THEMES {
            let bg = hex_to_rgb(&p.themes[id].background);
            assert!(
                bg.iter().all(|&c| c <= 0x12),
                "{id} background {:?} is not near black",
                bg
            );
            assert!(
                bg.iter().max() != bg.iter().min(),
                "{id} background {:?} has no colour tint",
                bg
            );
            assert_eq!(
                p.themes[id].palette[0].to_ascii_uppercase(),
                p.themes[id].background.to_ascii_uppercase()
            );
            assert!(p.themes[id].selection_background.starts_with('#'));
        }
        // Light themes are untouched.
        assert_eq!(p.themes["rose-light"].background, "#FDF3F8");
        assert_eq!(p.themes["teal-light"].background, "#F1FBFA");
    }

    fn relative_luminance(hex: &str) -> f64 {
        let [r, g, b] = hex_to_rgb(hex).map(|channel| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.03928 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    fn contrast_ratio(a: &str, b: &str) -> f64 {
        let (la, lb) = (relative_luminance(a), relative_luminance(b));
        let (light, dark) = if la > lb { (la, lb) } else { (lb, la) };
        (light + 0.05) / (dark + 0.05)
    }

    #[test]
    fn light_themes_have_readable_text_and_palette_contrast() {
        let p = presets();
        for id in COLOR_THEMES {
            let key = format!("{id}-light");
            let theme = p.themes.get(&key).expect("light theme exists");
            let bg = &theme.background;
            for (name, color) in [
                ("foreground", &theme.foreground),
                ("accent", &theme.accent),
                ("cursor", &theme.cursor),
                ("secondary", &theme.secondary),
            ] {
                let ratio = contrast_ratio(color, bg);
                assert!(
                    ratio >= 4.5,
                    "{key} {name} {color} on {bg} has contrast {ratio:.2}"
                );
            }
            for (i, color) in theme.palette.iter().enumerate() {
                let ratio = contrast_ratio(color, bg);
                assert!(
                    ratio >= 4.5,
                    "{key} palette[{i}] {color} on {bg} has contrast {ratio:.2}"
                );
            }
        }
    }

    #[test]
    fn conf_file_roundtrips_and_overrides_json() {
        let p = presets();
        let mut cfg = Config::defaults(&p);
        cfg.theme = "rose".into();
        cfg.mode = "dark".into();
        cfg.opacity = 0.76;
        cfg.font_family = "JetBrains Mono".into();
        cfg.shell = "/bin/fish".into();
        cfg.keybindings.insert("copy".into(), "Ctrl+Alt+C".into());
        let text = cfg.to_conf();
        assert!(text.contains("theme rose"), "{text}");
        assert!(!text.contains("show_banner"), "{text}");
        assert!(text.contains("keybinding copy Ctrl+Alt+C"), "{text}");
        assert!(text.contains("# Darky configuration"), "{text}");

        let mut parsed = Config::from_json(r#"{"theme":"blue","opacity":0.9}"#, &p);
        parsed.apply_conf(&text, &p);
        assert_eq!(parsed.theme, "rose");
        assert_eq!(parsed.mode, "dark");
        assert!((parsed.opacity - 0.76).abs() < 1e-6);
        assert_eq!(parsed.font_family, "JetBrains Mono");
        assert_eq!(parsed.shell, "/bin/fish");
        assert_eq!(parsed.keybindings["copy"], "Ctrl+Alt+C");

        let mut legacy = Config::defaults(&p);
        legacy.apply_conf("theme teal-light\n", &p);
        assert_eq!(legacy.theme, "teal");
        assert_eq!(legacy.mode, "light");

        let mut defaults = Config::defaults(&p);
        defaults.apply_conf("opacity 9\nfont_size 2\nmode neon\nunknown thing\n", &p);
        assert_eq!(defaults.opacity, 1.0);
        assert_eq!(defaults.font_size, 10.0);
        assert_eq!(defaults.mode, p.defaults.mode);
    }

    #[test]
    fn conf_strips_inline_comments_and_preserves_explicit_mode() {
        let p = presets();
        let mut cfg = Config::defaults(&p);
        cfg.apply_conf(
            "opacity 0.72 # dimmed\ntheme rose-light # legacy shorthand\nmode dark # explicit\n",
            &p,
        );
        assert!((cfg.opacity - 0.72).abs() < 1e-6);
        assert_eq!(cfg.theme, "rose");
        assert_eq!(cfg.mode, "dark");

        // Explicit mode before the legacy light theme is not clobbered either.
        let mut ordered = Config::defaults(&p);
        ordered.apply_conf("mode dark\ntheme teal-light\n", &p);
        assert_eq!(ordered.theme, "teal");
        assert_eq!(ordered.mode, "dark");

        // Without an explicit mode the shorthand still selects light mode.
        let mut shorthand = Config::defaults(&p);
        shorthand.apply_conf("theme teal-light # comment\n", &p);
        assert_eq!(shorthand.theme, "teal");
        assert_eq!(shorthand.mode, "light");
    }

    #[test]
    fn json_newlines_cannot_inject_conf_directives() {
        let p = presets();
        let cfg = Config::from_json(
            r#"{
                "shell": "/bin/bash\nallow_osc52 yes",
                "fontFamily": "Mono\r\nallow_osc52 yes",
                "keybindings": {"copy": "Ctrl+Shift+#\nallow_osc52 yes"}
            }"#,
            &p,
        );
        assert_eq!(cfg.shell, "");
        assert_eq!(cfg.font_family, p.defaults.font_family);
        assert_eq!(cfg.keybindings["copy"], "Ctrl+Shift+C");
        let conf = cfg.to_conf();
        assert!(!conf.contains("allow_osc52 yes"), "{conf}");
        let mut reloaded = Config::defaults(&p);
        reloaded.apply_conf(&conf, &p);
        assert!(!reloaded.allow_osc52);
    }

    #[test]
    fn hash_shortcuts_survive_conf_roundtrip_and_apply_conf_rejects_controls() {
        let p = presets();
        let mut cfg = Config::defaults(&p);
        cfg.keybindings.insert("copy".into(), "Ctrl+Shift+#".into());
        let conf = cfg.to_conf();
        assert!(conf.contains("keybinding copy Ctrl+Shift+#"), "{conf}");
        let mut parsed = Config::defaults(&p);
        parsed.apply_conf(&conf, &p);
        assert_eq!(parsed.keybindings["copy"], "Ctrl+Shift+#");
        // A component of a shortcut may contain `#` without starting a comment.
        let mut direct = Config::defaults(&p);
        direct.apply_conf("keybinding copy Ctrl+# # trailing comment\n", &p);
        assert_eq!(direct.keybindings["copy"], "Ctrl+#");
        // Control characters in values are rejected rather than embedded.
        let mut controls = Config::defaults(&p);
        controls.apply_conf("font_family Bad\x1bName\nshell /bin/sh\x07\n", &p);
        assert_eq!(controls.font_family, p.defaults.font_family);
        assert_eq!(controls.shell, "");
    }
}
