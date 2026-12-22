//! KWin (KDE Plasma) glass helpers, ported from the legacy shell installer.
//!
//! KWin's Blur effect is what turns terminal transparency into the frosted
//! glass look. This module enables it and adds fixed-id opacity rules for
//! terminals that have no native alpha option. The rule ids are stable so
//! re-runs update the same groups and uninstall can remove exactly them
//! without touching the user's own window rules.

use crate::app;
use crate::state;
use std::fs;
use std::path::{Path, PathBuf};

/// Extra-state key that remembers the blur setting from before Darky ran.
pub const KWIN_BLUR_PREV: &str = "KWIN_BLUR_PREV";
/// Sentinel stored when the blur key did not exist at all before Darky.
pub const KWIN_UNSET_SENTINEL: &str = "__DARKY_UNSET__";

/// Matches Konsole's `.colorscheme` `Opacity=0.88`.
const GLASS_OPACITY_PERCENT: &str = "88";
const GLASS_INACTIVE_PERCENT: &str = "90";

/// Fixed ids from `DARKY_KWIN_GLASS_RULES`; uninstall removes exactly these.
const DARKY_RULE_IDS: [&str; 4] = [
    "9cc4209d-5d83-49c7-ae6e-85aed8132fb4",
    "a29bfe55-2f89-4cfa-a803-6a7557ff0a20",
    "f6ff8154-690a-4d09-9298-f28ec90f0f33",
    "4cab248e-09ba-4a4c-a1b0-4bc16e23e110",
];

/// `<terminal>;<rule id>;<wmclassmatch>;<wmclass>` from the shell table.
const GLASS_RULES: [(&str, &str, &str, &str); 4] = [
    (
        "gnome-terminal",
        "9cc4209d-5d83-49c7-ae6e-85aed8132fb4",
        "3",
        "gnome-terminal|org\\.gnome\\.Terminal",
    ),
    (
        "xterm",
        "a29bfe55-2f89-4cfa-a803-6a7557ff0a20",
        "2",
        "xterm",
    ),
    (
        "urxvt",
        "f6ff8154-690a-4d09-9298-f28ec90f0f33",
        "2",
        "urxvt",
    ),
    ("st", "4cab248e-09ba-4a4c-a1b0-4bc16e23e110", "2", "st"),
];

/// The shell writes straight to `$HOME/.config`, not `$XDG_CONFIG_HOME`.
fn config_dir() -> PathBuf {
    app::home().join(".config")
}

fn detect_kwriteconfig() -> Option<&'static str> {
    if app::cmd_exists("kwriteconfig6") {
        Some("kwriteconfig6")
    } else if app::cmd_exists("kwriteconfig5") {
        Some("kwriteconfig5")
    } else {
        None
    }
}

fn detect_kreadconfig() -> Option<&'static str> {
    if app::cmd_exists("kreadconfig6") {
        Some("kreadconfig6")
    } else if app::cmd_exists("kreadconfig5") {
        Some("kreadconfig5")
    } else {
        None
    }
}

fn kwrite_set(kwrite: &str, file: &Path, group: &str, key: &str, value: &str) -> bool {
    let file = file.to_string_lossy().into_owned();
    app::run_status(
        kwrite,
        &["--file", &file, "--group", group, "--key", key, value],
    )
}

fn kwrite_delete(kwrite: &str, file: &Path, group: &str, key: &str) -> bool {
    let file = file.to_string_lossy().into_owned();
    app::run_status(
        kwrite,
        &["--file", &file, "--group", group, "--key", key, "--delete"],
    )
}

/// Read one key from a KConfig file, like the shell's `kwin_cfg_get`.
/// A missing key or unreadable file yields an empty string.
fn kwin_cfg_get(file: &Path, group: &str, key: &str) -> String {
    if let Some(kread) = detect_kreadconfig() {
        let file = file.to_string_lossy().into_owned();
        return app::capture_trim(kread, &["--file", &file, "--group", group, "--key", key]);
    }

    // awk fallback used when kreadconfig5/6 is unavailable.
    if !file.is_file() {
        return String::new();
    }
    let prefix = format!("{key}=");
    let mut current = String::new();
    for line in app::lines_of(file) {
        if let Some(rest) = line.strip_prefix('[') {
            current = rest.strip_suffix(']').unwrap_or(rest).to_string();
            continue;
        }
        if current != group {
            continue;
        }
        let line = line.trim_start_matches([' ', '\t']);
        if let Some(value) = line.strip_prefix(&prefix) {
            return value.to_string();
        }
    }
    String::new()
}

/// Delete only Darky's fixed KWin rule groups and their `Order=` entries.
fn strip_glass_rules(file: &Path) {
    if !file.is_file() {
        return;
    }

    let mut out = Vec::new();
    let mut skip = false;
    for line in app::lines_of(file) {
        if let Some(rest) = line.strip_prefix('[') {
            let group = rest.strip_suffix(']').unwrap_or(rest);
            skip = DARKY_RULE_IDS.contains(&group);
        }
        if skip {
            continue;
        }
        if let Some(ids) = line.strip_prefix("Order=") {
            let kept: Vec<&str> = ids
                .split(',')
                .filter(|id| !id.is_empty() && !DARKY_RULE_IDS.contains(id))
                .collect();
            if kept.is_empty() {
                continue;
            }
            out.push(format!("Order={}", kept.join(",")));
            continue;
        }
        out.push(line);
    }

    app::write_lines(file, &out);
}

fn reconfigure_kwin() {
    for bus in ["qdbus6", "qdbus"] {
        if app::cmd_exists(bus) {
            if app::run_status(bus, &["org.kde.KWin", "/KWin", "reconfigure"]) {
                app::success("KWin reconfigured (glass changes applied live).");
            }
            return;
        }
    }
    app::warn("qdbus not found. Glass changes will apply after next login.");
}

fn apply_kwin_glass_inner(terminals: &[String]) -> bool {
    let Some(kwrite) = detect_kwriteconfig() else {
        app::warn("KWin config tool not found. Skipping desktop glass setup.");
        return false;
    };

    let config = config_dir();
    let rc = config.join("kwinrc");
    let rules = config.join("kwinrulesrc");
    let _ = fs::create_dir_all(&config);

    // Remember whether blur was already on, so uninstall can put the exact
    // previous setting back (a missing key stays missing).
    let prev = kwin_cfg_get(&rc, "Plugins", "blurEnabled");
    state::extra_save(
        KWIN_BLUR_PREV,
        if prev.is_empty() {
            KWIN_UNSET_SENTINEL
        } else {
            prev.as_str()
        },
    );

    if prev != "true" {
        if kwrite_set(kwrite, &rc, "Plugins", "blurEnabled", "true") {
            app::success("KWin: blur effect enabled for glass transparency.");
        } else {
            app::warn("KWin: could not enable the blur effect.");
        }
    }

    strip_glass_rules(&rules);

    let mut wrote = false;
    for &(term, uuid, match_kind, pattern) in GLASS_RULES.iter() {
        if !terminals.iter().any(|t| t == term) {
            continue;
        }
        if !kwrite_set(
            kwrite,
            &rules,
            uuid,
            "Description",
            &format!("Darky Glass: {term}"),
        ) {
            continue;
        }
        kwrite_set(kwrite, &rules, uuid, "wmclass", pattern);
        kwrite_set(kwrite, &rules, uuid, "wmclassmatch", match_kind);
        kwrite_set(kwrite, &rules, uuid, "wmclasscomplete", "true");
        kwrite_set(kwrite, &rules, uuid, "types", "1");
        kwrite_set(kwrite, &rules, uuid, "opacityactive", GLASS_OPACITY_PERCENT);
        kwrite_set(kwrite, &rules, uuid, "opacityactiverule", "2");
        kwrite_set(
            kwrite,
            &rules,
            uuid,
            "opacityinactive",
            GLASS_INACTIVE_PERCENT,
        );
        kwrite_set(kwrite, &rules, uuid, "opacityinactiverule", "2");
        wrote = true;
    }
    if wrote {
        app::success("KWin: glass opacity rules added for terminals without native transparency.");
    }

    reconfigure_kwin();
    true
}

/// Add KWin's blur effect and fixed-id glass opacity rules for `terminals`.
pub fn apply_kwin_glass(terminals: &[String]) {
    apply_kwin_glass_inner(terminals);
}

/// Desktop-aware glass entry point.
///
/// KDE Plasma uses KWin blur plus window rules; Hyprland configures blur in
/// its own file; other desktops keep their compositor's glass settings.
pub fn apply_desktop_glass(desktop: &str, terminals: &[String]) -> bool {
    if desktop == "kde" {
        return apply_kwin_glass_inner(terminals);
    }
    if desktop == "hyprland" {
        app::info(
            "Hyprland detected — blur and opacity are configured in the Hyprland config step.",
        );
    } else {
        app::info(&format!(
            "Glass on {desktop}: keeping your desktop compositor's blur/opacity; terminal transparency is still applied."
        ));
    }
    false
}

/// Restore the previous blur setting and remove Darky's KWin rule groups.
pub fn remove_kwin_glass() {
    let Some(kwc) = detect_kwriteconfig() else {
        return;
    };

    let config = config_dir();
    let rc = config.join("kwinrc");
    let rules = config.join("kwinrulesrc");

    let prev = state::extra_get(KWIN_BLUR_PREV).unwrap_or_default();
    if prev == KWIN_UNSET_SENTINEL {
        kwrite_delete(kwc, &rc, "Plugins", "blurEnabled");
        app::success("KWin: blur effect restored (previous default kept).");
    } else if !prev.is_empty() {
        kwrite_set(kwc, &rc, "Plugins", "blurEnabled", &prev);
        app::success(&format!(
            "KWin: blur effect restored to previous setting ({prev})."
        ));
    }

    if rules.is_file()
        && DARKY_RULE_IDS
            .iter()
            .any(|id| app::file_contains(&rules, id))
    {
        strip_glass_rules(&rules);
        app::success("KWin: Darky glass opacity rules removed.");
    }
}
