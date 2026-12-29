//! Legacy Darky installer and retheme flow.

use crate::app;
use crate::distro;
use crate::extras;
use crate::font;
use crate::hypr;
use crate::kwin;
use crate::palette::{self, Palette};
use crate::shell::{self, ShellState};
use crate::theme;
use crate::writers;
use std::io::{self, IsTerminal, Read, Write};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct InstallOptions {
    pub retheme: bool,
    pub theme_key: Option<String>,
    pub theme_chosen: bool,
    pub preset: String,
    pub opacity: String,
    pub preset_chosen: bool,
    pub banner_enabled: bool,
    pub banner_chosen: bool,
    pub help: bool,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            retheme: false,
            theme_key: None,
            theme_chosen: false,
            preset: "matte".into(),
            opacity: "0.88".into(),
            preset_chosen: false,
            banner_enabled: false,
            banner_chosen: false,
            help: false,
        }
    }
}

pub fn palette_for(opts: &InstallOptions) -> Palette {
    opts.theme_key
        .as_deref()
        .and_then(palette::get)
        .unwrap_or_else(|| palette::get("blue").expect("blue palette"))
}

pub fn usage() {
    println!(
        r#"Darky legacy theme installer

Usage: darky-legacy install [options]

Options:
  --theme <name>   Terminal colour theme. Dark: blue (default), orange, purple,
                   green, teal, rose. Light: add -light to any family
                   (blue-light, orange-light, purple-light, green-light,
                   teal-light, rose-light). Also: light, dark (variant of the
                   current theme) and auto (follow the desktop's light/dark mode).
  --preset <name>
                   Darky surface preset: matte (88%, default), glass
                   (80%) or solid (100%). Written to
                   ~/.config/darky/config.json.
  --terminal-preset <name>
                   Alias of --preset.
  --startup-banner, --banner
                   Add the Fastfetch startup banner
                   (config-startup.jsonc) to the new shell's rc file.
  --no-startup-banner, --no-banner
                   Do not add the Fastfetch startup banner (default when
                   non-interactive). Interactive installs ask first.
  --retheme        Re-apply the theme only, without installing or asking
                   anything. This is what the `darky-theme` command runs.
  -h, --help       Show this help and exit

Interactive installs always prompt for the colour family, surface preset and
whether to enable the Fastfetch startup banner, using any passed flags as the
default answers. Non-interactive installs skip the prompts and use the flags.

Examples:
  darky-legacy install
  darky-legacy install --theme teal --preset glass --startup-banner
  darky-theme theme teal
  darky-theme banner on
"#
    );
}

fn parse_preset_arg(opts: &mut InstallOptions, raw: &str) -> Result<(), String> {
    let Some(preset) = theme::resolve_terminal_preset(raw) else {
        return Err(format!(
            "Unknown terminal preset '{raw}'. Use: matte, glass or solid."
        ));
    };
    opts.preset = preset.to_string();
    opts.opacity = theme::terminal_preset_opacity(preset).to_string();
    opts.preset_chosen = true;
    Ok(())
}

fn parse_theme_arg(opts: &mut InstallOptions, raw: &str) -> Result<(), String> {
    let Some(key) = theme::resolve_theme_name(raw) else {
        return Err(format!(
            "Unknown theme '{raw}'. Use: blue, orange, purple, green, teal, rose (or a -light variant)."
        ));
    };
    opts.theme_key = Some(key);
    opts.theme_chosen = true;
    Ok(())
}

pub fn parse_args(args: &[String]) -> Result<InstallOptions, String> {
    let mut opts = InstallOptions::default();
    if let Some(env_theme) = app::env_nonempty("DARKY_THEME") {
        if let Some(key) = palette::get(&env_theme).map(|p| p.key.to_string()) {
            opts.theme_key = Some(key);
            opts.theme_chosen = true;
        } else {
            app::warn(&format!("Unknown DARKY_THEME '{env_theme}' — ignoring it."));
        }
    }
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--retheme" => opts.retheme = true,
            "--startup-banner" | "--banner" => {
                opts.banner_enabled = true;
                opts.banner_chosen = true;
            }
            "--no-startup-banner" | "--no-banner" => {
                opts.banner_enabled = false;
                opts.banner_chosen = true;
            }
            "-h" | "--help" => opts.help = true,
            "--theme" => {
                i += 1;
                if i >= args.len() {
                    return Err(
                        "--theme needs a value: blue, orange, purple, green, teal, rose (or a -light variant)."
                            .into(),
                    );
                }
                parse_theme_arg(&mut opts, &args[i])?;
            }
            "--preset" | "--terminal-preset" => {
                i += 1;
                if i >= args.len() {
                    return Err("--terminal-preset needs a value: matte, glass or solid.".into());
                }
                parse_preset_arg(&mut opts, &args[i])?;
            }
            _ if arg.starts_with("--theme=") => {
                parse_theme_arg(&mut opts, &arg["--theme=".len()..])?;
            }
            _ if arg.starts_with("--preset=") || arg.starts_with("--terminal-preset=") => {
                let raw = arg.split_once('=').map(|(_, v)| v).unwrap_or("");
                parse_preset_arg(&mut opts, raw)?;
            }
            _ => {
                return Err(format!(
                "Unknown option: {arg}. Run 'darky-installer --help' to see the supported flags."
            ))
            }
        }
        i += 1;
    }
    Ok(opts)
}

/// Ask which colour to install; non-interactive keeps the flag/default.
/// Interactive installs always show the picker, with any `--theme` value
/// offered as the default so the user can still choose another family.
pub fn choose_theme(opts: &mut InstallOptions) -> bool {
    let mut pal = palette_for(opts);
    if !io::stdin().is_terminal() {
        if opts.theme_chosen {
            app::info(&format!("Theme: {}", pal.name));
        } else {
            app::info(&format!(
                "Non-interactive run — using {} (pass --theme to change).",
                pal.name
            ));
        }
        return true;
    }
    let default_key = pal.key.to_string();
    println!();
    println!("{}━━━ Terminal colour theme ━━━{}", app::BOLD, app::RESET);
    println!();
    println!("  1) Darky Blue    pastel blue");
    println!("  2) Darky Orange  Papirus deep orange");
    println!("  3) Darky Purple  Dracula purple");
    println!("  4) Darky Green   pastel green");
    println!("  5) Darky Teal    deep teal");
    println!("  6) Darky Rose    soft rose");
    println!();
    println!("  Light variants: add -light (e.g. blue-light, teal-light, rose-light).");
    println!();
    loop {
        print!(
            "{}Pick a theme [1-6 / name, Enter = {}]:{} ",
            app::BOLD,
            default_key,
            app::RESET
        );
        let _ = io::stdout().flush();
        let mut ans = String::new();
        let _ = io::stdin().read_line(&mut ans);
        let ans = ans.trim().to_ascii_lowercase();
        let key = match ans.as_str() {
            "" => default_key.clone(),
            "1" | "blue" | "b" => "blue".to_string(),
            "2" | "orange" | "o" => "orange".to_string(),
            "3" | "purple" | "p" => "purple".to_string(),
            "4" | "green" | "g" => "green".to_string(),
            "5" | "teal" | "t" => "teal".to_string(),
            "6" | "rose" | "r" => "rose".to_string(),
            other if palette::THEMES.contains(&other) => other.to_string(),
            _ => {
                println!(
                    "Please enter 1-6, or blue / orange / purple / green / teal / rose (or a -light variant)."
                );
                continue;
            }
        };
        pal = palette::get(&key).unwrap();
        opts.theme_key = Some(key);
        opts.theme_chosen = true;
        break;
    }
    app::success(&format!("Theme selected: {}", pal.name));
    true
}

/// Ask which Darky look to apply; non-interactive uses the flag/default.
/// Interactive installs always ask, defaulting to any `--preset` value.
pub fn choose_terminal_preset(opts: &mut InstallOptions) -> bool {
    if !io::stdin().is_terminal() {
        opts.opacity = theme::terminal_preset_opacity(&opts.preset).to_string();
        if opts.preset_chosen {
            app::info(&format!(
                "Darky look: {} ({}%).",
                theme::terminal_preset_name(&opts.preset),
                theme::terminal_preset_percent(&opts.preset)
            ));
        } else {
            app::info(&format!(
                "Non-interactive run — Darky look: {}.",
                theme::terminal_preset_name(&opts.preset)
            ));
        }
        return true;
    }
    let default_preset = opts.preset.clone();
    println!();
    println!("{}━━━ Darky look ━━━{}", app::BOLD, app::RESET);
    println!();
    println!("  1) Matte glass  88% opaque — subtle transparency");
    println!("  2) Glass        80% opaque — more see-through");
    println!("  3) Solid        100% opaque — no transparency");
    println!();
    loop {
        print!(
            "{}Pick a look [1-3 / matte / glass / solid, Enter = {}]:{} ",
            app::BOLD,
            default_preset,
            app::RESET
        );
        let _ = io::stdout().flush();
        let mut ans = String::new();
        let _ = io::stdin().read_line(&mut ans);
        let ans = ans.trim().to_ascii_lowercase();
        opts.preset = match ans.as_str() {
            "" => default_preset.clone(),
            "1" | "matte" | "m" => "matte".into(),
            "2" | "glass" | "clear" | "g" => "glass".into(),
            "3" | "solid" | "opaque" | "s" => "solid".into(),
            _ => {
                println!("Please enter 1-3, or matte / glass / solid.");
                continue;
            }
        };
        break;
    }
    opts.preset_chosen = true;
    opts.opacity = theme::terminal_preset_opacity(&opts.preset).to_string();
    app::success(&format!(
        "Darky look: {}",
        theme::terminal_preset_name(&opts.preset)
    ));
    true
}

/// Ask whether to enable the opt-in Fastfetch startup banner.
/// Non-interactive installs keep it off unless a flag asked for it.
pub fn choose_banner(opts: &mut InstallOptions) -> bool {
    if opts.banner_chosen {
        if opts.banner_enabled {
            app::info("Fastfetch startup banner: enabled.");
        } else {
            app::info("Fastfetch startup banner: disabled.");
        }
        return true;
    }
    if !io::stdin().is_terminal() {
        opts.banner_enabled = false;
        app::info(
            "Non-interactive run — Fastfetch startup banner disabled (pass --startup-banner to enable).",
        );
        return true;
    }
    println!();
    opts.banner_enabled = app::ask("  Enable the Fastfetch startup banner in new shells?");
    opts.banner_chosen = true;
    if opts.banner_enabled {
        app::success("Fastfetch startup banner enabled.");
    } else {
        app::info("Fastfetch startup banner disabled.");
    }
    true
}

fn detect_kwrite() -> Option<&'static str> {
    if app::cmd_exists("kwriteconfig6") {
        Some("kwriteconfig6")
    } else if app::cmd_exists("kwriteconfig5") {
        Some("kwriteconfig5")
    } else {
        None
    }
}

pub fn install_rounded_corners(desktop: &str) -> bool {
    println!();
    println!("{}━━━ Step 2: Rounded Corners ━━━{}", app::BOLD, app::RESET);
    if desktop == "hyprland" {
        app::info("Hyprland detected: rounding is built in (decoration.rounding = 10).");
        app::info("It will be written to ~/.config/hypr/darky.conf at the end.");
        return true;
    }
    if desktop != "kde" {
        app::info(&format!(
            "Rounded corners on {desktop} are managed by your desktop/compositor — no extra config needed."
        ));
        return true;
    }
    if !app::ask("  Enable rounded window corners?") {
        app::warn("Skipped rounded corners.");
        return true;
    }
    let Some(kwrite) = detect_kwrite() else {
        app::warn("kwriteconfig not found. Skipping KWin config.");
        return true;
    };
    let _ = app::run_quiet(
        kwrite,
        &[
            "--file",
            "kwinrc",
            "--group",
            "Effect-Breeze",
            "--key",
            "RoundedCorners",
            "true",
        ],
    );
    let _ = app::run_quiet(
        kwrite,
        &[
            "--file",
            "breezerc",
            "--group",
            "Windeco Exception 0",
            "--key",
            "OutlineIntensity",
            "OutlineOff",
        ],
    );
    app::success("Rounded corners enabled (Breeze built-in).");
    if app::cmd_exists("qdbus6") {
        if app::run_quiet("qdbus6", &["org.kde.KWin", "/KWin", "reconfigure"]) {
            app::success("KWin reconfigured (changes applied live).");
        }
    } else if app::cmd_exists("qdbus") {
        if app::run_quiet("qdbus", &["org.kde.KWin", "/KWin", "reconfigure"]) {
            app::success("KWin reconfigured (changes applied live).");
        }
    } else {
        app::warn("qdbus not found. Changes will apply after next login.");
    }
    true
}

pub fn install_darky_terminal_app(script_dir: &Path) -> bool {
    println!();
    println!("{}━━━ Step 7b: Darky app ━━━{}", app::BOLD, app::RESET);
    let app_installer = script_dir.join("../scripts/install.sh");
    let app_bin = app::home().join(".local/bin/darky");
    let built = script_dir.join("../target/release/darky");

    if !app_installer.is_file() {
        app::info("scripts/install.sh not found — skipping Darky app.");
        return true;
    }
    if is_executable(&built) {
        app::info("Installing the built Darky binary...");
        if app::run_status("bash", &[&app_installer.to_string_lossy(), "--no-build"]) {
            app::success(&format!("Darky installed to {}.", app_bin.display()));
        } else {
            app::warn("Could not install the built Darky binary.");
        }
        return true;
    }
    if is_executable(&app_bin) {
        app::info(&format!(
            "Darky is already installed at {}.",
            app_bin.display()
        ));
        app::info(&format!(
            "Rebuild/update later with: bash {}",
            app_installer.display()
        ));
        return true;
    }
    if !io::stdin().is_terminal() {
        app::info("Darky app is not built yet — skipping.");
        app::info(&format!(
            "Build it later with: bash {}",
            app_installer.display()
        ));
        return true;
    }
    let mut missing = Vec::new();
    for tool in ["cargo", "pkg-config"] {
        if !app::cmd_exists(tool) {
            missing.push(tool.to_string());
        }
    }
    if app::cmd_exists("pkg-config") {
        for pkg in [
            "wayland-client",
            "xkbcommon",
            "x11",
            "fontconfig",
            "freetype2",
        ] {
            if !app::run_quiet("pkg-config", &["--exists", pkg]) {
                missing.push(pkg.to_string());
            }
        }
    }
    if !missing.is_empty() {
        app::warn(&format!(
            "Darky build tools/libraries are missing: {}",
            missing.join(" ")
        ));
        app::info("Install the native Linux build dependencies (see scripts/install.sh --help).");
        app::info(&format!(
            "Then build it with: bash {}",
            app_installer.display()
        ));
        return true;
    }
    if app::ask("  Build and install the Darky app now? (first build can take a few minutes)") {
        if app::run_status("bash", &[&app_installer.to_string_lossy()]) {
            app::success(&format!("Darky installed to {}.", app_bin.display()));
        } else {
            app::warn(&format!(
                "Darky build failed — you can retry later with: bash {}",
                app_installer.display()
            ));
        }
    } else {
        app::warn(&format!(
            "Skipped the Darky app build (run later: bash {}).",
            app_installer.display()
        ));
    }
    true
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| {
            m.is_file() && std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0
        })
        .unwrap_or(false)
}

/// Apply a palette to everything currently present, without installing
/// packages or touching shell config. What `darky-theme theme <name>` runs.
pub fn retheme_palette(pal: &Palette) -> i32 {
    let desktop = theme::detect_desktop();
    let font_family = font::detect_font_family();
    let terminals = theme::detect_terminals();
    let dt_cfg = theme::darky_terminal_config_path();
    let dt_present = dt_cfg.is_file();
    // Keep the user's current surface preset/opacity instead of resetting it.
    let (preset, opacity) = std::fs::read_to_string(&dt_cfg)
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .map(|value| {
            let preset = value
                .get("preset")
                .and_then(|v| v.as_str())
                .and_then(theme::resolve_terminal_preset)
                .unwrap_or("matte");
            let fallback = theme::terminal_preset_opacity(preset);
            let opacity = value
                .get("opacity")
                .and_then(|v| v.as_f64())
                .map(|v| format!("{v:.2}"))
                .unwrap_or_else(|| fallback.to_string());
            (preset, opacity)
        })
        .unwrap_or(("matte", "0.88".to_string()));
    if terminals.is_empty() && !dt_present {
        app::warn("No supported terminal found — nothing to re-theme.");
        return 0;
    }
    app::info(&format!("Switching to {}...", pal.name));
    if !terminals.is_empty() {
        writers::run_terminal_writers(&terminals, pal, &opacity);
    }
    run_step("desktop glass", || {
        kwin::apply_desktop_glass(&desktop, &terminals);
        true
    });
    if desktop == "hyprland" {
        run_step("hyprland config", || {
            hypr::apply_hyprland_config(&terminals, &font_family);
            true
        });
    }
    if terminals.iter().any(|t| t == "konsole") {
        run_step("konsole profile", || shell::apply_konsole_profile(pal));
    }
    if app::home().join(".config/fastfetch/config.jsonc").is_file() {
        run_step("fastfetch theme", || extras::apply_fastfetch_theme(pal));
    }
    run_step("starship palette", || extras::apply_starship_palette(pal));
    if dt_present {
        run_step("darky terminal config", || {
            theme::apply_darky_terminal_config("theme", pal, preset, &opacity, false, &font_family)
        });
    }
    if !theme::write_current_theme(pal.key) {
        app::warn("Could not record the active theme.");
    }
    app::success(&format!("Theme switched to {}.", pal.name));
    app::info("Open a new terminal tab to see it — open windows keep their old colours.");
    0
}

/// Resolve a user theme name and retheme. Used by the Rust `darky-theme` CLI.
pub fn retheme_with(name: &str) -> i32 {
    let Some(key) = theme::resolve_theme_name(name) else {
        eprintln!("darky-theme: unknown theme '{name}'");
        eprintln!("Run 'darky-theme list' to see the available themes.");
        return 2;
    };
    let pal = palette::get(&key).expect("resolved palette");
    retheme_palette(&pal)
}

pub fn retheme_main(opts: &InstallOptions) -> i32 {
    retheme_palette(&palette_for(opts))
}

fn run_step(name: &str, f: impl FnOnce() -> bool) {
    if !f() {
        app::warn(&format!(
            "Step '{name}' did not finish cleanly — continuing with the rest."
        ));
    }
}

pub fn install_main(args: &[String]) -> i32 {
    let opts = match parse_args(args) {
        Ok(o) => o,
        Err(e) => {
            app::error_exit(&e);
        }
    };
    if opts.help {
        usage();
        return 0;
    }
    if opts.retheme {
        return retheme_main(&opts);
    }
    install_full(opts)
}

pub fn install_full(mut opts: InstallOptions) -> i32 {
    println!();
    println!(
        "{}╔════════════════════════════════╗{}",
        app::CYAN,
        app::RESET
    );
    println!(
        "{}║        Darky Installer         ║{}",
        app::CYAN,
        app::RESET
    );
    println!(
        "{}╚════════════════════════════════╝{}",
        app::CYAN,
        app::RESET
    );
    println!();

    let manager = match distro::detect_distro() {
        Ok(m) => m,
        Err(e) => {
            app::error_exit(&e);
        }
    };
    let desktop = theme::detect_desktop().to_string();
    distro::check_git();
    if !app::repo_root().join("legacy").is_dir() && !distro::clone_repo() {
        return 1;
    }

    choose_theme(&mut opts);
    choose_terminal_preset(&mut opts);
    choose_banner(&mut opts);
    let pal = palette_for(&opts);
    let script_dir = app::assets_dir();

    let mut shell_state = ShellState::default();
    run_step("shell", || shell::install_shell(&mut shell_state, &manager));
    run_step("font", || font::install_fonts(&manager));
    let font_family = font::detect_font_family();
    run_step("rounded corners", || install_rounded_corners(&desktop));
    let terminals = theme::detect_terminals();
    let mut themed = false;
    run_step("terminal theme", || {
        themed = writers::install_terminal_theme(&terminals, &pal, &opts.opacity);
        true
    });
    run_step("darky app config", || {
        theme::apply_darky_terminal_config(
            "full",
            &pal,
            &opts.preset,
            &opts.opacity,
            opts.preset_chosen,
            &font_family,
        )
    });
    run_step("desktop glass", || {
        kwin::apply_desktop_glass(&desktop, &terminals);
        true
    });
    run_step("fastfetch", || {
        extras::install_fastfetch(&manager, &pal, &shell_state.chosen_shell)
    });
    run_step("starship", || {
        extras::install_starship(
            &manager,
            &pal,
            shell_state.shell_rc.as_deref(),
            &shell_state.chosen_shell,
        )
    });
    run_step("zsh plugins", || {
        extras::install_zsh_plugins(&shell_state.chosen_shell)
    });
    run_step("darky-theme command", || {
        extras::install_darky_cli(&shell_state.chosen_shell)
    });
    run_step("darky app", || install_darky_terminal_app(&script_dir));
    run_step("light/dark sync", || {
        extras::install_darky_autoswitch(&desktop)
    });
    shell::cleanup();
    run_step("hyprland config", || {
        hypr::apply_hyprland_config(&terminals, &font_family);
        true
    });
    run_step("shell default", || {
        shell::apply_shell_default(&mut shell_state)
    });
    run_step("shell rc", || shell::apply_shell_rc(&mut shell_state));
    run_step("startup banner", || {
        let rc = shell_state
            .shell_rc
            .clone()
            .or_else(|| shell::shell_rc_path(&shell_state.chosen_shell))
            .unwrap_or_else(|| app::home().join(".bashrc"));
        if opts.banner_enabled {
            let cfg = app::home().join(".config/fastfetch/config-startup.jsonc");
            if !cfg.is_file() {
                app::warn("Fastfetch startup config is missing — skipping the startup banner.");
                return true;
            }
            if writers::set_fastfetch_startup(&rc, true) {
                app::success(&format!(
                    "Fastfetch startup banner added to {}.",
                    rc.display()
                ));
            } else {
                app::warn(&format!(
                    "Could not add the Fastfetch startup banner to {}.",
                    rc.display()
                ));
            }
        } else if writers::strip_fastfetch_startup(&rc) {
            app::success(&format!(
                "Removed old Fastfetch startup banner from {}.",
                rc.display()
            ));
        }
        true
    });

    println!();
    println!(
        "{}✔ Installation complete!{}  ({} theme)",
        app::GREEN,
        app::RESET,
        pal.name
    );
    println!();

    let has_display =
        app::env_nonempty("DISPLAY").is_some() || app::env_nonempty("WAYLAND_DISPLAY").is_some();
    if themed && io::stdin().is_terminal() && has_display {
        app::info(&format!(
            "Relaunching terminal with {} in 3 seconds...",
            pal.name
        ));
        std::thread::sleep(std::time::Duration::from_secs(3));
        run_step("terminal relaunch", || {
            shell::relaunch_terminal(&shell_state);
            true
        });
    } else {
        app::info(&format!(
            "Open a new terminal to see the {} theme.",
            pal.name
        ));
    }
    distro::print_nixos_hint();
    0
}

/// Helper for the CLI: read all stdin as a single line (used by tests/prompts).
pub fn read_line_from_stdin() -> String {
    let stdin = io::stdin();
    read_line_from(stdin.lock())
}

/// Read bytes up to a newline and decode them as UTF-8. Decoding only after
/// the full line is buffered prevents multi-byte characters (Persian, emoji)
/// from being split into individual Latin-1 code points.
fn read_line_from<R: Read>(mut reader: R) -> String {
    let mut bytes = Vec::new();
    let mut buf = [0u8; 1];
    while let Ok(n) = reader.read(&mut buf) {
        if n == 0 || buf[0] == b'\n' {
            break;
        }
        bytes.push(buf[0]);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stdin_line_preserves_utf8_persian_and_emoji() {
        let line = read_line_from("سلام 🦀\nignored".as_bytes());
        assert_eq!(line, "سلام 🦀");
    }

    #[test]
    fn default_install_leaves_theme_to_the_picker() {
        let opts = parse_args(&[]).unwrap();
        assert!(opts.theme_key.is_none());
        assert!(!opts.theme_chosen);
        assert_eq!(palette_for(&opts).key, "blue");
    }

    #[test]
    fn explicit_theme_flag_selects_only_that_theme() {
        let opts = parse_args(&["--theme".into(), "teal".into()]).unwrap();
        assert!(opts.theme_chosen);
        assert_eq!(opts.theme_key.as_deref(), Some("teal"));
        assert_eq!(palette_for(&opts).name, "Darky Teal");
    }

    #[test]
    fn startup_banner_is_opt_in() {
        let opts = parse_args(&[]).unwrap();
        assert!(!opts.banner_enabled);
        assert!(!opts.banner_chosen);

        let on = parse_args(&["--startup-banner".into()]).unwrap();
        assert!(on.banner_enabled && on.banner_chosen);

        let off = parse_args(&["--no-banner".into()]).unwrap();
        assert!(!off.banner_enabled && off.banner_chosen);
    }
}
