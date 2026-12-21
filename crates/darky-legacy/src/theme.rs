//! Theme resolution, desktop appearance detection, terminal registry,
//! preset helpers and the Darky terminal app config.

use crate::app;
use crate::palette::{self, Palette};
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::process::Command;

pub const TERMINAL_TABLE: [(&str, &str); 14] = [
    ("konsole", "konsole"),
    ("kitty", "kitty"),
    ("alacritty", "alacritty"),
    ("wezterm", "wezterm"),
    ("foot", "foot"),
    ("ghostty", "ghostty"),
    ("blackbox", "blackbox-terminal"),
    ("tilix", "tilix"),
    ("gnome-terminal", "gnome-terminal"),
    ("xfce4-terminal", "xfce4-terminal"),
    ("terminator", "terminator"),
    ("xterm", "xterm"),
    ("urxvt", "urxvt"),
    ("st", "st"),
];

pub fn writer_alias(term: &str) -> &str {
    match term {
        "urxvt" | "st" => "xterm",
        other => other,
    }
}

pub fn detect_desktop() -> String {
    let raw = app::env_nonempty("XDG_CURRENT_DESKTOP")
        .or_else(|| app::env_nonempty("XDG_SESSION_DESKTOP"))
        .or_else(|| app::env_nonempty("DESKTOP_SESSION"))
        .unwrap_or_default();
    let xdg = raw.to_ascii_lowercase();
    let desktop =
        if app::env_nonempty("HYPRLAND_INSTANCE_SIGNATURE").is_some() || xdg.contains("hyprland") {
            "hyprland"
        } else if xdg.contains("kde") || xdg.contains("plasma") {
            "kde"
        } else if xdg.contains("gnome") || xdg.contains("unity") {
            "gnome"
        } else if xdg.contains("xfce") {
            "xfce"
        } else if xdg.contains("cinnamon") {
            "cinnamon"
        } else if xdg.contains("mate") {
            "mate"
        } else if xdg.contains("lxqt") {
            "lxqt"
        } else if xdg.contains("lxde") {
            "lxde"
        } else if xdg.contains("sway") {
            "sway"
        } else if xdg.contains("cosmic") {
            "cosmic"
        } else if xdg.contains("budgie") {
            "budgie"
        } else if !xdg.is_empty() {
            // Return the first colon-separated component for unknown desktops.
            return xdg.split(':').next().unwrap_or("").to_string();
        } else if app::env_nonempty("GNOME_DESKTOP_SESSION_ID").is_some() {
            "gnome"
        } else if app::cmd_exists("Hyprland") {
            "hyprland"
        } else {
            "unknown"
        };
    app::info(&format!("Detected desktop: {desktop}"));
    desktop.to_string()
}

pub fn detect_terminals() -> Vec<String> {
    let mut out = Vec::new();
    let add = |out: &mut Vec<String>, name: &str| {
        if !out.iter().any(|t| t == name) {
            out.push(name.to_string());
        }
    };
    for (name, cmd) in TERMINAL_TABLE {
        if app::cmd_exists(cmd) {
            add(&mut out, name);
        }
    }
    if !app::cmd_exists("blackbox-terminal")
        && app::cmd_exists("flatpak")
        && app::output_str("flatpak", &["list"])
            .to_ascii_lowercase()
            .contains("com.raggesilver.blackbox")
    {
        add(&mut out, "blackbox");
    }
    if !app::cmd_exists("konsole") {
        let mut has = false;
        if app::cmd_exists("flatpak")
            && app::output_str("flatpak", &["list"])
                .to_ascii_lowercase()
                .contains("konsole")
        {
            has = true;
        } else if app::cmd_exists("snap") {
            if let Some(text) = app::run_capture("snap", &["list"]) {
                if text
                    .lines()
                    .any(|l| l.to_ascii_lowercase().starts_with("konsole"))
                {
                    has = true;
                }
            }
        }
        if has {
            add(&mut out, "konsole");
        }
    }
    out
}

pub fn current_theme() -> String {
    let p = app::state_dir().join("current-theme");
    app::read_to_string(&p)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

pub fn write_current_theme(name: &str) -> bool {
    let dir = app::state_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    app::write_atomic(&dir.join("current-theme"), &format!("{name}\n"))
}

pub fn base_theme(name: &str) -> String {
    name.strip_suffix("-light").unwrap_or(name).to_string()
}

pub fn mode_desktop() -> String {
    if let Some(d) = app::env_nonempty("DESKTOP") {
        if d != "unknown" {
            return d;
        }
    }
    let e = app::env_nonempty("XDG_CURRENT_DESKTOP")
        .or_else(|| app::env_nonempty("XDG_SESSION_DESKTOP"))
        .or_else(|| app::env_nonempty("DESKTOP_SESSION"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    if e.contains("hyprland") {
        "hyprland".into()
    } else if e.contains("kde") || e.contains("plasma") {
        "kde".into()
    } else if e.contains("gnome") || e.contains("unity") {
        "gnome".into()
    } else if e.contains("xfce") {
        "xfce".into()
    } else {
        e.split(':').next().unwrap_or("").to_string()
    }
}

pub fn plasma_is_light() -> bool {
    let mut scheme = String::new();
    let home = app::home();
    for kc in ["kreadconfig6", "kreadconfig5"] {
        if !app::cmd_exists(kc) {
            continue;
        }
        scheme = app::capture_trim(
            kc,
            &[
                "--file",
                "kdeglobals",
                "--group",
                "General",
                "--key",
                "ColorScheme",
            ],
        );
        if !scheme.is_empty() {
            break;
        }
    }
    if scheme.is_empty() {
        let kdeglobals = home.join(".config/kdeglobals");
        if kdeglobals.is_file() {
            let text = app::read_lossy(&kdeglobals);
            let mut in_general = false;
            for line in text.lines() {
                if line.starts_with('[') {
                    in_general = line == "[General]";
                    continue;
                }
                if in_general {
                    if let Some(v) = line.strip_prefix("ColorScheme=") {
                        scheme = v.to_string();
                        break;
                    }
                }
            }
        }
    }
    if !scheme.is_empty() {
        let mut files = vec![
            home.join(format!(".local/share/color-schemes/{scheme}.colorscheme")),
            PathBuf::from(format!("/usr/share/color-schemes/{scheme}.colorscheme")),
        ];
        files.retain(|p| p.is_file());
        let mut bg = String::new();
        if let Some(file) = files.first() {
            let text = app::read_lossy(file);
            let mut in_window = false;
            for line in text.lines() {
                if line.starts_with('[') {
                    in_window = line == "[Colors:Window]";
                    continue;
                }
                if in_window {
                    if let Some(v) = line.strip_prefix("BackgroundNormal=") {
                        bg = v.to_string();
                        break;
                    }
                }
            }
        }
        let parts: Vec<&str> = bg.split(',').collect();
        if parts.len() == 3 {
            let r: i32 = parts[0].parse().unwrap_or(-1);
            let g: i32 = parts[1].parse().unwrap_or(-1);
            let b: i32 = parts[2].parse().unwrap_or(-1);
            if r >= 0 && g >= 0 && b >= 0 {
                let lum = (r * 299 + g * 587 + b * 114) / 1000;
                return lum >= 128;
            }
        }
    }
    scheme.to_ascii_lowercase().contains("light")
}

fn trim_quotes(s: &str) -> String {
    s.trim()
        .trim_matches(|c| c == '\'' || c == '"')
        .trim()
        .to_string()
}

pub fn gnome_is_light() -> bool {
    let home = app::home();
    if app::cmd_exists("gsettings") {
        let scheme = app::capture_trim(
            "gsettings",
            &["get", "org.gnome.desktop.interface", "color-scheme"],
        )
        .to_ascii_lowercase()
        .replace(['\'', '"', ' '], "");
        if scheme.contains("prefer-dark") {
            return false;
        }
        if scheme.contains("prefer-light") {
            return true;
        }
        let gtk = trim_quotes(&app::capture_trim(
            "gsettings",
            &["get", "org.gnome.desktop.interface", "gtk-theme"],
        ));
        if gtk.to_ascii_lowercase().contains("dark") {
            return false;
        }
        if !gtk.is_empty() {
            return true;
        }
    }
    if let Some(gtk) = app::env_nonempty("GTK_THEME") {
        return !gtk.to_ascii_lowercase().contains("dark");
    }
    let ini = home.join(".config/gtk-3.0/settings.ini");
    if ini.is_file() {
        let text = app::read_lossy(&ini);
        let mut in_settings = false;
        for line in text.lines() {
            if line.starts_with('[') {
                in_settings = line == "[Settings]";
                continue;
            }
            if in_settings {
                if let Some(v) = line.strip_prefix("gtk-theme-name=") {
                    let v = v.trim();
                    if v.to_ascii_lowercase().contains("dark") {
                        return false;
                    }
                    if !v.is_empty() {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub fn xfce_is_light() -> bool {
    if !app::cmd_exists("xfconf-query") {
        return false;
    }
    let theme = app::capture_trim("xfconf-query", &["-c", "xsettings", "-p", "/Net/ThemeName"]);
    let lower = theme.to_ascii_lowercase();
    if lower.contains("dark") {
        false
    } else {
        !theme.is_empty()
    }
}

pub fn system_is_light() -> bool {
    match mode_desktop().as_str() {
        "gnome" => gnome_is_light(),
        "kde" => plasma_is_light(),
        "xfce" => xfce_is_light(),
        _ => {
            if app::cmd_exists("gsettings") {
                if let Some(schemas) = app::run_capture("gsettings", &["list-schemas"]) {
                    if schemas.lines().any(|l| l == "org.gnome.desktop.interface") {
                        return gnome_is_light();
                    }
                }
            }
            false
        }
    }
}

pub fn resolve_theme_name(want: &str) -> Option<String> {
    let want = want.to_ascii_lowercase();
    if palette::THEMES.contains(&want.as_str()) {
        return Some(want);
    }
    match want.as_str() {
        "light" | "dark" | "auto" => {
            let cur = current_theme();
            let mut base = base_theme(&cur);
            if base.is_empty() {
                base = "blue".into();
            }
            let light = match want.as_str() {
                "light" => true,
                "dark" => false,
                _ => system_is_light(),
            };
            if light {
                Some(format!("{base}-light"))
            } else {
                Some(base)
            }
        }
        _ => None,
    }
}

pub fn darky_terminal_config_path() -> PathBuf {
    for key in ["DARKY_CONFIG", "DARKY_TERMINAL_CONFIG"] {
        if let Some(explicit) = app::env_nonempty(key) {
            return PathBuf::from(explicit);
        }
    }
    app::darky_config_path()
}

/// Path of the kitty-style `darky.conf` kept in sync with `config.json`.
pub fn darky_conf_path() -> PathBuf {
    if let Some(explicit) = app::env_nonempty("DARKY_CONF") {
        return PathBuf::from(explicit);
    }
    darky_terminal_config_path().with_file_name("darky.conf")
}

/// Update the appearance keys the legacy CLI changes inside an existing
/// `darky.conf`, preserving comments, ordering and unrelated keys.
fn sync_darky_conf(theme: &str, preset: Option<&str>, opacity: Option<f64>, font_family: &str) {
    let path = darky_conf_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut set_key = |keys: &[&str], key: &str, value: String| {
        let mut replaced = false;
        for line in lines.iter_mut() {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                continue;
            }
            let current = trimmed.split_whitespace().next().unwrap_or("");
            if keys.iter().any(|k| current.eq_ignore_ascii_case(k)) {
                *line = format!("{key} {value}");
                replaced = true;
            }
        }
        if !replaced {
            lines.push(format!("{key} {value}"));
        }
    };
    set_key(&["theme", "color_theme"], "theme", theme.to_string());
    if let Some(preset) = preset {
        set_key(&["preset"], "preset", preset.to_string());
    }
    if let Some(opacity) = opacity {
        let mut s = format!("{opacity:.2}");
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
        set_key(&["opacity"], "opacity", s);
    }
    set_key(
        &["font_family", "fontfamily"],
        "font_family",
        font_family.to_string(),
    );
    let content = format!("{}\n", lines.join("\n"));
    let _ = app::write_atomic(&path, &content);
}

pub fn resolve_terminal_preset(s: &str) -> Option<&'static str> {
    match s.to_ascii_lowercase().as_str() {
        "matte" | "matte-glass" | "default" => Some("matte"),
        "glass" | "clear" => Some("glass"),
        "solid" | "opaque" => Some("solid"),
        _ => None,
    }
}

pub fn terminal_preset_name(preset: &str) -> &'static str {
    match preset {
        "glass" => "Glass",
        "solid" => "Solid",
        _ => "Matte glass",
    }
}

pub fn terminal_preset_opacity(preset: &str) -> &'static str {
    match preset {
        "glass" => "0.80",
        "solid" => "1.0",
        _ => "0.88",
    }
}

pub fn terminal_preset_percent(preset: &str) -> &'static str {
    match preset {
        "glass" => "80",
        "solid" => "100",
        _ => "88",
    }
}

/// Apply the Darky app config. `mode` is "full" or "theme".
pub fn apply_darky_terminal_config(
    mode: &str,
    pal: &Palette,
    preset: &str,
    opacity: &str,
    preset_chosen: bool,
    font_family: &str,
) -> bool {
    let cfg = darky_terminal_config_path();
    if let Some(parent) = cfg.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            app::warn(&format!("Darky: could not create {}.", parent.display()));
            return false;
        }
    }
    if mode == "full" && cfg.is_file() {
        app::backup_once(&cfg);
    }
    let existed = cfg.is_file();
    let mut data: Map<String, Value> = if existed {
        // Never treat an unreadable or invalid config as empty and overwrite
        // the user's existing file.
        let raw = match std::fs::read_to_string(&cfg) {
            Ok(raw) => raw,
            Err(err) => {
                app::warn(&format!("Darky: could not read {}: {err}", cfg.display()));
                return false;
            }
        };
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) => map,
            Ok(_) => {
                app::warn(&format!(
                    "Darky: {} is not a JSON object — keeping it unchanged.",
                    cfg.display()
                ));
                return false;
            }
            Err(err) => {
                app::warn(&format!(
                    "Darky: {} contains invalid JSON ({err}) — keeping it unchanged.",
                    cfg.display()
                ));
                return false;
            }
        }
    } else {
        Map::new()
    };
    let opacity_val: f64 = opacity.parse().unwrap_or(0.88);
    let defaults: Vec<(&str, Value)> = vec![
        ("theme", Value::String(pal.key.to_string())),
        ("preset", Value::String(preset.to_string())),
        ("opacity", serde_json::json!(opacity_val)),
        ("fontFamily", Value::String(font_family.to_string())),
        ("fontSize", serde_json::json!(13)),
        ("lineHeight", serde_json::json!(1.2)),
        ("padding", serde_json::json!(14)),
        ("cursorStyle", Value::String("block".into())),
        ("cursorBlink", Value::Bool(true)),
        ("shell", Value::String("".into())),
    ];
    for (k, v) in defaults {
        data.entry(k.to_string()).or_insert(v);
    }
    let effective_font = data
        .get("fontFamily")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(font_family)
        .to_string();
    data.insert("theme".into(), Value::String(pal.key.to_string()));
    if mode == "full" && (preset_chosen || !existed) {
        data.insert("preset".into(), Value::String(preset.to_string()));
        data.insert("opacity".into(), serde_json::json!(opacity_val));
    }
    let content = app::json_pretty(&Value::Object(data));
    if !app::write_atomic(&cfg, &content) {
        app::warn(&format!("Darky: could not write {}.", cfg.display()));
        return false;
    }
    let conf_preset = if mode == "full" && (preset_chosen || !existed) {
        Some(preset)
    } else {
        None
    };
    let conf_opacity = if mode == "full" && (preset_chosen || !existed) {
        Some(opacity_val)
    } else {
        None
    };
    sync_darky_conf(pal.key, conf_preset, conf_opacity, &effective_font);
    if mode == "full" {
        app::success(&format!(
            "Darky config written: {} · {}.",
            pal.name,
            terminal_preset_name(preset)
        ));
    } else {
        app::info(&format!("Darky theme updated: {}.", pal.name));
    }
    true
}

/// Run a command, inheriting stdout/stderr, returning success.
pub fn run_ok(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
