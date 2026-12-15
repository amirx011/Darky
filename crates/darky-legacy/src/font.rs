//! JetBrains Mono / Nerd Font installation, ported from `legacy/install.sh`.

use crate::app;
use crate::distro;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn has_ttf(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|rd| {
            rd.flatten().any(|entry| {
                entry.path().is_file()
                    && entry
                        .path()
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("ttf"))
                        .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

pub fn jetbrains_installed() -> bool {
    if app::cmd_exists("fc-list") {
        let text = app::output_str("fc-list", &[]);
        let lower = text.to_ascii_lowercase();
        let compact = lower.replace(' ', "");
        if compact.contains("jetbrainsmono") {
            return true;
        }
    }
    let dir = app::home().join(".local/share/fonts/JetBrainsMono");
    dir.is_dir() && has_ttf(&dir)
}

/// Icon-patched variant (nerd-fonts). Its family name is
/// "JetBrainsMono Nerd Font" — no space between JetBrains and Mono.
pub fn nerd_font_installed() -> bool {
    let dir = app::home().join(".local/share/fonts/JetBrainsMonoNerdFont");
    if dir.is_dir() && has_ttf(&dir) {
        return true;
    }
    if !app::cmd_exists("fc-list") {
        return false;
    }
    let text = app::output_str("fc-list", &[":", "family"]).to_ascii_lowercase();
    let compact = text.replace(' ', "");
    compact.contains("jetbrainsmono") && text.contains("nerd font")
}

pub fn detect_font_family() -> String {
    if nerd_font_installed() {
        "JetBrainsMono Nerd Font".to_string()
    } else {
        "JetBrains Mono".to_string()
    }
}

pub fn ensure_download_tools(manager: &str) {
    let mut missing: Vec<&str> = Vec::new();
    if !app::cmd_exists("curl") {
        missing.push("curl");
    }
    if !app::cmd_exists("unzip") {
        missing.push("unzip");
    }
    if missing.is_empty() {
        return;
    }
    if manager == "nix" {
        app::info(&format!(
            "Missing tools: {} (NixOS: add them to configuration.nix)",
            missing.join(" ")
        ));
    } else {
        app::info(&format!(
            "Installing required tools: {}",
            missing.join(" ")
        ));
    }
    for tool in missing {
        if !distro::install_pkg_silent(manager, tool) {
            app::warn(&format!("Could not install {tool}."));
        }
    }
}

fn quiet_fetch(url: &str, dest: &Path, extra_timeout: bool) -> bool {
    let mut cmd = Command::new("curl");
    cmd.arg("-fsSL");
    if extra_timeout {
        cmd.args(["--connect-timeout", "20"]);
    }
    cmd.arg(url).arg("-o").arg(dest);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn install_nerd_font(manager: &str) {
    println!();
    println!("{}━━━ Step 1b: Prompt icons (Nerd Font) ━━━{}", app::BOLD, app::RESET);

    if nerd_font_installed() {
        app::success("JetBrainsMono Nerd Font is installed — prompt icons enabled.");
        return;
    }

    if !app::ask("  Install JetBrainsMono Nerd Font for prompt icons?") {
        app::info("Keeping the plain JetBrains Mono font (no prompt icons).");
        return;
    }

    ensure_download_tools(manager);
    if !app::cmd_exists("curl") || !app::cmd_exists("unzip") {
        app::warn("curl/unzip unavailable — skipping the icon font.");
        return;
    }

    let home = app::home();
    let zip = home.join(".cache/darky/JetBrainsMonoNerdFont.zip");
    if let Some(parent) = zip.parent() {
        let _ = fs::create_dir_all(parent);
    }
    app::info("Downloading JetBrainsMono Nerd Font...");
    if !quiet_fetch(
        "https://github.com/ryanoasis/nerd-fonts/releases/latest/download/JetBrainsMono.zip",
        &zip,
        true,
    ) {
        app::warn("Could not download the Nerd Font — prompt stays text-only.");
        let _ = fs::remove_file(&zip);
        return;
    }

    let tmp = std::env::temp_dir().join(format!(
        "darky-nerdfont-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = fs::remove_dir_all(&tmp);
    if app::run_quiet(
        "unzip",
        &[
            "-oq",
            &zip.to_string_lossy(),
            "-d",
            &tmp.to_string_lossy(),
        ],
    ) {
        let dest = home.join(".local/share/fonts/JetBrainsMonoNerdFont");
        let _ = fs::create_dir_all(&dest);
        if let Ok(rd) = fs::read_dir(&tmp) {
            for entry in rd.flatten() {
                let path = entry.path();
                if path.is_file()
                    && path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("ttf"))
                        .unwrap_or(false)
                {
                    if let Some(name) = path.file_name() {
                        let _ = fs::copy(&path, dest.join(name));
                    }
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_file(&zip);
    if app::cmd_exists("fc-cache") {
        let fonts = home.join(".local/share/fonts");
        let _ = app::run_quiet("fc-cache", &["-f", &fonts.to_string_lossy()]);
    }
    if nerd_font_installed() {
        app::success("JetBrainsMono Nerd Font installed — prompt icons enabled.");
    } else {
        app::warn("The Nerd Font did not register with fontconfig — keeping text symbols.");
    }
}

pub fn install_font_from_zip(manager: &str) -> bool {
    ensure_download_tools(manager);
    if !app::cmd_exists("curl") || !app::cmd_exists("unzip") {
        app::warn("curl/unzip unavailable. Install JetBrains Mono manually.");
        return false;
    }

    app::info("Installing JetBrains Mono via direct download...");
    let zip = PathBuf::from("/tmp/JetBrainsMono.zip");
    let tmp = PathBuf::from("/tmp/JetBrainsMono");
    if !quiet_fetch(
        "https://download.jetbrains.com/fonts/JetBrainsMono-2.304.zip",
        &zip,
        false,
    ) {
        app::warn("Download failed. Skipping JetBrains Mono.");
        return false;
    }

    let _ = fs::remove_dir_all(&tmp);
    if !app::run_quiet(
        "unzip",
        &["-oq", &zip.to_string_lossy(), "-d", &tmp.to_string_lossy()],
    ) {
        app::warn("Could not extract the font archive. Skipping JetBrains Mono.");
        let _ = fs::remove_dir_all(&tmp);
        let _ = fs::remove_file(&zip);
        return false;
    }
    let dest = app::home().join(".local/share/fonts/JetBrainsMono");
    if fs::create_dir_all(&dest).is_err() {
        app::warn("Could not create the JetBrains Mono font directory.");
        let _ = fs::remove_dir_all(&tmp);
        let _ = fs::remove_file(&zip);
        return false;
    }
    let ttf_dir = tmp.join("fonts/ttf");
    let mut copied = false;
    if let Ok(rd) = fs::read_dir(&ttf_dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("ttf"))
                    .unwrap_or(false)
            {
                if let Some(name) = path.file_name() {
                    if fs::copy(&path, dest.join(name)).is_ok() {
                        copied = true;
                    }
                }
            }
        }
    }
    if !copied {
        app::warn("Could not copy the JetBrains Mono font files.");
        let _ = fs::remove_dir_all(&tmp);
        let _ = fs::remove_file(&zip);
        return false;
    }
    if app::cmd_exists("fc-cache") {
        let fonts = app::home().join(".local/share/fonts");
        let _ = app::run_quiet("fc-cache", &["-f", &fonts.to_string_lossy()]);
    }
    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_file(&zip);
    app::success("JetBrains Mono installed.");
    true
}

pub fn install_font(manager: &str) {
    println!();
    println!("{}━━━ Step 1: JetBrains Mono Font ━━━{}", app::BOLD, app::RESET);
    let _ = detect_font_family();

    if jetbrains_installed() {
        app::success("JetBrains Mono is already installed. Skipping.");
        return;
    }

    let font_pkg = distro::font_package_name(manager);
    if manager == "nix" {
        if app::ask("  Install JetBrains Mono for this user (~/.local/share/fonts)?") {
            if !install_font_from_zip(manager) {
                app::warn("JetBrains Mono could not be installed.");
                app::warn("NixOS alternative: fonts.packages = with pkgs; [ jetbrains-mono ];");
            }
        } else {
            app::warn("Skipped JetBrains Mono.");
        }
    } else if font_pkg.is_empty() {
        if app::ask("  Install JetBrains Mono font for this user?") {
            if !install_font_from_zip(manager) {
                app::warn("JetBrains Mono could not be installed. Continuing.");
            }
        } else {
            app::warn("Skipped JetBrains Mono.");
        }
    } else if app::ask(&format!("  Install JetBrains Mono ({font_pkg})?")) {
        if !distro::install_pkg_silent(manager, &font_pkg) {
            app::warn(&format!(
                "{manager} install failed. Falling back to direct download..."
            ));
            if !install_font_from_zip(manager) {
                app::warn("JetBrains Mono could not be installed. Continuing.");
            }
        }
    } else {
        app::warn("Skipped JetBrains Mono.");
    }
}

pub fn install_fonts(manager: &str) -> bool {
    install_font(manager);
    install_nerd_font(manager);
    true
}
