//! Hidden `__test` harness used by the shell integration tests.
//!
//! The bash test suite exercises the compiled binary for every check. Most
//! flows have a user-facing command; the helpers below expose the individual
//! building blocks and writers so the tests can assert on each step without
//! driving an interactive install.

use crate::extras;
use crate::font;
use crate::hypr;
use crate::install::{self, InstallOptions};
use crate::kwin;
use crate::palette;
use crate::shell::{self, ShellState};
use crate::state;
use crate::theme;
use crate::uninstall;
use crate::writers;
use std::path::Path;

fn palette_or_blue(key: Option<&str>) -> palette::Palette {
    key.and_then(palette::get)
        .unwrap_or_else(|| palette::get("blue").expect("blue palette"))
}

pub fn dispatch(args: &[String]) -> i32 {
    let Some(cmd) = args.first().map(String::as_str) else {
        return 2;
    };
    let rest = &args[1..];
    match cmd {
        "detect-desktop" => {
            println!("{}", theme::detect_desktop());
            0
        }
        "detect-terminals" => {
            for term in theme::detect_terminals() {
                println!("{term}");
            }
            0
        }
        "gnome-is-light" => {
            if theme::gnome_is_light() {
                0
            } else {
                1
            }
        }
        "xfce-is-light" => {
            if theme::xfce_is_light() {
                0
            } else {
                1
            }
        }
        "system-is-light" => {
            if theme::system_is_light() {
                0
            } else {
                1
            }
        }
        "resolve-theme" => {
            let want = rest.first().map(String::as_str).unwrap_or("auto");
            match theme::resolve_theme_name(want) {
                Some(key) => {
                    println!("{key}");
                    0
                }
                None => 1,
            }
        }
        "write-watcher" => {
            if extras::write_lightdark_watcher() {
                0
            } else {
                1
            }
        }
        "install-autoswitch" => {
            let desktop = rest.first().map(String::as_str).unwrap_or("unknown");
            if extras::install_darky_autoswitch(desktop) {
                0
            } else {
                1
            }
        }
        "install-cli" => {
            let chosen = rest.first().map(String::as_str).unwrap_or("bash");
            if extras::install_darky_cli(chosen) {
                0
            } else {
                1
            }
        }
        "install-zsh" => {
            let chosen = rest.first().map(String::as_str).unwrap_or("bash");
            if extras::install_zsh_plugins(chosen) {
                0
            } else {
                1
            }
        }
        "install-app" => {
            let Some(script_dir) = rest.first() else {
                return 2;
            };
            if install::install_darky_terminal_app(Path::new(script_dir)) {
                0
            } else {
                1
            }
        }
        "remove-terminal-app" => {
            if uninstall::remove_darky_terminal(true) {
                0
            } else {
                1
            }
        }
        "remove-terminal-theme" => {
            if uninstall::remove_terminal_theme_inner(true) {
                0
            } else {
                1
            }
        }
        "remove-kwin-glass" => {
            kwin::remove_kwin_glass();
            0
        }
        "remove-fastfetch-configs" => {
            if uninstall::remove_darky_configs_inner(true) {
                0
            } else {
                1
            }
        }
        "restore-extras" => {
            if state::restore_extras() {
                0
            } else {
                1
            }
        }
        "setup-fish" => {
            let path = rest.first().map(Path::new);
            if writers::setup_fish(path) {
                0
            } else {
                1
            }
        }
        "set-banner" => {
            let Some(path) = rest.first().map(Path::new) else {
                return 2;
            };
            let on = rest.get(1).map(String::as_str) != Some("off");
            if writers::set_fastfetch_startup(path, on) {
                0
            } else {
                1
            }
        }
        "banner-status" => {
            let Some(path) = rest.first().map(Path::new) else {
                return 2;
            };
            if writers::fastfetch_startup_enabled(path) {
                println!("on");
                0
            } else {
                println!("off");
                1
            }
        }
        "remove-migrated-config" => {
            if shell::remove_migrated_config() {
                0
            } else {
                1
            }
        }
        "strip-shell-lines" => {
            let Some(path) = rest.first() else {
                return 2;
            };
            if shell::strip_darky_shell_lines(Path::new(path)) {
                0
            } else {
                1
            }
        }
        "apply-shell-default" => {
            let chosen = rest.first().map(String::as_str).unwrap_or("bash");
            let mut st = ShellState {
                chosen_shell: chosen.to_string(),
                shell_rc: shell::shell_rc_path(chosen),
                prev_shell_name: chosen.to_string(),
                ..ShellState::default()
            };
            if shell::apply_shell_default(&mut st) {
                0
            } else {
                1
            }
        }
        "guard-zoxide" => {
            let Some(path) = rest.first() else {
                return 2;
            };
            shell::guard_stale_zoxide_init(Path::new(path));
            0
        }
        "save-terminal-state" => {
            if state::save_terminal_state(rest) {
                0
            } else {
                1
            }
        }
        "restore-theme-only" => {
            if state::restore_theme_only() {
                0
            } else {
                1
            }
        }
        "restore-terminal-setup" => {
            if uninstall::restore_terminal_setup() {
                0
            } else {
                1
            }
        }
        "relaunch-terminal" => {
            let term = rest.first().map(String::as_str).unwrap_or("");
            if state::relaunch_terminal(term) {
                0
            } else {
                1
            }
        }
        "remove-hypr" => {
            hypr::remove_hyprland_config();
            0
        }
        "theme-writer" => {
            let Some(name) = rest.first().map(String::as_str) else {
                return 2;
            };
            let theme_key = rest.get(1).map(String::as_str);
            let opacity = rest.get(2).map(String::as_str).unwrap_or("0.88");
            let pal = palette_or_blue(theme_key);
            let writer: Option<fn(&palette::Palette, &str)> = match name {
                "konsole" => Some(writers::theme_konsole),
                "alacritty" => Some(writers::theme_alacritty),
                "wezterm" => Some(writers::theme_wezterm),
                "ghostty" => Some(writers::theme_ghostty),
                "foot" => Some(writers::theme_foot),
                "blackbox" => Some(writers::theme_blackbox),
                "tilix" => Some(writers::theme_tilix),
                "gnome-terminal" | "gnome_terminal" => Some(writers::theme_gnome_terminal),
                "xfce4-terminal" | "xfce4_terminal" => Some(writers::theme_xfce_terminal),
                "terminator" => Some(writers::theme_terminator),
                "xterm" => Some(writers::theme_xterm),
                _ => None,
            };
            match writer {
                Some(w) => {
                    w(&pal, opacity);
                    0
                }
                None => 2,
            }
        }
        "apply-kwin-glass" => {
            kwin::apply_kwin_glass(rest);
            0
        }
        "apply-hypr" => {
            let font = font::detect_font_family();
            hypr::apply_hyprland_config(rest, &font);
            0
        }
        "resolve-preset" => {
            let Some(raw) = rest.first().map(String::as_str) else {
                return 2;
            };
            match theme::resolve_terminal_preset(raw) {
                Some(p) => {
                    println!("{p}");
                    0
                }
                None => 1,
            }
        }
        "preset-name" => {
            let p = rest.first().map(String::as_str).unwrap_or("");
            println!("{}", theme::terminal_preset_name(p));
            0
        }
        "preset-opacity" => {
            let p = rest.first().map(String::as_str).unwrap_or("");
            println!("{}", theme::terminal_preset_opacity(p));
            0
        }
        "preset-percent" => {
            let p = rest.first().map(String::as_str).unwrap_or("");
            println!("{}", theme::terminal_preset_percent(p));
            0
        }
        "parse-preset" => {
            let Some(value) = rest.first() else {
                return 2;
            };
            let args = vec!["--terminal-preset".to_string(), value.clone()];
            match install::parse_args(&args) {
                Ok(opts) => {
                    println!(
                        "{} {} {}",
                        opts.preset,
                        opts.opacity,
                        if opts.preset_chosen { 1 } else { 0 }
                    );
                    0
                }
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            }
        }
        "choose-preset" => {
            let mut opts = InstallOptions::default();
            install::choose_terminal_preset(&mut opts);
            println!("PRESET={} OPACITY={}", opts.preset, opts.opacity);
            0
        }
        "choose-theme" => {
            let mut opts = match install::parse_args(rest) {
                Ok(opts) => opts,
                Err(e) => {
                    eprintln!("{e}");
                    return 2;
                }
            };
            install::choose_theme(&mut opts);
            println!("THEME={}", install::palette_for(&opts).key);
            0
        }
        "apply-config" => {
            if rest.len() < 4 {
                return 2;
            }
            let pal = palette_or_blue(Some(rest[0].as_str()));
            let preset = rest[1].as_str();
            let opacity = rest[2].as_str();
            let chosen = rest[3] == "1";
            let font = font::detect_font_family();
            if theme::apply_darky_terminal_config("full", &pal, preset, opacity, chosen, &font) {
                0
            } else {
                1
            }
        }
        other => {
            eprintln!("darky-legacy: unknown test command '{other}'");
            2
        }
    }
}
