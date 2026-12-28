//! Detect the desktop's light/dark colour-scheme preference.
//!
//! The XDG desktop portal is the primary source; gsettings and KDE's
//! `kdeglobals` are fallbacks for sessions without a portal or `gdbus`.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

/// Parse the portal's `org.freedesktop.appearance color-scheme` reply.
///
/// `1` prefers dark, `2` prefers light and `0` means no preference.
pub fn parse_portal_color_scheme(output: &str) -> Option<bool> {
    let at = output.find("uint32")?;
    let digits: String = output[at + 6..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    match digits.parse::<u32>().ok()? {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

fn portal_prefers_light() -> Option<bool> {
    let output = command_output(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.ReadOne",
            "org.freedesktop.appearance",
            "color-scheme",
        ],
    )?;
    parse_portal_color_scheme(&output)
}

fn gsettings_get(schema: &str, key: &str) -> Option<String> {
    let value = command_output("gsettings", &["get", schema, key])?;
    Some(
        value
            .trim()
            .trim_matches('\'')
            .trim_matches('"')
            .to_ascii_lowercase(),
    )
}

/// A GTK theme containing "dark" means the desktop prefers a dark scheme
/// (so it does *not* prefer light).
pub fn gtk_theme_prefers_light(name: &str) -> bool {
    !name.to_ascii_lowercase().contains("dark")
}

fn gsettings_prefers_light() -> Option<bool> {
    if let Some(scheme) = gsettings_get("org.gnome.desktop.interface", "color-scheme") {
        match scheme.as_str() {
            "prefer-dark" => return Some(false),
            "prefer-light" => return Some(true),
            // "default" defers to the GTK theme below.
            _ => {}
        }
    }
    let gtk = gsettings_get("org.gnome.desktop.interface", "gtk-theme")?;
    Some(gtk_theme_prefers_light(&gtk))
}

/// Read `[Colors:Window] BackgroundNormal` from `kdeglobals` text and decide
/// whether the window background is light.
pub fn parse_kde_background_normal(text: &str) -> Option<bool> {
    let mut in_window = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_window = line == "[Colors:Window]";
            continue;
        }
        if !in_window {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "BackgroundNormal" {
            continue;
        }
        let mut channels = value.split(',').map(|part| part.trim().parse::<f32>().ok());
        let (Some(Some(r)), Some(Some(g)), Some(Some(b))) =
            (channels.next(), channels.next(), channels.next())
        else {
            return None;
        };
        let luma = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
        return Some(luma > 0.5);
    }
    None
}

fn kde_prefers_light() -> Option<bool> {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    let text = std::fs::read_to_string(dir.join("kdeglobals")).ok()?;
    parse_kde_background_normal(&text)
}

/// Whether the current session is a KDE desktop.
fn is_kde_session() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    desktop.contains("kde")
        || desktop.contains("plasma")
        || std::env::var("KDE_FULL_SESSION").is_ok_and(|value| value.eq_ignore_ascii_case("true"))
}

/// Pick the first known preference, consulting KDE's own `kdeglobals`
/// before GTK's gsettings when running on KDE.
fn choose_light_preference(
    is_kde: bool,
    portal: impl FnOnce() -> Option<bool>,
    gsettings: impl FnOnce() -> Option<bool>,
    kde: impl FnOnce() -> Option<bool>,
) -> Option<bool> {
    if let Some(value) = portal() {
        return Some(value);
    }
    if is_kde {
        kde().or_else(gsettings)
    } else {
        gsettings().or_else(kde)
    }
}

/// Whether the desktop currently prefers a light colour scheme.
/// `None` means the preference is unknown; callers fall back to dark.
pub fn detect_system_light() -> Option<bool> {
    choose_light_preference(
        is_kde_session(),
        portal_prefers_light,
        gsettings_prefers_light,
        kde_prefers_light,
    )
}

pub struct SystemAppearance {
    rx: Receiver<Option<bool>>,
    stop: Arc<AtomicBool>,
}

impl Drop for SystemAppearance {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl SystemAppearance {
    pub fn start(poll: Duration) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let _ = std::thread::Builder::new()
            .name("darky-appearance".into())
            .spawn(move || {
                let mut last = detect_system_light();
                loop {
                    // Sleep in short slices so dropping the handle stops the
                    // polling thread even when the appearance never changes.
                    let mut remaining = poll;
                    while !remaining.is_zero() {
                        if thread_stop.load(Ordering::Relaxed) {
                            return;
                        }
                        let chunk = remaining.min(Duration::from_millis(250));
                        std::thread::sleep(chunk);
                        remaining = remaining.saturating_sub(chunk);
                    }
                    if thread_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let current = detect_system_light();
                    if current != last {
                        last = current;
                        if tx.send(current).is_err() {
                            break;
                        }
                    }
                }
            });
        Self { rx, stop }
    }

    /// Drain pending notifications and return the newest preference.
    pub fn poll(&mut self) -> Option<Option<bool>> {
        let mut latest = None;
        while let Ok(value) = self.rx.try_recv() {
            latest = Some(value);
        }
        latest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_portal_color_scheme_values() {
        assert_eq!(parse_portal_color_scheme("(<uint32 1>,)"), Some(false));
        assert_eq!(parse_portal_color_scheme("(<uint32 2>,)\n"), Some(true));
        assert_eq!(parse_portal_color_scheme("(<uint32 0>,)"), None);
        assert_eq!(parse_portal_color_scheme("(<uint32 9>,)"), None);
        assert_eq!(parse_portal_color_scheme("garbage"), None);
    }

    #[test]
    fn parses_kde_window_background() {
        let dark =
            "[General]\nColorScheme=BreezeDark\n[Colors:Window]\nBackgroundNormal=27,27,29\n";
        assert_eq!(parse_kde_background_normal(dark), Some(false));
        let light = "[Colors:Window]\nBackgroundNormal=246,246,246\n";
        assert_eq!(parse_kde_background_normal(light), Some(true));
        let other = "[Colors:Button]\nBackgroundNormal=250,250,250\n";
        assert_eq!(parse_kde_background_normal(other), None);
        assert_eq!(
            parse_kde_background_normal("[Colors:Window]\nForegroundNormal=1,2,3\n"),
            None
        );
    }

    #[test]
    fn kde_preference_wins_over_gsettings_on_kde() {
        assert_eq!(
            choose_light_preference(true, || None, || Some(true), || Some(false)),
            Some(false)
        );
        assert_eq!(
            choose_light_preference(true, || None, || Some(false), || Some(true)),
            Some(true)
        );
        // Non-KDE desktops keep gsettings as the primary fallback.
        assert_eq!(
            choose_light_preference(false, || None, || Some(true), || Some(false)),
            Some(true)
        );
        // The portal remains authoritative everywhere.
        assert_eq!(
            choose_light_preference(true, || Some(true), || Some(false), || Some(false)),
            Some(true)
        );
        // Unknown KDE value still falls back to gsettings.
        assert_eq!(
            choose_light_preference(true, || None, || Some(true), || None),
            Some(true)
        );
    }

    #[test]
    fn portal_short_circuits_fallback_detection() {
        let gsettings_calls = std::cell::Cell::new(0usize);
        let kde_calls = std::cell::Cell::new(0usize);
        let result = choose_light_preference(
            true,
            || Some(true),
            || {
                gsettings_calls.set(gsettings_calls.get() + 1);
                Some(false)
            },
            || {
                kde_calls.set(kde_calls.get() + 1);
                Some(false)
            },
        );
        assert_eq!(result, Some(true));
        assert_eq!(gsettings_calls.get(), 0);
        assert_eq!(kde_calls.get(), 0);
    }

    #[test]
    fn kde_short_circuits_gsettings_fallback() {
        let gsettings_calls = std::cell::Cell::new(0usize);
        let result = choose_light_preference(
            true,
            || None,
            || {
                gsettings_calls.set(gsettings_calls.get() + 1);
                Some(true)
            },
            || Some(false),
        );
        assert_eq!(result, Some(false));
        assert_eq!(gsettings_calls.get(), 0);
    }

    #[test]
    fn appearance_gtk_theme_dark_means_not_light() {
        assert!(!gtk_theme_prefers_light("Adwaita-dark"));
        assert!(gtk_theme_prefers_light("Adwaita"));
        assert!(!gtk_theme_prefers_light("Breeze-Dark"));
    }
}
