//! JetBrains Mono / Nerd Font installation, ported from `legacy/install.sh`.

use crate::app;
use crate::distro;
use crate::extras;
use std::fs;
use std::path::Path;

const NERD_FONT_ASSET: &str = "JetBrainsMono.zip";
const NERD_FONT_URL: &str =
    "https://github.com/ryanoasis/nerd-fonts/releases/latest/download/JetBrainsMono.zip";
const JETBRAINS_ZIP: &str = "JetBrainsMono-2.304.zip";
const JETBRAINS_URL: &str = "https://download.jetbrains.com/fonts/JetBrainsMono-2.304.zip";
const JETBRAINS_SHA_URL: &str =
    "https://download.jetbrains.com/fonts/JetBrainsMono-2.304.zip.sha256";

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

/// First installed monospaced family preferred by the system's fontconfig.
/// Returns the generic `monospace` fallback when fontconfig is unavailable.
pub fn system_mono_family() -> String {
    if app::cmd_exists("fc-match") {
        if let Some(out) = app::output(
            "fc-match",
            &["-s", "-f", "%{family}|%{spacing}\n", "monospace"],
        ) {
            if out.status.success() {
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    let Some((families, spacing)) = line.split_once('|') else {
                        continue;
                    };
                    if spacing.trim() != "100" {
                        continue;
                    }
                    for family in families.split(',') {
                        let clean: String = family
                            .trim()
                            .chars()
                            .filter(|c| {
                                c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '+')
                            })
                            .collect();
                        let clean = clean.trim();
                        if !clean.is_empty() {
                            return clean.to_string();
                        }
                    }
                }
            }
        }
    }
    "monospace".to_string()
}

/// Font family stored in Darky's config. The default is the system font
/// (`monospace`, resolved by the app at runtime); the installer can override
/// it with `DARKY_FONT_FAMILY` / `DARKY_FONT`.
pub fn detect_font_family() -> String {
    app::env_nonempty("DARKY_FONT_FAMILY")
        .or_else(|| app::env_nonempty("DARKY_FONT"))
        .unwrap_or_else(|| "monospace".to_string())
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
        app::info(&format!("Installing required tools: {}", missing.join(" ")));
    }
    for tool in missing {
        if !distro::install_pkg_silent(manager, tool) {
            app::warn(&format!("Could not install {tool}."));
        }
    }
}

fn zip_listing_is_safe(zip: &Path) -> bool {
    let zip = zip.to_string_lossy();
    app::output("unzip", &["-Z1", zip.as_ref()]).is_some_and(|out| {
        out.status.success() && extras::zip_entries_safe(&String::from_utf8_lossy(&out.stdout))
    })
}

/// Whether `path` starts with a known TrueType/OpenType collection signature.
fn is_ttf_font(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    if file.read_exact(&mut magic).is_err() {
        return false;
    }
    matches!(&magic, [0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf")
}

/// Copy only regular `.ttf` files from `src` (recursively, bounded depth),
/// never following symlinks. Returns whether at least one file was copied.
fn copy_ttf_tree(src: &Path, dest: &Path, depth: usize) -> bool {
    if depth > 4 {
        return false;
    }
    let Ok(rd) = fs::read_dir(src) else {
        return false;
    };
    let mut copied = false;
    for entry in rd.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let kind = meta.file_type();
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            copied |= copy_ttf_tree(&path, dest, depth + 1);
        } else if kind.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("ttf"))
                .unwrap_or(false)
        {
            if let Some(name) = path.file_name() {
                if is_ttf_font(&path) && fs::copy(&path, dest.join(name)).is_ok() {
                    copied = true;
                }
            }
        }
    }
    copied
}

pub fn install_nerd_font(manager: &str) {
    println!();
    println!(
        "{}━━━ Step 1b: Prompt icons (Nerd Font) ━━━{}",
        app::BOLD,
        app::RESET
    );

    if nerd_font_installed() {
        app::success("JetBrainsMono Nerd Font is installed — prompt icons enabled.");
        return;
    }

    if !app::ask("  Install JetBrainsMono Nerd Font for prompt icons?") {
        app::info("Keeping the system monospace font (no prompt icons).");
        return;
    }

    ensure_download_tools(manager);
    if !app::cmd_exists("curl") || !app::cmd_exists("unzip") {
        app::warn("curl/unzip unavailable — skipping the icon font.");
        return;
    }
    let Some(expected) =
        extras::github_release_asset_sha256("ryanoasis/nerd-fonts", NERD_FONT_ASSET)
    else {
        app::warn("Could not fetch the Nerd Font checksum — prompt stays text-only.");
        return;
    };
    let Some(tmp) = extras::private_staging_dir("nerd-font") else {
        app::warn("Could not create a temporary directory for the Nerd Font download.");
        return;
    };
    let zip = tmp.join(NERD_FONT_ASSET);
    let extract = tmp.join("extract");
    app::info("Downloading JetBrainsMono Nerd Font...");
    let downloaded = extras::curl_download(NERD_FONT_URL, &zip, 180);
    if !downloaded || !extras::verify_sha256_hex(&zip, &expected) {
        app::warn("Nerd Font download failed checksum verification — prompt stays text-only.");
        let _ = fs::remove_dir_all(&tmp);
        return;
    }
    if !zip_listing_is_safe(&zip)
        || !app::run_quiet(
            "unzip",
            &[
                "-oq",
                &zip.to_string_lossy(),
                "-d",
                &extract.to_string_lossy(),
            ],
        )
    {
        app::warn("Nerd Font archive was rejected or could not be extracted.");
        let _ = fs::remove_dir_all(&tmp);
        return;
    }

    let home = app::home();
    let dest = home.join(".local/share/fonts/JetBrainsMonoNerdFont");
    let copied = fs::create_dir_all(&dest).is_ok() && copy_ttf_tree(&extract, &dest, 0);
    let _ = fs::remove_dir_all(&tmp);
    if !copied {
        app::warn("Could not copy the Nerd Font files.");
        return;
    }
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
    let Some(tmp) = extras::private_staging_dir("jetbrains-font") else {
        app::warn("Could not create a temporary directory for the font download.");
        return false;
    };
    let zip = tmp.join(JETBRAINS_ZIP);
    let checksum_file = tmp.join(format!("{JETBRAINS_ZIP}.sha256"));
    let extract = tmp.join("extract");
    let verified = extras::curl_download(JETBRAINS_URL, &zip, 180)
        && extras::curl_download(JETBRAINS_SHA_URL, &checksum_file, 30)
        && extras::parse_checksum_file(&app::read_to_string(&checksum_file))
            .is_some_and(|expected| extras::verify_sha256_hex(&zip, &expected));
    if !verified {
        app::warn("JetBrains Mono download failed checksum verification. Skipping.");
        let _ = fs::remove_dir_all(&tmp);
        return false;
    }
    if !zip_listing_is_safe(&zip)
        || !app::run_quiet(
            "unzip",
            &[
                "-oq",
                &zip.to_string_lossy(),
                "-d",
                &extract.to_string_lossy(),
            ],
        )
    {
        app::warn("JetBrains Mono archive was rejected or could not be extracted.");
        let _ = fs::remove_dir_all(&tmp);
        return false;
    }
    let dest = app::home().join(".local/share/fonts/JetBrainsMono");
    let copied =
        fs::create_dir_all(&dest).is_ok() && copy_ttf_tree(&extract.join("fonts/ttf"), &dest, 0);
    if !copied {
        app::warn("Could not copy the JetBrains Mono font files.");
        let _ = fs::remove_dir_all(&tmp);
        return false;
    }
    if app::cmd_exists("fc-cache") {
        let fonts = app::home().join(".local/share/fonts");
        let _ = app::run_quiet("fc-cache", &["-f", &fonts.to_string_lossy()]);
    }
    let _ = fs::remove_dir_all(&tmp);
    app::success("JetBrains Mono installed.");
    true
}

pub fn install_font(manager: &str) {
    println!();
    println!(
        "{}━━━ Step 1: JetBrains Mono Font ━━━{}",
        app::BOLD,
        app::RESET
    );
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
