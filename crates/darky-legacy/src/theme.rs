//! Theme resolution, desktop appearance detection, terminal registry,
//! preset helpers and the Darky terminal app config.

use crate::app;
use crate::palette::{self, Palette};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const TERMINAL_TABLE: [(&str, &str); 13] = [
    ("konsole", "konsole"),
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

fn gsettings_interface_is_light(schema: &str) -> Option<bool> {
    if !app::cmd_exists("gsettings") {
        return None;
    }
    let scheme = app::capture_trim("gsettings", &["get", schema, "color-scheme"])
        .to_ascii_lowercase()
        .replace(['\'', '"', ' '], "");
    if scheme.contains("prefer-dark") {
        return Some(false);
    }
    if scheme.contains("prefer-light") {
        return Some(true);
    }
    let gtk = trim_quotes(&app::capture_trim(
        "gsettings",
        &["get", schema, "gtk-theme"],
    ));
    if gtk.is_empty() {
        return None;
    }
    Some(!gtk.to_ascii_lowercase().contains("dark"))
}

fn gtk_settings_file_is_light(path: &Path) -> Option<bool> {
    if !path.is_file() {
        return None;
    }
    let text = app::read_lossy(path);
    let mut in_settings = false;
    let mut prefer_dark = false;
    for line in text.lines() {
        if line.starts_with('[') {
            in_settings = line == "[Settings]";
            continue;
        }
        if !in_settings {
            continue;
        }
        if let Some(v) = line.strip_prefix("gtk-theme-name=") {
            let v = v.trim();
            if !v.is_empty() {
                return Some(!v.to_ascii_lowercase().contains("dark"));
            }
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "gtk-application-prefer-dark-theme" {
                prefer_dark = matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true");
            }
        }
    }
    if prefer_dark {
        Some(false)
    } else {
        None
    }
}

/// GTK theme fallback shared by GNOME-like and generic desktops.
fn gtk_fallback_is_light() -> Option<bool> {
    if let Some(gtk) = app::env_nonempty("GTK_THEME") {
        return Some(!gtk.to_ascii_lowercase().contains("dark"));
    }
    let home = app::home();
    for path in [
        home.join(".config/gtk-4.0/settings.ini"),
        home.join(".config/gtk-3.0/settings.ini"),
    ] {
        if let Some(light) = gtk_settings_file_is_light(&path) {
            return Some(light);
        }
    }
    None
}

pub fn gnome_is_light() -> bool {
    if let Some(light) = gsettings_interface_is_light("org.gnome.desktop.interface") {
        return light;
    }
    gtk_fallback_is_light().unwrap_or(false)
}

fn xfce_theme_setting() -> Option<String> {
    if !app::cmd_exists("xfconf-query") {
        return None;
    }
    let theme = app::capture_trim("xfconf-query", &["-c", "xsettings", "-p", "/Net/ThemeName"]);
    (!theme.is_empty()).then_some(theme)
}

pub fn xfce_is_light() -> bool {
    if let Some(theme) = xfce_theme_setting() {
        return !theme.to_ascii_lowercase().contains("dark");
    }
    gtk_fallback_is_light().unwrap_or(false)
}

fn gsettings_schema_for(desktop: &str) -> Option<&'static str> {
    if !app::cmd_exists("gsettings") {
        return None;
    }
    let candidates: &[&'static str] = match desktop {
        "cinnamon" => &[
            "org.cinnamon.desktop.interface",
            "org.gnome.desktop.interface",
        ],
        "mate" => &["org.mate.interface", "org.gnome.desktop.interface"],
        _ => &["org.gnome.desktop.interface"],
    };
    let schemas = app::run_capture("gsettings", &["list-schemas"]).unwrap_or_default();
    candidates
        .iter()
        .copied()
        .find(|schema| schemas.lines().any(|line| line == *schema))
}

fn generic_is_light(desktop: &str) -> bool {
    if desktop == "xfce" {
        if let Some(theme) = xfce_theme_setting() {
            return !theme.to_ascii_lowercase().contains("dark");
        }
    }
    if let Some(schema) = gsettings_schema_for(desktop) {
        if let Some(light) = gsettings_interface_is_light(schema) {
            return light;
        }
    }
    if desktop != "kde" && desktop != "xfce" {
        if let Some(theme) = xfce_theme_setting() {
            return !theme.to_ascii_lowercase().contains("dark");
        }
    }
    gtk_fallback_is_light().unwrap_or(false)
}

pub fn system_is_light() -> bool {
    let desktop = mode_desktop();
    match desktop.as_str() {
        "kde" => {
            if app::cmd_exists("kreadconfig6")
                || app::cmd_exists("kreadconfig5")
                || app::home().join(".config/kdeglobals").is_file()
            {
                plasma_is_light()
            } else {
                generic_is_light(&desktop)
            }
        }
        "gnome" | "unity" => gnome_is_light(),
        _ => generic_is_light(&desktop),
    }
}

/// Snapshot of every readable desktop appearance source. The watcher compares
/// this string and re-applies `theme auto` whenever any value changes.
pub fn appearance_signature() -> String {
    let mut out = String::new();
    let desktop = mode_desktop();
    // KDE does not use gsettings for its own appearance; avoid spawning it
    // every poll on Plasma sessions.
    if desktop != "kde" {
        if let Some(schema) = gsettings_schema_for(&desktop) {
            let scheme = app::capture_trim("gsettings", &["get", schema, "color-scheme"]);
            let gtk = app::capture_trim("gsettings", &["get", schema, "gtk-theme"]);
            out.push_str(&format!("{schema}:{scheme}:{gtk}\n"));
        }
    }
    for tool in ["kreadconfig6", "kreadconfig5"] {
        if app::cmd_exists(tool) {
            let scheme = app::capture_trim(
                tool,
                &[
                    "--file",
                    "kdeglobals",
                    "--group",
                    "General",
                    "--key",
                    "ColorScheme",
                ],
            );
            out.push_str(&format!("{tool}:{scheme}\n"));
            break;
        }
    }
    let kdeglobals = app::home().join(".config/kdeglobals");
    if kdeglobals.is_file() {
        out.push_str(&format!("kdeglobals:{}\n", app::read_lossy(&kdeglobals)));
    }
    if let Some(theme) = xfce_theme_setting() {
        out.push_str(&format!("xfce:{theme}\n"));
    }
    if let Some(gtk) = app::env_nonempty("GTK_THEME") {
        out.push_str(&format!("env:{gtk}\n"));
    }
    for path in [
        app::home().join(".config/gtk-4.0/settings.ini"),
        app::home().join(".config/gtk-3.0/settings.ini"),
    ] {
        if path.is_file() {
            out.push_str(&format!("{}:{}\n", path.display(), app::read_lossy(&path)));
        }
    }
    out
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

/// Path of the option-value style `darky.conf` kept in sync with `config.json`.
pub fn darky_conf_path() -> PathBuf {
    if let Some(explicit) = app::env_nonempty("DARKY_CONF") {
        return PathBuf::from(explicit);
    }
    darky_terminal_config_path().with_file_name("darky.conf")
}

/// Split a `darky.conf` line into its key and the byte offset where the
/// value starts, preserving the original indentation, key spelling and
/// separator (` `, ` = `, `=`, ...). Comment-only and blank lines return
/// `None`. Inline `#` comments are left to the caller.
fn conf_key_and_value_start(line: &str) -> Option<(&str, usize)> {
    let trimmed = line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let indent = line.len() - trimmed.len();
    let bytes = line.as_bytes();
    let mut key_end = indent;
    while key_end < bytes.len() && !matches!(bytes[key_end], b' ' | b'\t') && bytes[key_end] != b'='
    {
        key_end += 1;
    }
    let key = &line[indent..key_end];
    if key.is_empty() {
        return None;
    }
    let mut cursor = key_end;
    while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
        cursor += 1;
    }
    if cursor < bytes.len() && bytes[cursor] == b'=' {
        cursor += 1;
        while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
            cursor += 1;
        }
    }
    Some((key, cursor))
}

/// Replace the value of a matched line in place, keeping indentation, key
/// spelling, separator whitespace and any inline comment.
fn conf_line_with_value(line: &str, keys: &[&str], value: &str) -> Option<(String, bool)> {
    let (key, value_start) = conf_key_and_value_start(line)?;
    if !keys.iter().any(|k| key.eq_ignore_ascii_case(k)) {
        return None;
    }
    let prefix = &line[..value_start];
    let rest = &line[value_start..];
    let (value_code, comment) = crate::config::strip_hash_comment(rest);
    let trimmed_start = value_code.trim_start();
    let leading = &value_code[..value_code.len() - trimmed_start.len()];
    let old_value = trimmed_start.trim_end();
    let trailing = &trimmed_start[old_value.len()..];
    if old_value == value {
        return Some((line.to_string(), false));
    }
    let separator = if value.is_empty() || prefix.ends_with([' ', '\t', '=']) {
        ""
    } else {
        " "
    };
    // When the old line had no value (e.g. `theme # note`), keep a gap
    // before the inline comment.
    let comment_gap = if !comment.is_empty() && trailing.is_empty() {
        " "
    } else {
        ""
    };
    Some((
        format!("{prefix}{separator}{leading}{value}{trailing}{comment_gap}{comment}"),
        true,
    ))
}

fn conf_set(
    lines: &mut Vec<String>,
    keys: &[&str],
    canonical_key: &str,
    value: &str,
) -> (bool, bool) {
    let mut found = false;
    let mut changed = false;
    for line in lines.iter_mut() {
        if let Some((updated, line_changed)) = conf_line_with_value(line, keys, value) {
            found = true;
            if line_changed {
                *line = updated;
                changed = true;
            }
        }
    }
    if !found {
        lines.push(format!("{canonical_key} {value}"));
        changed = true;
    }
    (changed, !found)
}

fn format_conf_opacity(opacity: f64) -> String {
    let mut text = format!("{opacity:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

fn theme_base_and_mode(theme: &str) -> (&str, &str) {
    match theme.strip_suffix("-light") {
        Some(base) => (base, "light"),
        None => (theme, "dark"),
    }
}

/// Pure core of [`sync_darky_conf`]: returns the updated file contents only
/// when something changed, so callers can skip writing (and keep the file's
/// mtime) for a no-op sync.
fn sync_darky_conf_text(
    text: &str,
    theme: &str,
    preset: Option<&str>,
    opacity: Option<f64>,
    font_family: &str,
) -> Option<String> {
    let (theme, mode) = theme_base_and_mode(theme);
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect();
    let trailing_newline =
        lines.last().map(|line| line.is_empty()).unwrap_or(false) && !text.is_empty();
    if lines.last().map(|line| line.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    if text.is_empty() {
        lines.clear();
    }
    let original_len = lines.len();
    let mut changed = false;
    let (c, _) = conf_set(&mut lines, &["theme", "color_theme"], "theme", theme);
    changed |= c;
    let (c, _) = conf_set(&mut lines, &["mode"], "mode", mode);
    changed |= c;
    if let Some(preset) = preset {
        let (c, _) = conf_set(&mut lines, &["preset"], "preset", preset);
        changed |= c;
    }
    if let Some(opacity) = opacity {
        let value = format_conf_opacity(opacity);
        let (c, _) = conf_set(&mut lines, &["opacity"], "opacity", &value);
        changed |= c;
    }
    let (c, _) = conf_set(
        &mut lines,
        &["font_family", "fontfamily"],
        "font_family",
        font_family,
    );
    changed |= c;
    if !changed {
        return None;
    }
    let appended = lines.len() > original_len;
    let mut out = lines.join(newline);
    if trailing_newline || appended {
        out.push_str(newline);
    }
    Some(out)
}

/// Update the appearance keys the legacy CLI changes inside an existing
/// `darky.conf`, preserving comments, indentation, key spelling, separator
/// whitespace, inline comments, CRLF line endings, ordering and unrelated
/// keys. A sync that changes nothing does not rewrite the file.
fn sync_darky_conf(
    path: &Path,
    theme: &str,
    preset: Option<&str>,
    opacity: Option<f64>,
    font_family: &str,
) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    if let Some(updated) = sync_darky_conf_text(&text, theme, preset, opacity, font_family) {
        let _ = app::write_atomic(path, &updated);
    }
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
    let conf = darky_conf_path();
    apply_darky_terminal_config_at(
        &cfg,
        &conf,
        mode,
        pal,
        preset,
        opacity,
        preset_chosen,
        font_family,
    )
}

#[allow(clippy::too_many_arguments)]
fn apply_darky_terminal_config_at(
    cfg: &Path,
    conf: &Path,
    mode: &str,
    pal: &Palette,
    preset: &str,
    opacity: &str,
    preset_chosen: bool,
    font_family: &str,
) -> bool {
    let (theme_base, theme_mode) = theme_base_and_mode(pal.key);
    if let Some(parent) = cfg.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            app::warn(&format!("Darky: could not create {}.", parent.display()));
            return false;
        }
    }
    if mode == "full" && cfg.is_file() {
        app::backup_once(cfg);
    }
    let existed = cfg.is_file();
    let mut data: Map<String, Value> = if existed {
        // Never treat an unreadable or invalid config as empty and overwrite
        // the user's existing file.
        let raw = match std::fs::read_to_string(cfg) {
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
        ("theme", Value::String(theme_base.to_string())),
        ("mode", Value::String(theme_mode.to_string())),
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
    data.insert("theme".into(), Value::String(theme_base.to_string()));
    data.insert("mode".into(), Value::String(theme_mode.to_string()));
    if mode == "full" && (preset_chosen || !existed) {
        data.insert("preset".into(), Value::String(preset.to_string()));
        data.insert("opacity".into(), serde_json::json!(opacity_val));
    }
    let content = app::json_pretty(&Value::Object(data));
    if !app::write_atomic(cfg, &content) {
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
    sync_darky_conf(conf, pal.key, conf_preset, conf_opacity, &effective_font);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_conf_preserves_formatting_crlf_and_inline_comments() {
        let original = "# keep me\r\n  color_theme   =  blue   # palette\r\npreset=matte\r\nopacity\t0.80\r\nfontfamily   'Fira Code'  # font\r\nunrelated = keep\r\n";
        let updated = sync_darky_conf_text(
            original,
            "purple",
            Some("glass"),
            Some(0.8),
            "JetBrains Mono",
        )
        .expect("should update");
        let expected = "# keep me\r\n  color_theme   =  purple   # palette\r\npreset=glass\r\nopacity\t0.8\r\nfontfamily   JetBrains Mono  # font\r\nunrelated = keep\r\nmode dark\r\n";
        assert_eq!(updated, expected);
    }

    #[test]
    fn sync_conf_is_noop_when_values_already_match() {
        let original = "theme blue\nmode dark\nfont_family mono\n";
        assert!(sync_darky_conf_text(original, "blue", None, None, "mono").is_none());
    }

    #[test]
    fn sync_conf_appends_missing_keys_and_keeps_unrelated_lines() {
        let updated = sync_darky_conf_text(
            "# comment\nfont_family mono",
            "green",
            Some("solid"),
            Some(1.0),
            "mono",
        )
        .expect("should change");
        assert_eq!(
            updated,
            "# comment\nfont_family mono\ntheme green\nmode dark\npreset solid\nopacity 1\n"
        );
        let compact = sync_darky_conf_text("", "green", None, None, "mono").unwrap();
        assert_eq!(compact, "theme green\nmode dark\nfont_family mono\n");
    }

    #[test]
    fn sync_conf_updates_all_matching_active_lines_only() {
        let original = "# theme blue\nTheme = blue # c\ntheme blue\n";
        let updated = sync_darky_conf_text(original, "red", None, None, "mono").unwrap();
        assert_eq!(
            updated,
            "# theme blue\nTheme = red # c\ntheme red\nmode dark\nfont_family mono\n"
        );
    }

    #[test]
    fn light_theme_syncs_explicit_mode_into_json_and_conf() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "darky-legacy-theme-sync-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("config.json");
        let conf = dir.join("darky.conf");
        std::fs::write(
            &cfg,
            r#"{"theme":"blue","mode":"dark","unknownKey":{"keep":true}}"#,
        )
        .unwrap();
        std::fs::write(&conf, "# keep\ntheme blue\nmode dark\nfont_family mono\n").unwrap();

        let pal = palette::get("blue-light").expect("blue-light palette");
        assert!(apply_darky_terminal_config_at(
            &cfg, &conf, "theme", &pal, "matte", "0.88", false, "mono",
        ));

        let presets = darky_render::presets();
        let json = std::fs::read_to_string(&cfg).unwrap();
        assert!(json.contains("\"unknownKey\""));
        let from_json = darky_render::Config::from_json(&json, &presets);
        assert_eq!(from_json.mode, "light");
        assert_eq!(from_json.theme, "blue");

        let conf_text = std::fs::read_to_string(&conf).unwrap();
        assert!(!conf_text.contains("blue-light"));
        assert!(conf_text.contains("theme blue"));
        assert!(conf_text.contains("mode light"));
        let mut from_conf = darky_render::Config::defaults(&presets);
        from_conf.apply_conf(&conf_text, &presets);
        assert_eq!(from_conf.mode, "light");
        assert_eq!(from_conf.theme, "blue");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
