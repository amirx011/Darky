//! Terminal state backup and restore, ported from `darky-state.sh`.

use crate::app;
use crate::theme;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn state_dir() -> PathBuf {
    app::state_dir()
}

/// A bare file name with no path separators or traversal components.
fn is_plain_file_name(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
        && !value.contains('\0')
}

/// Whether `candidate` is an absolute path that stays inside `home`.
fn safe_under_home(home: &Path, candidate: &Path) -> bool {
    candidate.is_absolute()
        && candidate.starts_with(home)
        && !candidate
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
}

fn rm_quote(s: &str) -> String {
    s.trim().trim_matches(['\'', '"']).trim().to_string()
}

pub fn detect_current_terminal() -> String {
    let known = |t: &str| {
        matches!(
            t,
            "konsole"
                | "kitty"
                | "alacritty"
                | "wezterm"
                | "foot"
                | "ghostty"
                | "xterm"
                | "terminator"
                | "tilix"
                | "gnome-terminal"
                | "xfce4-terminal"
                | "urxvt"
                | "st"
        ) || t.starts_with("blackbox")
    };
    if let Some(ppid) = app::parent_pid() {
        let t = app::capture_trim("ps", &["-o", "comm=", "-p", &ppid.to_string()]);
        let t = t.trim().to_string();
        if !t.is_empty() && known(&t) {
            return if t.starts_with("blackbox") {
                "blackbox".into()
            } else {
                t
            };
        }
    }
    if let Some(term) = app::env_nonempty("TERMINAL") {
        let first = term.split_whitespace().next().unwrap_or("");
        let t = Path::new(first)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if !t.is_empty() && known(&t) {
            return if t.starts_with("blackbox") {
                "blackbox".into()
            } else {
                t
            };
        }
    }
    if app::cmd_exists("konsole") && app::env_nonempty("KDE_FULL_SESSION").is_some() {
        return "konsole".into();
    }
    for t in [
        "konsole",
        "kitty",
        "alacritty",
        "wezterm",
        "foot",
        "ghostty",
        "blackbox-terminal",
        "tilix",
        "gnome-terminal",
        "xfce4-terminal",
        "terminator",
        "xterm",
        "urxvt",
        "st",
    ] {
        if app::cmd_exists(t) {
            return if t == "blackbox-terminal" {
                "blackbox".into()
            } else {
                t.into()
            };
        }
    }
    String::new()
}

pub fn save_terminal_state(terminals: &[String]) -> bool {
    let dir = state_dir();
    let state = dir.join("terminal-state");
    if fs::create_dir_all(&dir).is_err() {
        app::warn(&format!(
            "Could not create {} — terminal state not saved.",
            dir.display()
        ));
        return false;
    }
    if state.is_file() {
        app::info(&format!(
            "Terminal state already saved ({}) — keeping the original.",
            state.display()
        ));
        let cur = detect_current_terminal();
        if !cur.is_empty() {
            if let Ok(text) = fs::read_to_string(&state) {
                if text.lines().any(|l| l == "CURRENT_TERMINAL=") {
                    let updated: Vec<String> = text
                        .lines()
                        .map(|l| {
                            if l.starts_with("CURRENT_TERMINAL=") {
                                format!("CURRENT_TERMINAL={cur}")
                            } else {
                                l.to_string()
                            }
                        })
                        .collect();
                    let _ = app::write_lines(&state, &updated);
                }
            }
        }
        return true;
    }
    let current = detect_current_terminal();
    let home = app::home();
    let konsolerc = home.join(".config/konsolerc");
    let mut konsole_default = String::new();
    if app::cmd_exists("kwriteconfig6") || app::cmd_exists("kreadconfig6") {
        konsole_default = app::capture_trim(
            "kreadconfig6",
            &[
                "--file",
                &konsolerc.to_string_lossy(),
                "--group",
                "Desktop Entry",
                "--key",
                "DefaultProfile",
            ],
        );
    } else if app::cmd_exists("kreadconfig5") {
        konsole_default = app::capture_trim(
            "kreadconfig5",
            &[
                "--file",
                &konsolerc.to_string_lossy(),
                "--group",
                "Desktop Entry",
                "--key",
                "DefaultProfile",
            ],
        );
    }
    if konsole_default.is_empty() && konsolerc.is_file() {
        for line in app::lines_of(&konsolerc) {
            if let Some(v) = line.strip_prefix("DefaultProfile=") {
                konsole_default = v.to_string();
                break;
            }
        }
    }
    let ml4w = home.join(".config/ml4w/settings/terminal.sh");
    let now = app::capture_trim("date", &["+%Y-%m-%d %H:%M:%S"]);
    let lines = vec![
        "# Darky — terminal state saved before theming".to_string(),
        "# Format: KEY=value, one per line. Read by uninstall.".to_string(),
        format!("SAVED_AT={now}"),
        format!("CURRENT_TERMINAL={current}"),
        format!("KONSOLE_DEFAULT_PROFILE={konsole_default}"),
        format!("ML4W_TERMINAL={}", ml4w.display()),
        format!(
            "ML4W_TERMINAL_EXISTS={}",
            if ml4w.is_file() { "yes" } else { "no" }
        ),
        format!("TERMINALS={}", terminals.join(" ")),
    ];
    if !app::write_lines(&state, &lines) {
        app::warn(&format!("Could not write {}.", state.display()));
        return false;
    }
    for f in [
        home.join(".config/konsolerc"),
        home.join(".config/kitty/kitty.conf"),
        home.join(".config/alacritty/alacritty.toml"),
        home.join(".config/wezterm/wezterm.lua"),
        home.join(".config/foot/foot.ini"),
        home.join(".Xresources"),
        ml4w.clone(),
    ] {
        if !f.is_file() {
            continue;
        }
        if let Some(name) = f.file_name() {
            let dest = dir.join(format!("{}.darky-orig", name.to_string_lossy()));
            let _ = fs::copy(&f, dest);
        }
    }
    let term_config = home.join(".config/terminator/config");
    if term_config.is_file() {
        let _ = fs::copy(&term_config, dir.join("terminator-config.darky-orig"));
    }
    save_theme_snapshot();
    app::success(&format!(
        "Terminal state saved: {} → {}",
        if current.is_empty() {
            "unknown terminal"
        } else {
            &current
        },
        state.display()
    ));
    true
}

pub fn save_theme_snapshot() -> bool {
    let themes = state_dir().join("terminal-themes");
    if fs::create_dir_all(&themes).is_err() {
        return false;
    }
    let marker = themes.join("themes");
    if marker.is_file() {
        app::info("Colour themes already saved — keeping the original.");
        return true;
    }
    let home = app::home();
    let mut konsole_scheme = String::new();
    let kprofile = state_get("KONSOLE_DEFAULT_PROFILE");
    if is_plain_file_name(&kprofile) {
        let kfile = home.join(".local/share/konsole").join(&kprofile);
        if kfile.is_file() {
            for line in app::lines_of(&kfile) {
                if let Some(v) = line.strip_prefix("ColorScheme=") {
                    konsole_scheme = v.trim().to_string();
                    break;
                }
            }
            if is_plain_file_name(&konsole_scheme) {
                for cs in [
                    home.join(format!(".local/share/konsole/{konsole_scheme}.colorscheme")),
                    home.join(format!(
                        ".local/share/color-schemes/{konsole_scheme}.colorscheme"
                    )),
                ] {
                    if cs.is_file() {
                        let _ = fs::copy(&cs, themes.join(cs.file_name().unwrap()));
                        break;
                    }
                }
            }
        }
    }
    let mut kitty_theme = String::new();
    let kitty = home.join(".config/kitty/kitty.conf");
    if kitty.is_file() {
        for line in app::lines_of(&kitty) {
            let t = line.trim_start();
            if t.starts_with("include ") || t.starts_with("include\t") {
                kitty_theme = t.split_whitespace().nth(1).unwrap_or("").to_string();
                break;
            }
        }
    }
    let alacritty = home.join(".config/alacritty/alacritty.toml");
    let alacritty_theme = if alacritty.is_file() && app::file_contains(&alacritty, "[colors]") {
        "custom"
    } else {
        ""
    };
    let foot = home.join(".config/foot/foot.ini");
    let foot_theme = if foot.is_file() && app::file_contains(&foot, "[colors]") {
        "custom"
    } else {
        ""
    };
    let xres = home.join(".Xresources");
    let xterm_theme = if xres.is_file() {
        let mut found = "";
        for line in app::lines_of(&xres) {
            if let Some(rest) = line.strip_prefix('*') {
                let rest = rest.trim_start_matches('.');
                if (rest.starts_with("foreground:")
                    || rest.starts_with("background:")
                    || rest.starts_with("color"))
                    && (rest
                        .split(':')
                        .next()
                        .map(|k| {
                            k.starts_with("color") && k[5..].chars().all(|c| c.is_ascii_digit())
                        })
                        .unwrap_or(false)
                        || rest.starts_with("foreground:")
                        || rest.starts_with("background:"))
                {
                    found = "custom";
                    break;
                }
            }
        }
        found
    } else {
        ""
    };
    let now = app::capture_trim("date", &["+%Y-%m-%d %H:%M:%S"]);
    let lines = vec![
        "# Darky — colour themes used BEFORE theming".to_string(),
        format!("SAVED_AT={now}"),
        format!("KONSOLE_SCHEME={konsole_scheme}"),
        format!("KITTY_THEME={kitty_theme}"),
        format!("ALACRITTY_THEME={alacritty_theme}"),
        format!("FOOT_THEME={foot_theme}"),
        format!("XTERM_THEME={xterm_theme}"),
    ];
    if !app::write_lines(&marker, &lines) {
        return false;
    }
    app::success(&format!("Colour themes saved → {}", marker.display()));
    true
}

pub fn theme_get(key: &str) -> String {
    let marker = state_dir().join("terminal-themes/themes");
    app::parse_key_value_file(&marker, key).unwrap_or_default()
}

pub fn state_get(key: &str) -> String {
    app::parse_key_value_file(&state_dir().join("terminal-state"), key).unwrap_or_default()
}

pub fn extra_get(key: &str) -> Option<String> {
    app::parse_key_value_file(&state_dir().join("terminal-extras"), key)
}

pub fn extra_save(key: &str, value: &str) -> bool {
    let dir = state_dir();
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let file = dir.join("terminal-extras");
    if app::parse_key_value_file(&file, key).is_some() {
        return true;
    }
    let value = value.replace('\n', " ");
    app::append_line(&file, &format!("{key}={value}"))
}

fn set_default_profile_kwrite(saved: &str) -> bool {
    if !is_plain_file_name(saved) {
        return false;
    }
    let home = app::home();
    let rc = home.join(".config/konsolerc");
    for kw in ["kwriteconfig6", "kwriteconfig5"] {
        if app::cmd_exists(kw) {
            return app::run_quiet(
                kw,
                &[
                    "--file",
                    &rc.to_string_lossy(),
                    "--group",
                    "Desktop Entry",
                    "--key",
                    "DefaultProfile",
                    saved,
                ],
            );
        }
    }
    let mut lines = app::lines_of(&rc);
    for line in &mut lines {
        if line.starts_with("DefaultProfile=") {
            *line = format!("DefaultProfile={saved}");
        }
    }
    app::write_lines(&rc, &lines)
}

fn set_default_profile_remove() {
    let rc = app::home().join(".config/konsolerc");
    let lines: Vec<String> = app::lines_of(&rc)
        .into_iter()
        .filter(|l| l != "DefaultProfile=Darky.profile")
        .collect();
    app::write_lines(&rc, &lines);
}

/// Strip Darky's colour-theme integration from terminal config files while
/// preserving every unrelated user setting. Used by colour-only restore so it
/// never overwrites a whole config with a pre-install snapshot.
fn remove_darky_theme_integration(home: &Path) -> bool {
    fn remove_lines_where(path: &Path, pred: impl Fn(&str) -> bool) -> bool {
        if !path.is_file() {
            return false;
        }
        let lines = app::lines_of(path);
        let kept: Vec<String> = lines.iter().filter(|line| !pred(line)).cloned().collect();
        if kept.len() == lines.len() {
            return false;
        }
        app::write_lines(path, &kept)
    }

    let mut did = false;

    // Kitty: drop only the Darky include line.
    let kitty_cfg = home.join(".config/kitty/kitty.conf");
    if remove_lines_where(&kitty_cfg, |line| {
        let trimmed = line.trim();
        trimmed.starts_with("include")
            && trimmed
                .split_whitespace()
                .nth(1)
                .is_some_and(|arg| arg == "darky.conf" || arg.ends_with("/darky.conf"))
    }) {
        did = true;
    }
    let kitty_theme = home.join(".config/kitty/darky.conf");
    if kitty_theme.is_file() && fs::remove_file(&kitty_theme).is_ok() {
        did = true;
    }

    // Alacritty: remove only the Darky import entry, keeping user imports.
    let alac_cfg = home.join(".config/alacritty/alacritty.toml");
    if alac_cfg.is_file() {
        let lines = app::lines_of(&alac_cfg);
        let mut kept = Vec::with_capacity(lines.len());
        let mut changed = false;
        for line in lines {
            if crate::uninstall::is_darky_toml_import_line(&line) {
                changed = true;
                continue;
            }
            let transformed = crate::uninstall::strip_darky_toml_entries(&line);
            let line_changed = transformed != line;
            if line_changed && crate::uninstall::is_empty_import_line(&transformed) {
                changed = true;
                continue;
            }
            if line_changed {
                changed = true;
            }
            kept.push(transformed);
        }
        if changed {
            let meaningful = kept.iter().any(|line| {
                let trimmed = line.trim();
                !trimmed.is_empty() && trimmed != "[general]"
            });
            if meaningful {
                if app::write_lines(&alac_cfg, &kept) {
                    did = true;
                }
            } else if fs::remove_file(&alac_cfg).is_ok() {
                did = true;
            }
        }
    }
    let alac_theme = home.join(".config/alacritty/darky.toml");
    if alac_theme.is_file() && fs::remove_file(&alac_theme).is_ok() {
        did = true;
    }

    // Foot: drop only the Darky include line.
    let foot_cfg = home.join(".config/foot/foot.ini");
    if remove_lines_where(&foot_cfg, |line| line.contains("darky.ini")) {
        did = true;
    }
    let foot_theme = home.join(".config/foot/darky.ini");
    if foot_theme.is_file() && fs::remove_file(&foot_theme).is_ok() {
        did = true;
    }

    // WezTerm: drop the hook line and generated theme files.
    let wez_cfg = home.join(".config/wezterm/wezterm.lua");
    if remove_lines_where(&wez_cfg, |line| {
        line.contains("darky-hook.lua") || line.contains("require('darky')")
    }) {
        did = true;
    }
    for file in [
        home.join(".config/wezterm/darky.lua"),
        home.join(".config/wezterm/darky-hook.lua"),
    ] {
        if file.is_file() && fs::remove_file(&file).is_ok() {
            did = true;
        }
    }
    if wez_cfg.is_file() {
        let meaningful = app::lines_of(&wez_cfg).iter().any(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty()
                && !trimmed.starts_with("--")
                && !crate::uninstall::is_wezterm_stub(trimmed)
        });
        if !meaningful && fs::remove_file(&wez_cfg).is_ok() {
            did = true;
        }
    }

    // Ghostty: drop only the Darky include lines.
    for cfg in [
        home.join(".config/ghostty/config"),
        home.join(".config/ghostty/config.ghostty"),
    ] {
        if remove_lines_where(&cfg, |line| line.contains("darky.conf")) {
            did = true;
        }
    }
    let ghostty_theme = home.join(".config/ghostty/darky.conf");
    if ghostty_theme.is_file() && fs::remove_file(&ghostty_theme).is_ok() {
        did = true;
    }

    // Xterm/urxvt/st: remove the Darky block, keeping unrelated resources.
    if crate::uninstall::remove_darky_xresources_block(&home.join(".Xresources")) {
        did = true;
    }

    did
}

pub fn restore_theme_only() -> bool {
    let themes = state_dir().join("terminal-themes");
    if !themes.join("themes").is_file() {
        app::warn("No saved colour themes found — nothing to restore.");
        return false;
    }
    let home = app::home();
    let mut did = false;
    if let Ok(rd) = fs::read_dir(&themes) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) == Some("colorscheme") {
                let dest = home
                    .join(".local/share/konsole")
                    .join(p.file_name().unwrap());
                if app::copy_file(&p, &dest) {
                    did = true;
                } else {
                    app::warn(&format!(
                        "Could not restore {}.",
                        p.file_name().unwrap().to_string_lossy()
                    ));
                }
            }
        }
    }
    let saved_profile = state_get("KONSOLE_DEFAULT_PROFILE");
    let rc = home.join(".config/konsolerc");
    if rc.is_file() && app::file_contains(&rc, "DefaultProfile=Darky.profile") {
        if !saved_profile.is_empty() {
            if set_default_profile_kwrite(&saved_profile) {
                did = true;
            }
        } else {
            set_default_profile_remove();
            did = true;
        }
    }
    // Colour-only restore strips Darky's theme integration from each config
    // instead of restoring whole-file snapshots, so user edits made after
    // installing Darky are never discarded.
    if remove_darky_theme_integration(&home) {
        did = true;
    }
    if restore_extras() {
        did = true;
    }
    if did {
        app::success("Colour themes restored (rest of the config kept).");
        true
    } else {
        app::warn("Could not restore any colour theme.");
        false
    }
}

fn xfconf_get(channel: &str, prop: &str) -> Option<String> {
    app::run_capture("xfconf-query", &["-c", channel, "-p", prop])
        .map(|s| s.trim_end_matches('\n').to_string())
}

fn xfconf_set(channel: &str, prop: &str, val: &str) -> bool {
    app::run_quiet("xfconf-query", &["-c", channel, "-p", prop, "-s", val])
}

fn gsettings_prefix(flavor: &str) -> Vec<String> {
    if flavor == "flatpak" && app::cmd_exists("flatpak") {
        vec![
            "run".into(),
            "--command=gsettings".into(),
            "com.raggesilver.BlackBox".into(),
        ]
    } else {
        Vec::new()
    }
}

fn run_cmd(program: &str, args: &[String], quiet: bool) -> bool {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null());
    if quiet {
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
        cmd.status().map(|s| s.success()).unwrap_or(false)
    } else {
        cmd.status().map(|s| s.success()).unwrap_or(false)
    }
}

pub fn restore_extras() -> bool {
    let mut did = false;
    let home = app::home();
    // BlackBox
    let flavor = extra_get("BLACKBOX_FLAVOR").unwrap_or_default();
    if !flavor.is_empty() && app::cmd_exists("gsettings") {
        let prefix = gsettings_prefix(&flavor);
        let mut call = |key: &str, extra_key: &str| {
            if let Some(prev) = extra_get(extra_key) {
                if prev.is_empty() {
                    return;
                }
                let mut args = prefix.clone();
                args.extend([
                    "set".into(),
                    "com.raggesilver.BlackBox".into(),
                    key.into(),
                    prev,
                ]);
                if run_cmd("gsettings", &args, true) {
                    did = true;
                }
            }
        };
        call("theme-dark", "BLACKBOX_PREV_DARK");
        call("theme-light", "BLACKBOX_PREV_LIGHT");
        call("opacity", "BLACKBOX_PREV_OPACITY");
    }
    // Tilix
    let uuid = extra_get("TILIX_PROFILE").unwrap_or_default();
    if !uuid.is_empty() && app::cmd_exists("gsettings") {
        let schemas = app::output_str("gsettings", &["list-schemas"]);
        if schemas.lines().any(|l| l == "com.gexperts.Tilix.Profile") {
            let path = format!("com.gexperts.Tilix.Profile:/com/gexperts/Tilix/profiles/{uuid}/");
            for (key, ek) in [
                ("foreground-color", "TILIX_PREV_FG"),
                ("background-color", "TILIX_PREV_BG"),
                ("palette", "TILIX_PREV_PALETTE"),
                ("use-theme-colors", "TILIX_PREV_USE_THEME"),
                ("background-transparency-percent", "TILIX_PREV_TRANSPARENCY"),
            ] {
                if let Some(prev) = extra_get(ek) {
                    if !prev.is_empty() && app::run_quiet("gsettings", &["set", &path, key, &prev])
                    {
                        did = true;
                    }
                }
            }
        }
    }
    // GNOME Terminal
    if let Some(prev) = extra_get("GNOME_TERMINAL_PREV_DEFAULT") {
        if !prev.is_empty()
            && app::cmd_exists("dconf")
            && app::run_quiet(
                "dconf",
                &[
                    "write",
                    "/org/gnome/terminal/legacy/profiles:/default",
                    &prev,
                ],
            )
        {
            did = true;
        }
    }
    // Terminator snapshot wins over created marker
    let term_orig = state_dir().join("terminator-config.darky-orig");
    if term_orig.is_file() {
        let _ = fs::create_dir_all(home.join(".config/terminator"));
        if app::copy_file(&term_orig, &home.join(".config/terminator/config")) {
            did = true;
        }
    } else if extra_get("TERMINATOR_CREATED").as_deref() == Some("yes")
        && fs::remove_file(home.join(".config/terminator/config")).is_ok()
    {
        did = true;
    }
    // XFCE4
    if app::cmd_exists("xfconf-query")
        && app::run_quiet("xfconf-query", &["-c", "xfce4-terminal", "-l"])
    {
        for (prop, ek) in [
            ("color-foreground", "XFCE_PREV_color_foreground"),
            ("color-background", "XFCE_PREV_color_background"),
            ("color-cursor", "XFCE_PREV_color_cursor"),
        ] {
            if let Some(val) = extra_get(ek) {
                if !val.is_empty() && xfconf_set("xfce4-terminal", &format!("/{prop}"), &val) {
                    did = true;
                }
            }
        }
        if let Some(val) = extra_get("XFCE_PREV_color_palette") {
            if !val.is_empty() {
                if extra_get("XFCE_PALETTE_TYPE").as_deref() == Some("array") {
                    let _ = app::run_quiet(
                        "xfconf-query",
                        &["-c", "xfce4-terminal", "-p", "/color-palette", "-r"],
                    );
                    let mut args: Vec<String> = vec![
                        "-c".into(),
                        "xfce4-terminal".into(),
                        "-p".into(),
                        "/color-palette".into(),
                    ];
                    for c in val.split(';') {
                        if !c.is_empty() {
                            args.extend(["-t".into(), "string".into(), "-s".into(), c.into()]);
                        }
                    }
                    if args.len() > 4 && run_cmd("xfconf-query", &args, true) {
                        did = true;
                    }
                } else if app::run_quiet(
                    "xfconf-query",
                    &[
                        "-c",
                        "xfce4-terminal",
                        "-p",
                        "/color-palette",
                        "-t",
                        "string",
                        "-s",
                        &val,
                    ],
                ) {
                    did = true;
                }
            }
        }
        for (prop, ek, ty) in [
            ("/background-mode", "XFCE_PREV_background_mode", "string"),
            (
                "/background-darkness",
                "XFCE_PREV_background_darkness",
                "double",
            ),
        ] {
            if let Some(val) = extra_get(ek) {
                if val == "__DARKY_UNSET__" {
                    if app::run_quiet("xfconf-query", &["-c", "xfce4-terminal", "-p", prop, "-r"]) {
                        did = true;
                    }
                } else if !val.is_empty() {
                    if xfconf_get("xfce4-terminal", prop).is_some() {
                        if xfconf_set("xfce4-terminal", prop, &val) {
                            did = true;
                        }
                    } else if app::run_quiet(
                        "xfconf-query",
                        &[
                            "-c",
                            "xfce4-terminal",
                            "-p",
                            prop,
                            "-n",
                            "-t",
                            ty,
                            "-s",
                            &val,
                        ],
                    ) {
                        did = true;
                    }
                }
            }
        }
    }
    if did {
        app::success("BlackBox/Tilix/GNOME/XFCE/Terminator settings restored.");
        true
    } else {
        false
    }
}

pub fn restore_terminal_state() -> bool {
    let home = app::home();
    let mut restored = false;
    for (name, target) in [
        ("konsolerc", home.join(".config/konsolerc")),
        ("kitty.conf", home.join(".config/kitty/kitty.conf")),
        (
            "alacritty.toml",
            home.join(".config/alacritty/alacritty.toml"),
        ),
        ("wezterm.lua", home.join(".config/wezterm/wezterm.lua")),
        ("foot.ini", home.join(".config/foot/foot.ini")),
        (".Xresources", home.join(".Xresources")),
    ] {
        let orig = state_dir().join(format!("{name}.darky-orig"));
        if orig.is_file() {
            if app::copy_file(&orig, &target) {
                restored = true;
            } else {
                app::warn(&format!("Could not restore {}.", target.display()));
            }
        }
    }
    if restored {
        app::success("Terminal config files restored from backup.");
    }
    restore_extras();
    let profile = state_get("KONSOLE_DEFAULT_PROFILE");
    let konsolerc = home.join(".config/konsolerc");
    if konsolerc.is_file() {
        if !profile.is_empty() {
            if set_default_profile_kwrite(&profile) {
                app::success(&format!("Konsole default profile restored: {profile}"));
            }
        } else {
            set_default_profile_remove();
        }
    }
    let recorded_ml4w = state_get("ML4W_TERMINAL");
    let default_ml4w = home.join(".config/ml4w/settings/terminal.sh");
    let target = if recorded_ml4w.is_empty() {
        default_ml4w
    } else {
        let candidate = PathBuf::from(&recorded_ml4w);
        if safe_under_home(&home, &candidate) {
            candidate
        } else {
            app::warn(&format!(
                "Ignoring recorded ml4w terminal path outside home: {recorded_ml4w}"
            ));
            default_ml4w
        }
    };
    let orig = state_dir().join("terminal.sh.darky-orig");
    if orig.is_file() && app::copy_file(&orig, &target) {
        app::chmod_exec(&target);
        app::success("ml4w terminal launcher restored.");
    }
    let term = state_get("CURRENT_TERMINAL");
    if term.is_empty() {
        app::info("No previous terminal recorded — nothing to relaunch.");
        return true;
    }
    let cmd = if term == "blackbox" {
        "blackbox-terminal".to_string()
    } else {
        term.clone()
    };
    if !app::cmd_exists(&cmd) && !(term == "blackbox" && app::cmd_exists("flatpak")) {
        app::warn(&format!(
            "'{term}' is no longer installed. Open your terminal manually."
        ));
        return true;
    }
    if app::env_nonempty("DISPLAY").is_none() && app::env_nonempty("WAYLAND_DISPLAY").is_none() {
        app::info("No graphical session detected — open your terminal manually.");
        return true;
    }
    app::info(&format!("Reopening your previous terminal ({term})..."));
    let known = [
        "konsole",
        "kitty",
        "alacritty",
        "wezterm",
        "foot",
        "ghostty",
        "blackbox",
        "tilix",
        "gnome-terminal",
        "xfce4-terminal",
        "terminator",
        "xterm",
        "urxvt",
        "st",
    ];
    if !known.contains(&term.as_str()) {
        app::warn(&format!("Don't know how to relaunch '{term}'."));
        return true;
    }
    let mut command = if term == "blackbox" {
        if app::cmd_exists("blackbox-terminal") {
            Command::new("blackbox-terminal")
        } else {
            let mut c = Command::new("flatpak");
            c.args(["run", "com.raggesilver.BlackBox"]);
            c
        }
    } else {
        Command::new(&term)
    };
    let _ = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    app::success(&format!("Previous terminal reopened: {term}"));
    true
}

/// Convenience for tests/helpers.
pub fn log_detect() -> String {
    let _ = theme::current_theme();
    rm_quote("")
}
