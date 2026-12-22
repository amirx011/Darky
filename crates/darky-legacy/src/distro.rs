//! Distro detection, package manager dispatch and NixOS package hints.
//!
//! Ported from the legacy shell scripts (`legacy/install.sh` and
//! `legacy/uninstall.sh`). Errors are returned instead of exiting the process.

use crate::app;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

const REPO_URL: &str = "https://github.com/amirx011/Darky";
static CLONE_DIR: OnceLock<std::path::PathBuf> = OnceLock::new();

static NIX_MISSING: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static CURRENT_MANAGER: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn nix_missing_cell() -> &'static Mutex<Vec<String>> {
    NIX_MISSING.get_or_init(|| Mutex::new(Vec::new()))
}

fn current_manager_cell() -> &'static Mutex<Option<String>> {
    CURRENT_MANAGER.get_or_init(|| Mutex::new(None))
}

fn remember_manager(manager: &str) {
    let mut guard = current_manager_cell()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *guard = Some(manager.to_string());
}

fn current_manager() -> Option<String> {
    current_manager_cell()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn print_error(msg: &str) {
    println!("{}[ERROR]{} {}", app::RED, app::RESET, msg);
}

fn parse_shell_value(raw: &str) -> String {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix('"') {
        let mut out = String::new();
        let mut escaped = false;
        for ch in rest.chars() {
            if escaped {
                out.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                break;
            } else {
                out.push(ch);
            }
        }
        return out;
    }
    if let Some(rest) = s.strip_prefix('\'') {
        if let Some(end) = rest.find('\'') {
            return rest[..end].to_string();
        }
        return rest.to_string();
    }
    let end = s.find(|c: char| c.is_whitespace()).unwrap_or(s.len());
    let token = &s[..end];
    if token.starts_with('#') {
        String::new()
    } else {
        token.to_string()
    }
}

fn parse_os_release(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        map.insert(key.to_string(), parse_shell_value(value));
    }
    map
}

fn nonempty(map: &HashMap<String, String>, key: &str) -> String {
    map.get(key)
        .filter(|v| !v.is_empty())
        .cloned()
        .unwrap_or_default()
}

fn finish(manager: &str) -> Result<String, String> {
    remember_manager(manager);
    Ok(manager.to_string())
}

fn dnf_family_id(id: &str) -> bool {
    matches!(
        id,
        "fedora"
            | "rhel"
            | "centos"
            | "almalinux"
            | "rocky"
            | "ol"
            | "oracle"
            | "mageia"
            | "openmandriva"
            | "amzn"
            | "nobara"
            | "bazzite"
    )
}

fn debian_family_id(id: &str) -> bool {
    matches!(
        id,
        "debian"
            | "ubuntu"
            | "kali"
            | "linuxmint"
            | "pop"
            | "elementary"
            | "zorin"
            | "deepin"
            | "raspbian"
            | "devuan"
            | "parrot"
            | "neon"
    )
}

/// Detect the system's package manager from `DARKY_OS_RELEASE` or
/// `/etc/os-release`. Returns `pacman`, `dnf`, `apt`, `zypper`, `apk`,
/// `xbps`, `emerge`, `eopkg` or `nix`, or the shell-compatible error message.
pub fn detect_distro() -> Result<String, String> {
    let osr =
        app::env_nonempty("DARKY_OS_RELEASE").unwrap_or_else(|| "/etc/os-release".to_string());
    let path = Path::new(&osr);
    if !path.is_file() {
        return Err(format!("Could not detect distro. {osr} not found."));
    }
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Err(format!("Could not detect distro. {osr} not found.")),
    };
    let vars = parse_os_release(&text);
    let id = nonempty(&vars, "ID").to_ascii_lowercase();
    let like = nonempty(&vars, "ID_LIKE").to_ascii_lowercase();
    let pretty_name = nonempty(&vars, "PRETTY_NAME");
    let name = nonempty(&vars, "NAME");
    let pretty = if !pretty_name.is_empty() {
        pretty_name
    } else if !name.is_empty() {
        name
    } else {
        id.clone()
    };

    // ── NixOS ──
    if id == "nixos" || like.contains("nixos") {
        app::info("Detected distro: NixOS (per-user install, no system packages touched)");
        return finish("nix");
    }

    // ── Arch family ──
    if id == "arch" || like.contains("arch") {
        if !app::cmd_exists("pacman") {
            return Err("Arch-based distro detected but 'pacman' was not found.".into());
        }
        app::info(&format!("Detected distro: Arch-based ({pretty})"));
        return finish("pacman");
    }

    // ── Fedora / RHEL family ──
    if dnf_family_id(&id)
        || like.contains("rhel")
        || like.contains("fedora")
        || like.contains("centos")
        || like.contains("mageia")
    {
        if app::cmd_exists("dnf") {
            app::info(&format!("Detected distro: Fedora/RHEL-based ({pretty})"));
        } else if app::cmd_exists("tdnf") {
            app::info(&format!(
                "Detected distro: Fedora/RHEL-based ({pretty}, tdnf)"
            ));
        } else if app::cmd_exists("microdnf") {
            app::info(&format!(
                "Detected distro: Fedora/RHEL-based ({pretty}, microdnf)"
            ));
        } else {
            return Err("RPM-based distro detected but dnf/tdnf/microdnf was not found.".into());
        }
        return finish("dnf");
    }

    // ── Debian family ──
    if debian_family_id(&id) || like.contains("debian") || like.contains("ubuntu") {
        if !app::cmd_exists("apt-get") && !app::cmd_exists("apt") {
            return Err("Debian-based distro detected but 'apt' was not found.".into());
        }
        app::info(&format!("Detected distro: Debian-based ({pretty})"));
        return finish("apt");
    }

    // ── openSUSE / SUSE family ──
    if id.starts_with("opensuse")
        || id.starts_with("sles")
        || id.starts_with("sled")
        || id == "suse"
        || like.contains("suse")
        || like.contains("opensuse")
    {
        if !app::cmd_exists("zypper") {
            return Err("openSUSE/SUSE distro detected but 'zypper' was not found.".into());
        }
        app::info(&format!("Detected distro: openSUSE/SUSE-based ({pretty})"));
        return finish("zypper");
    }

    // ── Alpine / postmarketOS ──
    if id == "alpine" || id == "postmarketos" || like.contains("alpine") {
        if !app::cmd_exists("apk") {
            return Err("Alpine-based distro detected but 'apk' was not found.".into());
        }
        app::info(&format!("Detected distro: Alpine-based ({pretty})"));
        return finish("apk");
    }

    // ── Void Linux ──
    if id == "void" || like.contains("void") {
        if !app::cmd_exists("xbps-install") {
            return Err("Void Linux detected but 'xbps-install' was not found.".into());
        }
        app::info(&format!("Detected distro: Void Linux ({pretty})"));
        return finish("xbps");
    }

    // ── Gentoo / Funtoo ──
    if id == "gentoo" || id == "funtoo" || like.contains("gentoo") {
        if !app::cmd_exists("emerge") {
            return Err("Gentoo-based distro detected but 'emerge' was not found.".into());
        }
        app::info(&format!("Detected distro: Gentoo-based ({pretty})"));
        return finish("emerge");
    }

    // ── Solus ──
    if id == "solus" || like.contains("solus") {
        if !app::cmd_exists("eopkg") {
            return Err("Solus detected but 'eopkg' was not found.".into());
        }
        app::info(&format!("Detected distro: Solus ({pretty})"));
        return finish("eopkg");
    }

    let label = if pretty.is_empty() { id } else { pretty };
    Err(format!("Unsupported distro: {label}"))
}

fn dnf_cmd() -> String {
    // Mirrors install.sh: dnf keeps a preset DNF_CMD; tdnf/microdnf fallbacks
    // replace it. Only known package-manager names are accepted so the
    // environment cannot make sudo run an arbitrary executable.
    let env = app::env_nonempty("DNF_CMD")
        .filter(|value| matches!(value.as_str(), "dnf" | "tdnf" | "microdnf"));
    if app::cmd_exists("dnf") {
        return env.unwrap_or_else(|| "dnf".to_string());
    }
    if app::cmd_exists("tdnf") {
        return "tdnf".to_string();
    }
    if app::cmd_exists("microdnf") {
        return "microdnf".to_string();
    }
    env.unwrap_or_else(|| "dnf".to_string())
}

/// The temporary checkout created by this run, if any.
pub fn cloned_dir() -> Option<&'static std::path::PathBuf> {
    CLONE_DIR.get()
}

/// Translate an upstream package name for a distro (Gentoo atoms).
pub fn darky_pkg_name(manager: &str, pkg: &str) -> String {
    if manager == "emerge" {
        return match pkg {
            "zsh" => "app-shells/zsh",
            "fish" => "app-shells/fish",
            "bash" => "app-shells/bash",
            "git" => "dev-vcs/git",
            "curl" => "net-misc/curl",
            "unzip" => "app-arch/unzip",
            "fastfetch" => "app-misc/fastfetch",
            "starship" => "app-misc/starship",
            "ttf-jetbrains-mono" | "jetbrains-mono-fonts-all" | "jetbrains-mono-fonts" => {
                "media-fonts/jetbrains-mono"
            }
            other => other,
        }
        .to_string();
    }
    pkg.to_string()
}

/// Distro-specific JetBrains Mono package name, or empty for the direct ZIP.
pub fn font_package_name(manager: &str) -> String {
    match manager {
        "pacman" => "ttf-jetbrains-mono",
        "dnf" => "jetbrains-mono-fonts-all",
        "zypper" => "jetbrains-mono-fonts",
        "apk" => "font-jetbrains-mono",
        "xbps" => "font-jetbrains-mono",
        "emerge" => "media-fonts/jetbrains-mono",
        "eopkg" => "font-jetbrains-mono-ttf",
        _ => "",
    }
    .to_string()
}

// ─── NixOS: hints instead of installs ─────────

fn nixos_pkg_name(pkg: &str) -> String {
    match pkg {
        "ttf-jetbrains-mono" | "jetbrains-mono-fonts-all" => "jetbrains-mono".to_string(),
        other => other.to_string(),
    }
}

fn nixos_want_pkg(pkg: &str) {
    let attr = nixos_pkg_name(pkg);
    let mut guard = nix_missing_cell().lock().unwrap_or_else(|e| e.into_inner());
    if !guard.iter().any(|p| p == &attr) {
        guard.push(attr);
    }
}

/// Packages recorded as missing on NixOS (deduplicated, insertion order).
pub fn nix_missing() -> Vec<String> {
    nix_missing_cell()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn clear_nix_missing() {
    nix_missing_cell()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

/// Print the single copy-paste configuration.nix summary at the end of a run.
pub fn print_nixos_hint() {
    let missing = nix_missing();
    if missing.is_empty() {
        return;
    }
    println!();
    println!(
        "{}NixOS: packages this setup expects{}",
        app::BOLD,
        app::RESET
    );
    println!("  These are optional. Add them to configuration.nix and rebuild:");
    println!();
    println!("    environment.systemPackages = with pkgs; [");
    for p in &missing {
        println!("      {p}");
    }
    println!("    ];");
    println!();
    println!("  sudo nixos-rebuild switch");
    println!("  (Home Manager users can put the same names in home.packages.)");
}

// ─── Install a package (no prompt) ────────────

pub fn install_pkg_silent(manager: &str, pkg: &str) -> bool {
    // NixOS: record it for the end-of-run hint instead of touching the system.
    if manager == "nix" {
        nixos_want_pkg(pkg);
        app::info(&format!(
            "{pkg} is not installed (NixOS packages are declarative)."
        ));
        return false;
    }

    let pkg = darky_pkg_name(manager, pkg);
    let p = pkg.as_str();
    app::info(&format!("Installing {pkg}..."));

    match manager {
        "pacman" => {
            if app::run_status("sudo", &["pacman", "-S", "--needed", "--noconfirm", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
            app::warn(&format!(
                "Could not install {pkg}. Run a full upgrade first (sudo pacman -Syu); \
                 a partial upgrade (-Sy) is unsupported on Arch."
            ));
            return false;
        }
        "dnf" => {
            let dnf = dnf_cmd();
            let d = dnf.as_str();
            if app::run_status("sudo", &[d, "install", "-y", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
            app::warn(&format!(
                "Could not install {pkg} from the enabled repos. Refreshing metadata..."
            ));
            let _ = app::run_quiet("sudo", &[d, "makecache", "--refresh", "-y"]);
            if app::run_status("sudo", &[d, "install", "-y", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
        }
        "apt" => {
            if app::run_status("sudo", &["apt", "install", "-y", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
            app::warn(&format!(
                "Could not install {pkg}. Refreshing package lists..."
            ));
            let _ = app::run_status("sudo", &["apt", "update", "-y"]);
            if app::run_status("sudo", &["apt", "install", "-y", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
        }
        "zypper" => {
            if app::run_status(
                "sudo",
                &[
                    "zypper",
                    "--non-interactive",
                    "install",
                    "--auto-agree-with-licenses",
                    p,
                ],
            ) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
            app::warn(&format!(
                "Could not install {pkg}. Refreshing repositories..."
            ));
            let _ = app::run_quiet("sudo", &["zypper", "--non-interactive", "refresh"]);
            if app::run_status(
                "sudo",
                &[
                    "zypper",
                    "--non-interactive",
                    "install",
                    "--auto-agree-with-licenses",
                    p,
                ],
            ) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
        }
        "apk" => {
            if app::run_status("sudo", &["apk", "add", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
            app::warn(&format!(
                "Could not install {pkg}. Refreshing package index..."
            ));
            let _ = app::run_quiet("sudo", &["apk", "update"]);
            if app::run_status("sudo", &["apk", "add", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
        }
        "xbps" => {
            if app::run_status("sudo", &["xbps-install", "-y", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
            app::warn(&format!("Could not install {pkg}. Syncing repositories..."));
            if app::run_status("sudo", &["xbps-install", "-Sy", "-y", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
        }
        "emerge" => {
            if app::run_status("sudo", &["emerge", "--noreplace", "--quiet", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
            app::warn(&format!(
                "Could not install {pkg}. Syncing the portage tree..."
            ));
            if !app::run_quiet("sudo", &["emaint", "--auto", "sync"]) {
                let _ = app::run_status("sudo", &["emerge", "--sync", "--quiet"]);
            }
            if app::run_status("sudo", &["emerge", "--noreplace", "--quiet", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
        }
        "eopkg" => {
            if app::run_status("sudo", &["eopkg", "install", "-y", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
            app::warn(&format!(
                "Could not install {pkg}. Refreshing Solus repositories..."
            ));
            let _ = app::run_quiet("sudo", &["eopkg", "update-repo", "-y"]);
            if app::run_status("sudo", &["eopkg", "install", "-y", p]) {
                app::success(&format!("{pkg} installed."));
                return true;
            }
        }
        _ => {
            app::warn(&format!("No package installer configured for {manager}."));
            return false;
        }
    }
    app::warn(&format!("Could not install {pkg}."));
    false
}

// ─── Install a package with confirmation ──────

pub fn install_pkg(manager: &str, pkg: &str) -> bool {
    // No question on NixOS: the answer would be "it cannot be installed here".
    if manager == "nix" {
        nixos_want_pkg(pkg);
        app::warn(&format!(
            "{pkg} is not installed. Add it to configuration.nix (see the summary at the end)."
        ));
        return false;
    }

    if app::ask(&format!("  Install package '{pkg}'?")) {
        if install_pkg_silent(manager, pkg) {
            true
        } else {
            app::warn(&format!("{pkg} was not installed — continuing."));
            false
        }
    } else {
        app::warn(&format!("Skipped installation of {pkg}."));
        false
    }
}

// ─── Check git ────────────────────────────────

pub fn check_git() -> bool {
    if app::cmd_exists("git") {
        return true;
    }
    app::warn("git not found.");
    let manager = current_manager().unwrap_or_else(|| detect_distro().unwrap_or_default());
    if manager == "nix" {
        print_error("git is required. On NixOS run: nix shell nixpkgs#git --command ./install.sh");
        return false;
    }
    if app::ask("  Install git?") {
        if install_pkg_silent(&manager, "git") {
            true
        } else {
            print_error("git could not be installed, but it is required to fetch the Darky files.");
            false
        }
    } else {
        print_error("git is required to continue.");
        false
    }
}

// ─── Clone repo ───────────────────────────────

pub fn clone_repo() -> bool {
    let root = app::repo_root();
    let legacy = root.join("legacy");
    if legacy.join("Darky.profile").is_file() {
        app::info(&format!("Using local repo directory: {}", legacy.display()));
        return true;
    }
    if root.join("Darky.profile").is_file() {
        app::info(&format!("Using local repo directory: {}", root.display()));
        return true;
    }

    app::info("Cloning Darky repository...");
    let unique = format!(
        "darky-install-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let tmp_dir = std::env::temp_dir().join(unique);
    let tag = format!("v{}", env!("CARGO_PKG_VERSION"));
    let tmp_str = tmp_dir.to_string_lossy().into_owned();
    if tmp_dir.exists() {
        let _ = fs::remove_dir_all(&tmp_dir);
    }
    if !app::run_status(
        "git",
        &["clone", "--depth=1", "--branch", &tag, REPO_URL, &tmp_str],
    ) {
        print_error(&format!(
            "Could not clone the Darky repository at tag {tag}. Check your connection and run the installer again."
        ));
        return false;
    }
    // assets_dir() must resolve to the checkout's legacy/ directory.
    std::env::set_var("DARKY_TMP_DIR", tmp_dir.join("legacy"));
    let _ = CLONE_DIR.set(tmp_dir);
    app::success("Repository cloned.");
    true
}

// ─── Uninstall helpers ────────────────────────

/// Gentoo atom translation for uninstall (mirrors install.sh).
pub fn uninstall_pkg_name(manager: &str, pkg: &str) -> String {
    if manager == "emerge" {
        return match pkg {
            "starship" => "app-misc/starship",
            "fastfetch" => "app-misc/fastfetch",
            other => other,
        }
        .to_string();
    }
    pkg.to_string()
}

/// `xbps-query -l` lines look like `ii  pkg-1.2.3_1  description`. Strip
/// the `-version_revision` suffix (a package name can contain `-`).
fn xbps_package_name(spec: &str) -> &str {
    match spec.rsplit_once('-') {
        Some((name, version))
            if !name.is_empty()
                && version
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_digit())
                    .unwrap_or(false) =>
        {
            name
        }
        _ => spec,
    }
}

fn xbps_lists_installed(output: &str, pkg: &str) -> bool {
    output.lines().any(|line| {
        let mut fields = line.split_whitespace();
        if fields.next() != Some("ii") {
            return false;
        }
        fields
            .next()
            .map(|spec| xbps_package_name(spec) == pkg)
            .unwrap_or(false)
    })
}

/// Check whether a package is installed using the distro's query tool.
pub fn pkg_installed(manager: &str, pkg: &str) -> bool {
    let pkg = uninstall_pkg_name(manager, pkg);
    let p = pkg.as_str();
    match manager {
        "pacman" => app::run_quiet("pacman", &["-Qi", p]),
        "dnf" => app::run_quiet("rpm", &["-q", p]),
        "apt" => {
            let Some(out) = app::output("dpkg", &["-l", p]) else {
                return false;
            };
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .any(|line| line.starts_with("ii"))
        }
        "zypper" => app::run_quiet("rpm", &["-q", p]),
        "apk" => app::run_quiet("apk", &["info", "-e", p]),
        "xbps" => {
            let Some(out) = app::output("xbps-query", &["-l"]) else {
                return false;
            };
            xbps_lists_installed(&String::from_utf8_lossy(&out.stdout), p)
        }
        "emerge" => {
            if Path::new("/var/db/pkg").join(&pkg).is_dir() {
                return true;
            }
            if !app::cmd_exists("qlist") {
                return false;
            }
            let Some(out) = app::output("qlist", &["-IC"]) else {
                return false;
            };
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .any(|line| line == p)
        }
        "eopkg" => {
            let Some(out) = app::output("eopkg", &["list-installed"]) else {
                return false;
            };
            String::from_utf8_lossy(&out.stdout).lines().any(|line| {
                line.split_whitespace()
                    .next()
                    .map(|name| name == p)
                    .unwrap_or(false)
            })
        }
        // NixOS: packages come from configuration.nix; nothing to query.
        "nix" => false,
        _ => false,
    }
}

/// Remove a package with the exact command used by legacy/uninstall.sh.
pub fn remove_pkg(manager: &str, pkg: &str) -> bool {
    let pkg = uninstall_pkg_name(manager, pkg);
    let p = pkg.as_str();
    match manager {
        "pacman" => app::run_status("sudo", &["pacman", "-Rns", "--noconfirm", p]),
        "dnf" => {
            let dnf = dnf_cmd();
            app::run_status("sudo", &[dnf.as_str(), "remove", "-y", p])
        }
        "apt" => app::run_status("sudo", &["apt", "remove", "-y", p]),
        "zypper" => app::run_status("sudo", &["zypper", "--non-interactive", "remove", p]),
        "apk" => app::run_status("sudo", &["apk", "del", p]),
        "xbps" => app::run_status("sudo", &["xbps-remove", "-y", p]),
        "emerge" => app::run_status("sudo", &["emerge", "--unmerge", p]),
        "eopkg" => app::run_status("sudo", &["eopkg", "remove", "-y", p]),
        "nix" => false,
        _ => false,
    }
}
