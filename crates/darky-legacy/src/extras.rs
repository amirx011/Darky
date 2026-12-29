//! Optional shell extras: fastfetch, Starship, zsh plugins, the `darky-theme`
//! command and the desktop light/dark watcher.

use crate::app;
use crate::assets;
use crate::palette::{self, Palette};
use crate::theme;
use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) const FASTFETCH_MARKER: &str = "// Darky fastfetch config";
const EMBED_FF_CONFIG: &str = include_str!("../../../legacy/config.jsonc");
const EMBED_FF_STARTUP: &str = include_str!("../../../legacy/config-startup.jsonc");
const EMBED_STARSHIP: &str = include_str!("../../../legacy/starship.toml");
const EMBED_PROFILE: &str = include_str!("../../../legacy/Darky.profile");

const STARSHIP_VERSION: &str = "1.28.1";

const USAGE: &str = "darky-theme — switch the Darky shell theme

Usage:
  darky-theme list              show every theme (the active one is marked *)
  darky-theme theme <name>      switch to: blue, orange, purple, green, teal, rose
                                or a -light variant
  darky-theme theme light       switch the current theme to its light variant
  darky-theme theme dark        switch the current theme to its dark variant
  darky-theme theme auto        match the desktop's light/dark mode right now
  darky-theme auto on|off       follow the desktop's light/dark mode automatically
  darky-theme banner on|off     enable/disable the Fastfetch startup banner line
  darky-theme banner status     show whether the startup banner is enabled
  darky-theme update            re-apply the active theme (e.g. after editing files)
  darky-theme help              this text
";

/// Create a private (0700) staging directory under `~/.cache/darky`.
pub(crate) fn private_staging_dir(tag: &str) -> Option<PathBuf> {
    let base = app::home().join(".cache/darky");
    fs::create_dir_all(&base).ok()?;
    let _ = fs::set_permissions(&base, fs::Permissions::from_mode(0o700));
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = base.join(format!("{tag}-{}-{nanos}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
    Some(dir)
}

/// Download over HTTPS into `dest` with bounded timeouts. Returns false on
/// any network/TLS/HTTP failure; callers verify the file's checksum before use.
pub(crate) fn curl_download(url: &str, dest: &Path, max_time: u32) -> bool {
    let max_time = max_time.to_string();
    let dest = dest.to_string_lossy();
    app::run_quiet(
        "curl",
        &[
            "-fsSL",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--connect-timeout",
            "20",
            "--max-time",
            max_time.as_str(),
            url,
            "-o",
            dest.as_ref(),
        ],
    )
}

pub(crate) fn valid_sha256_hex(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Extract the SHA-256 digest of `asset_name` from a GitHub release JSON
/// payload. The API's `digest` field looks like `sha256:<64 hex chars>`.
pub(crate) fn parse_asset_digest(json: &str, asset_name: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let assets = value.get("assets")?.as_array()?;
    for item in assets {
        if item.get("name").and_then(|v| v.as_str()) == Some(asset_name) {
            let digest = item.get("digest").and_then(|v| v.as_str())?;
            let hex = digest.strip_prefix("sha256:")?;
            if valid_sha256_hex(hex) {
                return Some(hex.to_ascii_lowercase());
            }
        }
    }
    None
}

/// Fetch the expected SHA-256 of a release asset from the GitHub API. Fail
/// closed when the network, API or digest is unavailable.
pub(crate) fn github_release_asset_sha256(repo: &str, asset_name: &str) -> Option<String> {
    if !app::cmd_exists("curl") {
        return None;
    }
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let raw = app::run_capture(
        "curl",
        &[
            "-fsSL",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--connect-timeout",
            "20",
            "--max-time",
            "60",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "X-GitHub-Api-Version: 2022-11-28",
            &url,
        ],
    )?;
    parse_asset_digest(&raw, asset_name)
}

pub(crate) fn sha256_file_hex(path: &Path) -> Option<String> {
    if !app::cmd_exists("sha256sum") {
        return None;
    }
    let path = path.to_string_lossy();
    let out = app::run_capture("sha256sum", &["--", path.as_ref()])?;
    let hex = out.split_whitespace().next()?.to_ascii_lowercase();
    valid_sha256_hex(&hex).then_some(hex)
}

pub(crate) fn verify_sha256_hex(path: &Path, expected: &str) -> bool {
    let expected = expected.to_ascii_lowercase();
    valid_sha256_hex(&expected) && sha256_file_hex(path).as_deref() == Some(expected.as_str())
}

/// Parse the first token of a `.sha256` file (`<hex>  filename`).
pub(crate) fn parse_checksum_file(text: &str) -> Option<String> {
    let hex = text.split_whitespace().next()?.to_ascii_lowercase();
    valid_sha256_hex(&hex).then_some(hex)
}

/// Validate a `unzip -Z1` listing before extraction: no absolute paths, no
/// parent traversal and no backslashes. Empty archives are rejected.
pub(crate) fn zip_entries_safe(listing: &str) -> bool {
    let mut any = false;
    for line in listing.lines() {
        let name = line.trim_end_matches('\r').trim();
        if name.is_empty() {
            continue;
        }
        any = true;
        if name.starts_with('/')
            || name.starts_with('\\')
            || name.contains("..")
            || name.contains('\\')
            || name.contains('\0')
        {
            return false;
        }
    }
    any
}

fn legacy_asset(name: &str, embedded: &str) -> String {
    let path = app::assets_dir().join(name);
    if path.is_file() {
        if let Ok(text) = fs::read_to_string(path) {
            return text;
        }
    }
    embedded.to_string()
}

fn executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

// ─── Fastfetch ────────────────────────────────────────────────────

/// Map a `uname -m` machine name to Fastfetch's published Debian asset arch.
fn fastfetch_arch(machine: &str) -> Option<&'static str> {
    match machine.trim() {
        "x86_64" | "amd64" => Some("amd64"),
        "aarch64" | "arm64" => Some("aarch64"),
        "armv7l" | "armv7" => Some("armv7l"),
        _ => None,
    }
}

fn fastfetch_deb_asset_name(machine: &str) -> Option<String> {
    fastfetch_arch(machine).map(|arch| format!("fastfetch-linux-{arch}.deb"))
}

/// Direct download URL for the Fastfetch `.deb` matching the host CPU.
fn fastfetch_deb_url(machine: &str) -> Option<String> {
    fastfetch_deb_asset_name(machine).map(|asset| {
        format!("https://github.com/fastfetch-cli/fastfetch/releases/latest/download/{asset}")
    })
}

/// Debian architecture name expected inside the release `.deb`.
fn fastfetch_deb_arch(machine: &str) -> Option<&'static str> {
    match fastfetch_arch(machine)? {
        "amd64" => Some("amd64"),
        "aarch64" => Some("arm64"),
        "armv7l" => Some("armhf"),
        _ => None,
    }
}

/// Verify the downloaded `.deb` is the expected Fastfetch package for this
/// CPU and that its payload contains no unsafe paths or setuid/setgid bits.
fn deb_is_expected_fastfetch(deb: &Path, machine: &str) -> bool {
    if !app::cmd_exists("dpkg-deb") {
        return false;
    }
    let Some(arch) = fastfetch_deb_arch(machine) else {
        return false;
    };
    let deb = deb.to_string_lossy();
    let package = app::capture_trim("dpkg-deb", &["-f", deb.as_ref(), "Package"]);
    if package != "fastfetch" {
        return false;
    }
    let package_arch = app::capture_trim("dpkg-deb", &["-f", deb.as_ref(), "Architecture"]);
    if package_arch != arch {
        return false;
    }
    let Some(out) = app::output("dpkg-deb", &["-c", deb.as_ref()]) else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let listing = String::from_utf8_lossy(&out.stdout);
    let mut entries = 0usize;
    for line in listing.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        let mut fields = line.split_whitespace();
        let perms = fields.next().unwrap_or("");
        let mode = perms.as_bytes();
        if mode.len() < 10 {
            return false;
        }
        // Only regular files and directories are acceptable in the payload;
        // reject symlinks, devices, FIFOs and sockets.
        if !matches!(mode[0], b'-' | b'd') {
            return false;
        }
        // Reject setuid/setgid entries: a package payload should never need them.
        if matches!(mode[3], b's' | b'S') || matches!(mode[6], b's' | b'S') {
            return false;
        }
        // perms owner/group size date time path...
        for _ in 0..5 {
            if fields.next().is_none() {
                return false;
            }
        }
        let path = fields.collect::<Vec<_>>().join(" ");
        if path.is_empty()
            || path.starts_with('/')
            || path.split('/').any(|component| component == "..")
            || path.contains('\\')
        {
            return false;
        }
        entries += 1;
    }
    entries > 0
}

/// Stage a verified `.deb` in a world-traversable (0755) directory with a
/// world-readable (0644) file so apt's `_apt` sandbox user can read it even
/// when the original download lived in a private (0700) staging directory.
fn prepare_apt_deb_in(base: &Path, deb: &Path) -> Option<(PathBuf, PathBuf)> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = base.join(format!("darky-apt-{}-{nanos}", std::process::id()));
    if fs::create_dir(&dir).is_err() {
        return None;
    }
    let cleanup = |dir: &Path| {
        let _ = fs::remove_dir_all(dir);
    };
    if fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).is_err() {
        cleanup(&dir);
        return None;
    }
    let dest = dir.join("fastfetch.deb");
    if fs::copy(deb, &dest).is_err() {
        cleanup(&dir);
        return None;
    }
    if fs::set_permissions(&dest, fs::Permissions::from_mode(0o644)).is_err() {
        cleanup(&dir);
        return None;
    }
    Some((dir, dest))
}

fn prepare_apt_deb(deb: &Path) -> Option<(PathBuf, PathBuf)> {
    let tmp = PathBuf::from("/tmp");
    let base = if tmp.is_dir() {
        tmp
    } else {
        std::env::temp_dir()
    };
    prepare_apt_deb_in(&base, deb)
}

/// Step 4: install fastfetch if needed, copy the shipped configs and recolour
/// them for `pal`. The startup banner line is wired in by `install_full`
/// only when the user opted in.
pub fn install_fastfetch(manager: &str, pal: &Palette, chosen_shell: &str) -> bool {
    println!();
    println!("{}━━━ Step 4: Fastfetch ━━━{}", app::BOLD, app::RESET);

    if !app::cmd_exists("fastfetch") {
        match manager {
            "apt" => {
                let machine = app::capture_trim("uname", &["-m"]);
                match fastfetch_deb_url(&machine) {
                    None => {
                        app::warn(&format!(
                            "Unsupported architecture '{machine}' for the Fastfetch .deb. Skipping fastfetch."
                        ));
                    }
                    Some(url) => {
                        if app::ask("  Install fastfetch?") {
                            app::info("Installing fastfetch via direct download...");
                            let asset = fastfetch_deb_asset_name(&machine).unwrap_or_default();
                            let staging = private_staging_dir("fastfetch");
                            let expected =
                                github_release_asset_sha256("fastfetch-cli/fastfetch", &asset);
                            let installed = match (staging, expected) {
                                (Some(dir), Some(expected)) => {
                                    let deb = dir.join("fastfetch.deb");
                                    let ok = curl_download(&url, &deb, 180)
                                        && verify_sha256_hex(&deb, &expected)
                                        && deb_is_expected_fastfetch(&deb, &machine)
                                        && match prepare_apt_deb(&deb) {
                                            Some((apt_dir, apt_deb)) => {
                                                let deb_str = apt_deb.to_string_lossy().to_string();
                                                let installed = app::run_status(
                                                    "sudo",
                                                    &["apt", "install", "-y", deb_str.as_str()],
                                                );
                                                let _ = fs::remove_dir_all(&apt_dir);
                                                installed
                                            }
                                            None => {
                                                app::warn(
                                                    "Could not stage the Fastfetch package for apt — skipping.",
                                                );
                                                false
                                            }
                                        };
                                    let _ = fs::remove_dir_all(&dir);
                                    ok
                                }
                                (staging, _) => {
                                    if let Some(dir) = staging {
                                        let _ = fs::remove_dir_all(&dir);
                                    }
                                    app::warn(
                                        "Fastfetch download could not be verified (checksum unavailable) — skipping.",
                                    );
                                    false
                                }
                            };
                            if installed {
                                app::success("fastfetch installed.");
                            } else {
                                app::warn(
                                    "fastfetch could not be verified or installed (download/checksum/apt failed). Continuing.",
                                );
                            }
                        } else {
                            app::warn("Skipped fastfetch.");
                        }
                    }
                }
            }
            "pacman" => {
                if app::ask("  Install fastfetch (pacman)?") {
                    if !crate::distro::install_pkg_silent(manager, "fastfetch") {
                        app::warn("fastfetch not available in repos.");
                        app::warn("On Arch you can build it from the AUR: yay -S fastfetch");
                    }
                } else {
                    app::warn("Skipped fastfetch.");
                }
            }
            "nix" => {
                // Records the missing attribute on NixOS and returns false.
                let _ = crate::distro::install_pkg_silent(manager, "fastfetch");
                app::warn("fastfetch is not installed; add pkgs.fastfetch to configuration.nix.");
            }
            _ => {
                if app::ask("  Install package 'fastfetch'?") {
                    if !crate::distro::install_pkg_silent(manager, "fastfetch") {
                        app::warn("fastfetch was not installed — continuing.");
                    }
                } else {
                    app::warn("Skipped installation of fastfetch.");
                }
            }
        }
    } else {
        app::success("fastfetch is already installed.");
    }

    if app::ask("  Copy fastfetch configs to ~/.config/fastfetch/?") {
        let dir = app::home().join(".config/fastfetch");
        let _ = fs::create_dir_all(&dir);

        for f in ["config.jsonc", "config-startup.jsonc"] {
            let dest = dir.join(f);
            if dest.is_file() {
                app::backup_once(&dest);
            }
        }

        for (f, fallback) in [
            ("config.jsonc", EMBED_FF_CONFIG),
            ("config-startup.jsonc", EMBED_FF_STARTUP),
        ] {
            let content = fastfetch_template(f, fallback);
            if !app::write_atomic(&dir.join(f), &content) {
                app::warn(&format!("Could not copy {f}."));
            }
        }
        remove_legacy_bat(&dir);
        app::success(&format!("fastfetch configs copied ({}).", pal.name));

        if !apply_fastfetch_theme(pal) {
            app::warn("Step 'fastfetch theme' did not finish cleanly — continuing with the rest.");
        }

        if chosen_shell == "fish" {
            if !crate::writers::setup_fish(None) {
                app::warn("Step 'fish setup' did not finish cleanly — continuing with the rest.");
            }
        } else {
            let rc = shell_rc_for(chosen_shell);
            if crate::writers::strip_fastfetch_startup(&rc) {
                app::success(&format!(
                    "Removed old fastfetch startup from {}.",
                    rc.display()
                ));
            }
        }
    } else {
        app::warn("Skipped fastfetch config.");
    }
    true
}

fn shell_rc_for(chosen_shell: &str) -> PathBuf {
    crate::shell::shell_rc_path(chosen_shell).unwrap_or_else(|| app::home().join(".bashrc"))
}

/// Fastfetch template from the installed asset dir, or the embedded copy when
/// an older installed asset still points at the retired bat or small logo.
fn fastfetch_template(name: &str, embedded: &str) -> String {
    let content = legacy_asset(name, embedded);
    let retired = content.contains("bat.txt")
        || content.contains("\"type\": \"small\"")
        || content.contains("\"type\":\"small\"");
    if retired {
        embedded.to_string()
    } else {
        content
    }
}

/// Delete the old Darky bat logo if it is still the exact shipped asset.
fn remove_legacy_bat(dir: &Path) {
    let bat = dir.join("bat.txt");
    if fs::read_to_string(&bat)
        .map(|body| body == crate::uninstall::LEGACY_BAT_BODY)
        .unwrap_or(false)
    {
        let _ = fs::remove_file(&bat);
    }
}

fn replace_json_field(
    text: &str,
    key: &str,
    expected_value: Option<&str>,
    replacement: &str,
) -> String {
    let needle = format!("\"{key}\"");
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(rel) = text[i..].find(&needle) {
        let start = i + rel;
        out.push_str(&text[i..start]);
        let after = start + needle.len();
        let mut j = after;
        while j < bytes.len() && matches!(bytes[j], b' ' | b'\t' | b'\r' | b'\n') {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b':' {
            let mut k = j + 1;
            while k < bytes.len() && matches!(bytes[k], b' ' | b'\t' | b'\r' | b'\n') {
                k += 1;
            }
            if k < bytes.len() && bytes[k] == b'"' {
                let val_start = k + 1;
                if let Some(end_rel) = text[val_start..].find('"') {
                    let val_end = val_start + end_rel;
                    let value = &text[val_start..val_end];
                    if expected_value.map(|e| e == value).unwrap_or(true) {
                        out.push_str(replacement);
                        i = val_end + 1;
                        continue;
                    }
                }
            }
        }
        out.push_str(&needle);
        i = after;
    }
    out.push_str(&text[i..]);
    out
}

fn recolor_hex_codes(text: &str, accent: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#'
            && i + 7 <= bytes.len()
            && bytes[i + 1..i + 7].iter().all(|b| b.is_ascii_hexdigit())
        {
            out.push('#');
            out.push_str(accent);
            i += 7;
        } else {
            let ch = text[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8().max(1);
        }
    }
    out
}

/// Recolour `~/.config/fastfetch/config.jsonc` (and the startup config) for
/// the active palette. Safe to run repeatedly: starts from the shipped file.
pub fn apply_fastfetch_theme(pal: &Palette) -> bool {
    let dir = app::home().join(".config/fastfetch");
    let cfg = dir.join("config.jsonc");
    let startup = dir.join("config-startup.jsonc");

    if !cfg.is_file() {
        app::warn("Fastfetch: config.jsonc not found — skipping theme.");
        return true;
    }

    let mut text = fastfetch_template("config.jsonc", EMBED_FF_CONFIG);
    text = text
        .replace("#94B9F8", &format!("#{}", pal.accent))
        .replace("#F3F7FD", &format!("#{}", pal.fg));

    for (i, &(r, g, b)) in pal.ff_ramp.iter().enumerate() {
        let code = 255i32 - i as i32;
        text = text.replace(&format!("38;5;{code}m"), &format!("38;2;{r};{g};{b}m"));
    }

    let (ar, ag, ab) = palette::hex_rgb(pal.accent);
    let (ur, ug, ub) = pal.ff_user;
    let (dr, dg, db) = pal.ff_dim;
    let user = format!("{ur};{ug};{ub}");
    let accent = format!("{ar};{ag};{ab}");
    let dim = format!("{dr};{dg};{db}");

    text = text.replace("[96m", &format!("[38;2;{user}m"));
    text = text.replace("[94m", &format!("[38;2;{accent}m"));
    text = text.replace("38;5;61m", &format!("38;2;{dim}m"));
    text = replace_json_field(
        &text,
        "separator",
        Some("38;5;61"),
        &format!("\"separator\": \"38;2;{dim}\""),
    );
    text = replace_json_field(
        &text,
        "title",
        None,
        &format!("\"title\": \"#{}\"", pal.accent),
    );

    if !app::write_atomic(&cfg, &text) {
        app::warn("Fastfetch: could not recolour config.jsonc.");
        return false;
    }
    remove_legacy_bat(&dir);
    app::success(&format!("Fastfetch: colour ramp rebuilt for {}.", pal.name));

    if startup.is_file() {
        let original = app::read_lossy(&startup);
        let legacy_bat = original.contains("bat.txt");
        let managed = legacy_bat || original.contains(FASTFETCH_MARKER);
        let recoloured = if managed {
            fastfetch_template("config-startup.jsonc", EMBED_FF_STARTUP)
                .replace("#94B9F8", &format!("#{}", pal.accent))
                .replace("#F3F7FD", &format!("#{}", pal.fg))
        } else {
            recolor_hex_codes(&original, pal.accent)
        };
        if recoloured != original && !app::write_atomic(&startup, &recoloured) {
            app::warn("Fastfetch: could not recolour config-startup.jsonc.");
        } else if legacy_bat && recoloured != original {
            app::success("Fastfetch: startup banner now uses the normal system logo.");
        } else if recoloured
            .to_ascii_lowercase()
            .contains(&format!("#{}", pal.accent).to_ascii_lowercase())
            && recoloured != original
        {
            app::success(&format!(
                "Fastfetch: startup logo colour set to {}.",
                pal.name
            ));
        }
    }
    true
}

// ─── Starship ─────────────────────────────────────────────────────

fn starship_palette_text(text: &str, key: &str) -> String {
    let replacement = format!("palette = \"darky-{key}\"");
    text.split('\n')
        .map(|line| {
            if line.starts_with("palette = ") {
                replacement.clone()
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn nerd_font_installed() -> bool {
    let dir = app::home().join(".local/share/fonts/JetBrainsMonoNerdFont");
    if let Ok(rd) = fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let name = entry.file_name();
            if name
                .to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(".ttf")
                && entry.path().is_file()
            {
                return true;
            }
        }
    }
    if !app::cmd_exists("fc-list") {
        return false;
    }
    let Some(out) = app::output("fc-list", &[":", "family"]) else {
        return false;
    };
    let text = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
    text.lines().any(|line| {
        line.contains("jetbrains") && line.contains("mono") && line.contains("nerd font")
    })
}

/// Does fontconfig report a Nerd Font containing codepoint `cp` (hex)?
pub fn darky_has_glyph(cp: &str) -> bool {
    if !app::cmd_exists("fc-list") {
        return false;
    }
    let charset = format!(":charset={cp}");
    let Some(out) = app::output("fc-list", &[&charset, "family"]) else {
        return false;
    };
    String::from_utf8_lossy(&out.stdout)
        .to_ascii_lowercase()
        .contains("nerd font")
}

/// Replace the text language labels with Nerd Font glyphs when the icon font
/// is installed and contains the glyph.
pub fn apply_starship_icons() -> bool {
    let cfg = app::home().join(".config/starship.toml");
    if !cfg.is_file() {
        return true;
    }
    if !nerd_font_installed() {
        return true;
    }

    let py = if darky_has_glyph("e73c") {
        "\u{e73c} "
    } else {
        "py "
    };
    let rs = if darky_has_glyph("e7a8") {
        "\u{e7a8} "
    } else {
        "rs "
    };
    let go = if darky_has_glyph("e626") {
        "\u{e626} "
    } else {
        "go "
    };
    let js = if darky_has_glyph("e718") {
        "\u{e718} "
    } else {
        "js "
    };
    let br = if darky_has_glyph("e0a0") {
        "\u{e0a0} "
    } else {
        " "
    };

    let replacements: [(&str, String); 5] = [
        ("symbol = \"py \"", format!("symbol = \"{py}\"")),
        ("symbol = \"rs \"", format!("symbol = \"{rs}\"")),
        ("symbol = \"go \"", format!("symbol = \"{go}\"")),
        ("symbol = \"js \"", format!("symbol = \"{js}\"")),
        ("symbol    = \" \"", format!("symbol    = \"{br}\"")),
    ];

    let content = app::read_lossy(&cfg);
    let updated = content
        .split('\n')
        .map(|line| {
            for (old, new) in &replacements {
                if let Some(rest) = line.strip_prefix(*old) {
                    return format!("{new}{rest}");
                }
            }
            line.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n");

    if app::write_atomic(&cfg, &updated) {
        app::success("Starship: prompt icons applied.");
        true
    } else {
        app::warn("Starship: could not update ~/.config/starship.toml.");
        false
    }
}

/// Point an existing Darky-written starship.toml at this theme's palette.
pub fn apply_starship_palette(pal: &Palette) -> bool {
    let cfg = app::home().join(".config/starship.toml");
    if !cfg.is_file() {
        return true;
    }
    let content = app::read_lossy(&cfg);
    if !content.contains("STARSHIP PROMPT — Darky Configuration") {
        return true;
    }
    let has_palette_line = content
        .split('\n')
        .any(|line| line.starts_with("palette = "));
    if !has_palette_line {
        return true;
    }
    let updated = starship_palette_text(&content, pal.key);
    if app::write_atomic(&cfg, &updated) {
        app::success(&format!("Starship: palette set to darky-{}.", pal.key));
        true
    } else {
        app::warn("Starship: could not update ~/.config/starship.toml.");
        false
    }
}

fn starship_release_arch(machine: &str) -> Option<&'static str> {
    match machine.trim() {
        "x86_64" | "amd64" => Some("x86_64-unknown-linux-musl"),
        "aarch64" | "arm64" => Some("aarch64-unknown-linux-musl"),
        "armv7l" | "armv7" => Some("arm-unknown-linux-musleabihf"),
        _ => None,
    }
}

fn starship_release_checksum(arch: &str) -> Option<&'static str> {
    match arch {
        "x86_64-unknown-linux-musl" => {
            Some("e37c84a07c3ed34da273934c2474380ddac1f1c67a6593051e8a938b04e3e168")
        }
        "aarch64-unknown-linux-musl" => {
            Some("d75976c3c9dc52da148657e7615ac04f7aa93ae0c87e5c67cd938e252812bdb4")
        }
        "arm-unknown-linux-musleabihf" => {
            Some("560a789306e9c4bd8846755c0e4f6a01b0aecfcf55026b1ccd17da1bdc30d5b1")
        }
        _ => None,
    }
}

fn pinned_starship_download(machine: &str) -> Option<(String, &'static str)> {
    let arch = starship_release_arch(machine)?;
    let checksum = starship_release_checksum(arch)?;
    let url = format!(
        "https://github.com/starship/starship/releases/download/v{STARSHIP_VERSION}/starship-{arch}.tar.gz"
    );
    Some((url, checksum))
}

/// Last-resort installer: the pinned official release binary from GitHub.
pub fn install_starship_from_github() -> bool {
    let machine = app::capture_trim("uname", &["-m"]);
    let Some((url, expected)) = pinned_starship_download(&machine) else {
        return false;
    };
    if !app::cmd_exists("curl") {
        return false;
    }
    let Some(tmp) = private_staging_dir("starship") else {
        return false;
    };
    let archive = tmp.join("starship.tar.gz");
    let entry = if curl_download(&url, &archive, 180) && verify_sha256_hex(&archive, expected) {
        verify_starship_archive(&archive)
    } else {
        None
    };
    // The archive was verified to contain exactly one regular top-level
    // `starship` entry. Avoid GNU-only tar options so BusyBox tar works; the
    // destination binary is copied with explicit 0755 permissions below.
    let extracted = entry.as_deref().is_some_and(|entry| {
        app::run_quiet(
            "tar",
            &[
                "-xzf",
                archive.to_string_lossy().as_ref(),
                "-C",
                tmp.to_string_lossy().as_ref(),
                entry,
            ],
        )
    });
    let binary = tmp.join("starship");
    let mut ok = false;
    if extracted
        && fs::symlink_metadata(&binary)
            .map(|m| m.file_type().is_file())
            .unwrap_or(false)
    {
        let dest = app::home().join(".local/bin/starship");
        ok = copy_executable_atomic(&binary, &dest);
    }
    let _ = fs::remove_dir_all(&tmp);
    ok
}

/// Only an exact regular top-level `starship` entry is allowed. Absolute
/// paths and parent-directory traversal are rejected explicitly in addition
/// to the exact-name whitelist.
fn valid_starship_entry(entry: &str) -> bool {
    !entry.starts_with('/')
        && !entry.split('/').any(|part| part == "..")
        && matches!(entry, "starship" | "./starship")
}

/// Inspect a Starship release archive and return the exact entry name to pass
/// to `tar -xzf`. Rejects extra files, symlinks, hardlinks, directories and
/// traversal paths so a crafted tarball cannot escape the staging directory.
fn verify_starship_archive(archive: &Path) -> Option<String> {
    let out = app::output("tar", &["-tzf", archive.to_string_lossy().as_ref()])?;
    if !out.status.success() {
        return None;
    }
    let listing = String::from_utf8_lossy(&out.stdout);
    let mut entries = listing.lines().filter(|line| !line.trim().is_empty());
    let entry = entries.next()?.to_string();
    if entries.next().is_some() || !valid_starship_entry(&entry) {
        return None;
    }
    let verbose = app::output("tar", &["-tvzf", archive.to_string_lossy().as_ref()])?;
    if !verbose.status.success() {
        return None;
    }
    let verbose = String::from_utf8_lossy(&verbose.stdout);
    let mut lines = verbose.lines().filter(|line| !line.trim().is_empty());
    let detail = lines.next()?;
    if lines.next().is_some() {
        return None;
    }
    let mode = detail.split_whitespace().next()?;
    if !mode.starts_with('-') || !detail.ends_with(&entry) {
        return None;
    }
    Some(entry)
}

/// Step 5: install Starship if needed, copy the Darky prompt config, apply
/// icons and wire the init line into the shell rc.
pub fn install_starship(
    manager: &str,
    pal: &Palette,
    shell_rc: Option<&Path>,
    chosen_shell: &str,
) -> bool {
    println!();
    println!("{}━━━ Step 5: Starship Prompt ━━━{}", app::BOLD, app::RESET);

    if app::cmd_exists("starship") {
        let dir = app::home().join(".config/darky-backup");
        let _ = fs::create_dir_all(&dir);
        let marker = dir.join("starship-preexisting");
        if !marker.exists() {
            let _ = app::write_atomic(&marker, "");
        }
    }

    if !app::cmd_exists("starship") {
        if !app::ask("  Install Starship prompt?") {
            app::warn("Skipped Starship.");
            return true;
        }
        app::info("Installing Starship...");

        if manager == "nix" {
            let _ = crate::distro::install_pkg_silent(manager, "starship");
            app::warn("starship is not installed; add pkgs.starship to configuration.nix.");
        } else if !crate::distro::install_pkg_silent(manager, "starship") {
            app::info(&format!(
                "starship not available via {manager}. Downloading the official GitHub release..."
            ));
            if install_starship_from_github() {
                let path = format!("{}/.local/bin:{}", app::home().display(), app::path_env());
                std::env::set_var("PATH", path);
                app::success("Starship installed to ~/.local/bin.");
            } else {
                app::warn("Could not download the official Starship release.");
            }
        }
    } else {
        app::success("Starship is already installed.");
    }

    if !app::cmd_exists("starship") && manager != "nix" {
        app::info("Trying the official GitHub release as a last resort...");
        if install_starship_from_github() {
            let path = format!("{}/.local/bin:{}", app::home().display(), app::path_env());
            std::env::set_var("PATH", path);
            app::success("Starship installed to ~/.local/bin.");
        }
    }

    if !app::cmd_exists("starship") && manager != "nix" {
        app::warn("Starship is still not available on PATH after installation.");
        app::warn("Install it manually (https://starship.rs/guide/), then re-run this installer.");
        return true;
    }

    if app::ask("  Copy starship.toml to ~/.config/starship.toml?") {
        let content = legacy_asset("starship.toml", EMBED_STARSHIP);
        let dest = app::home().join(".config/starship.toml");
        if let Some(parent) = dest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        app::backup_once(&dest);
        let updated = starship_palette_text(&content, pal.key);
        if app::write_atomic(&dest, &updated) {
            app::success(&format!("starship.toml copied ({} palette).", pal.name));
            apply_starship_icons();
        } else {
            app::warn("Could not copy starship.toml.");
        }
    } else {
        app::warn("Skipped starship.toml.");
    }

    if !app::cmd_exists("starship") {
        app::warn("Starship init was not added: the binary is not on PATH yet.");
        app::info(
            "Add pkgs.starship to configuration.nix, run nixos-rebuild switch, then re-run the installer.",
        );
        return true;
    }

    if chosen_shell == "fish" {
        crate::writers::setup_fish(None);
        return true;
    }

    let rc = shell_rc
        .map(Path::to_path_buf)
        .unwrap_or_else(|| shell_rc_for(chosen_shell));
    let init_line = if chosen_shell == "zsh" {
        "eval \"$(starship init zsh)\"  # Darky"
    } else {
        "eval \"$(starship init bash)\"  # Darky"
    };

    if app::file_contains(&rc, "starship init") {
        app::success(&format!(
            "Starship init already present in {}.",
            rc.display()
        ));
    } else if app::ask(&format!("  Add Starship init to {}?", rc.display())) {
        if !app::file_contains(&rc, ".local/bin") {
            app::append_line(&rc, "export PATH=\"$HOME/.local/bin:$PATH\"  # Darky");
        }
        if !app::file_contains(&rc, "/usr/local/bin") {
            app::append_line(&rc, "export PATH=\"/usr/local/bin:$PATH\"  # Darky");
        }
        if app::append_line(&rc, init_line) {
            app::success(&format!("Starship init added to {}.", rc.display()));
        } else {
            app::warn(&format!("Could not write to {}.", rc.display()));
        }
    }
    true
}

// ─── zsh plugins ──────────────────────────────────────────────────

/// Step 6: clone zsh-autosuggestions and zsh-syntax-highlighting and source
/// them from ~/.zshrc with tagged lines.
pub fn install_zsh_plugins(chosen_shell: &str) -> bool {
    // Only zsh users get the zsh plugin step. Do not print a heading or ask
    // when the user chose bash or fish, even if an old ~/.zshrc exists.
    if chosen_shell != "zsh" {
        return true;
    }
    println!();
    println!("{}━━━ Step 6: zsh plugins ━━━{}", app::BOLD, app::RESET);

    if !app::cmd_exists("zsh") {
        app::info("zsh is not installed — skipping zsh plugins.");
        return true;
    }
    if !app::ask("  Install zsh-autosuggestions + zsh-syntax-highlighting?") {
        app::info("Skipped zsh plugins.");
        return true;
    }

    let base = app::home().join(".local/share/darky/zsh");
    if fs::create_dir_all(&base).is_err() {
        app::warn(&format!("Could not create {}.", base.display()));
        return true;
    }

    for name in ["zsh-autosuggestions", "zsh-syntax-highlighting"] {
        let dir = base.join(name);
        if dir.join(format!("{name}.zsh")).is_file() {
            app::success(&format!("zsh: {name} already installed."));
            continue;
        }
        if !app::cmd_exists("git") {
            app::warn(&format!("git is missing — cannot install {name}."));
            continue;
        }
        let _ = fs::remove_dir_all(&dir);
        let url = format!("https://github.com/zsh-users/{name}.git");
        let dir_arg = dir.to_string_lossy().into_owned();
        if app::run_quiet("git", &["clone", "--depth=1", "--quiet", &url, &dir_arg]) {
            app::success(&format!("zsh: {name} installed."));
        } else {
            let _ = fs::remove_dir_all(&dir);
            app::warn(&format!(
                "Could not download {name} (no network?). Skipping."
            ));
        }
    }

    let rc = app::home().join(".zshrc");
    let mut added = false;
    let have_auto = base
        .join("zsh-autosuggestions/zsh-autosuggestions.zsh")
        .is_file();
    let have_syn = base
        .join("zsh-syntax-highlighting/zsh-syntax-highlighting.zsh")
        .is_file();
    if !have_auto && !have_syn {
        app::warn("zsh plugins could not be installed.");
        return true;
    }
    app::ensure_trailing_newline(&rc);

    if have_auto && !app::file_contains(&rc, "darky/zsh/zsh-autosuggestions") {
        app::append_line(
            &rc,
            "[ -r \"$HOME/.local/share/darky/zsh/zsh-autosuggestions/zsh-autosuggestions.zsh\" ] && source \"$HOME/.local/share/darky/zsh/zsh-autosuggestions/zsh-autosuggestions.zsh\"  # Darky",
        );
        added = true;
    }
    if have_syn && !app::file_contains(&rc, "darky/zsh/zsh-syntax-highlighting") {
        app::append_line(
            &rc,
            "[ -r \"$HOME/.local/share/darky/zsh/zsh-syntax-highlighting/zsh-syntax-highlighting.zsh\" ] && source \"$HOME/.local/share/darky/zsh/zsh-syntax-highlighting/zsh-syntax-highlighting.zsh\"  # Darky",
        );
        added = true;
    }
    if added {
        app::success("zsh: plugin lines added to ~/.zshrc.");
    } else {
        app::success("zsh: plugin lines already present in ~/.zshrc.");
    }
    true
}

// ─── Desktop light/dark watcher ───────────────────────────────────

const WATCH_DESKTOP_NAME: &str = "darky-lightdark.desktop";

fn watcher_pid_path() -> PathBuf {
    app::home().join(".local/share/darky/watch.pid")
}

/// Whether `pid` is a live Darky watcher process (`... watch`).
fn pid_is_watcher(pid: u32) -> bool {
    let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let args: Vec<String> = cmdline
        .split(|byte| *byte == 0)
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect();
    if !args.iter().skip(1).any(|arg| arg == "watch") {
        return false;
    }
    let Ok(exe) = fs::read_link(format!("/proc/{pid}/exe")) else {
        return false;
    };
    exe == app::home().join(".local/bin/darky-theme")
        || std::env::current_exe().is_ok_and(|current| current == exe)
}

fn watcher_pid() -> Option<u32> {
    let raw = fs::read_to_string(watcher_pid_path()).ok()?;
    let pid: u32 = raw.trim().parse().ok()?;
    pid_is_watcher(pid).then_some(pid)
}

fn watcher_running() -> bool {
    watcher_pid().is_some()
}

/// Stop only the watcher recorded in the pid file, never arbitrary processes
/// whose command line happens to match a broad pattern.
pub fn stop_watcher() {
    if let Some(pid) = watcher_pid() {
        let _ = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = fs::remove_file(watcher_pid_path());
}

fn legacy_watcher_cmdline_matches(args: &[String]) -> bool {
    args.iter().any(|arg| {
        arg == "darky-lightdark.sh"
            || Path::new(arg).file_name().and_then(|name| name.to_str())
                == Some("darky-lightdark.sh")
    })
}

/// Stop an old shell-based `darky-lightdark.sh` watcher by matching only
/// processes whose executable/script argument is exactly that file name.
pub fn stop_legacy_watcher() {
    let Ok(entries) = fs::read_dir("/proc") else {
        return;
    };
    let current = std::process::id();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        if pid == current {
            continue;
        }
        let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else {
            continue;
        };
        let args: Vec<String> = cmdline
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect();
        if legacy_watcher_cmdline_matches(&args) {
            let _ = Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

fn launch_watcher() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    match Command::new(exe)
        .arg("watch")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => {
            let pid_path = watcher_pid_path();
            if let Some(parent) = pid_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = app::write_atomic(&pid_path, &child.id().to_string());
            true
        }
        Err(_) => false,
    }
}

fn autostart_desktop_path() -> PathBuf {
    app::home()
        .join(".config/autostart")
        .join(WATCH_DESKTOP_NAME)
}

fn helper_desktop_path() -> PathBuf {
    app::home()
        .join(".local/share/darky")
        .join(WATCH_DESKTOP_NAME)
}

/// Write the autostart helper desktop entry pointing at `darky-theme watch`.
pub fn write_lightdark_watcher() -> bool {
    let lib = app::home().join(".local/share/darky");
    if fs::create_dir_all(&lib).is_err() {
        return false;
    }
    let binary = app::home().join(".local/bin/darky-theme");
    let Some(exec) = desktop_exec_quote(&binary.to_string_lossy()) else {
        return false;
    };
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=Darky Light/Dark Sync\nComment=Keep the Darky terminal theme in sync with desktop light/dark mode\nExec={exec} watch\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"
    );
    app::write_atomic(&helper_desktop_path(), &content)
}

/// Quote one argument for a Desktop Entry `Exec=` line, rejecting control
/// characters that could inject extra keys/lines.
fn desktop_exec_quote(arg: &str) -> Option<String> {
    if arg.chars().any(|c| c.is_control()) {
        return None;
    }
    let mut out = String::from("\"");
    for ch in arg.chars() {
        match ch {
            '"' | '`' | '$' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            '%' => out.push_str("%%"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    Some(out)
}

fn copy_compat_assets(lib: &Path) {
    for (name, embedded) in [
        ("Darky.profile", EMBED_PROFILE),
        ("config.jsonc", EMBED_FF_CONFIG),
        ("config-startup.jsonc", EMBED_FF_STARTUP),
        ("starship.toml", EMBED_STARSHIP),
    ] {
        let content = if name == "config.jsonc" || name == "config-startup.jsonc" {
            fastfetch_template(name, embedded)
        } else {
            legacy_asset(name, embedded)
        };
        let _ = app::write_atomic(&lib.join(name), &content);
    }
    let themes_dir = app::assets_dir().join("themes");
    let dest_dir = lib.join("themes");
    let _ = fs::create_dir_all(&dest_dir);
    if themes_dir.is_dir() {
        if let Ok(rd) = fs::read_dir(&themes_dir) {
            for entry in rd.flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().ends_with(".colorscheme") && entry.path().is_file() {
                    let _ = app::copy_file(&entry.path(), &dest_dir.join(name));
                }
            }
        }
    }
    // Fall back to the embedded copies when the binary is not inside a checkout.
    for (name, body) in assets::THEMES {
        let dest = dest_dir.join(name);
        if !dest.is_file() {
            let _ = app::write_atomic(&dest, body);
        }
    }
}

/// Copy an executable via a same-directory temporary file + rename so an
/// interrupted install can never leave a truncated binary behind.
fn copy_executable_atomic(src: &Path, dest: &Path) -> bool {
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    if fs::create_dir_all(parent).is_err() {
        return false;
    }
    let staged = parent.join(format!(
        ".{}.{}.{}.darky-tmp",
        dest.file_name().and_then(|n| n.to_str()).unwrap_or("darky"),
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let Ok(mut input) = fs::File::open(src) else {
        return false;
    };
    let Ok(mut output) = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o755)
        .open(&staged)
    else {
        return false;
    };
    if io::copy(&mut input, &mut output).is_err()
        || output.sync_all().is_err()
        || fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)).is_err()
        || fs::rename(&staged, dest).is_err()
    {
        let _ = fs::remove_file(&staged);
        return false;
    }
    if let Ok(dir) = fs::File::open(parent) {
        let _ = dir.sync_all();
    }
    true
}

/// Step 7: install the Rust binary as `~/.local/bin/darky-theme`, remove the
/// old shell wrapper at `~/.local/bin/darky` if it is ours, write the watcher
/// desktop entry and make sure the shell finds `~/.local/bin`.
pub fn install_darky_cli(chosen_shell: &str) -> bool {
    println!();
    println!(
        "{}━━━ Step 7: darky-theme command ━━━{}",
        app::BOLD,
        app::RESET
    );

    let lib = app::home().join(".local/share/darky");
    let bin_dir = app::home().join(".local/bin");
    if fs::create_dir_all(lib.join("themes")).is_err() || fs::create_dir_all(&bin_dir).is_err() {
        app::warn("Could not create ~/.local/share/darky or ~/.local/bin — skipping the darky-theme command.");
        return false;
    }

    copy_compat_assets(&lib);

    let old_wrapper = bin_dir.join("darky");
    if old_wrapper.is_file()
        && app::file_contains(&old_wrapper, "switch the Darky terminal theme")
        && fs::remove_file(&old_wrapper).is_ok()
    {
        app::info(
            "Removed the old theme wrapper at ~/.local/bin/darky (reserved for the Darky app).",
        );
    }

    let dest = bin_dir.join("darky-theme");
    let Ok(exe) = std::env::current_exe() else {
        app::warn("Could not find the Darky binary — skipping the darky-theme command.");
        return false;
    };
    let same_file = match (fs::canonicalize(&exe), fs::canonicalize(&dest)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if !same_file && !copy_executable_atomic(&exe, &dest) {
        app::warn("Could not install ~/.local/bin/darky-theme.");
        return false;
    }
    if fs::set_permissions(&dest, fs::Permissions::from_mode(0o755)).is_err() {
        app::chmod_exec(&dest);
    }

    write_lightdark_watcher();

    match chosen_shell {
        "zsh" | "bash" => {
            let rc = shell_rc_for(chosen_shell);
            if !app::file_contains(&rc, ".local/bin") {
                app::ensure_trailing_newline(&rc);
                let _ = app::append_line(&rc, "export PATH=\"$HOME/.local/bin:$PATH\"  # Darky");
            }
        }
        "fish" => {
            let frc = app::home().join(".config/fish/config.fish");
            if frc.is_file() && !app::file_contains(&frc, ".local/bin") {
                app::ensure_trailing_newline(&frc);
                let _ = app::append_line(&frc, "fish_add_path \"$HOME/.local/bin\"  # Darky");
            }
        }
        _ => {}
    }

    app::success("darky-theme command installed to ~/.local/bin/darky-theme.");
    app::info("Switch themes any time: darky-theme list | darky-theme theme <name> | darky-theme theme light");
    true
}

fn desktop_display_name(desktop: &str) -> String {
    match desktop {
        "kde" => "KDE Plasma".to_string(),
        "gnome" => "GNOME".to_string(),
        "xfce" => "XFCE".to_string(),
        "hyprland" => "Hyprland".to_string(),
        "cinnamon" => "Cinnamon".to_string(),
        "mate" => "MATE".to_string(),
        "lxqt" => "LXQt".to_string(),
        "lxde" => "LXDE".to_string(),
        "sway" => "Sway".to_string(),
        "cosmic" => "COSMIC".to_string(),
        "budgie" => "Budgie".to_string(),
        "" | "unknown" => "your desktop".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "your desktop".to_string(),
            }
        }
    }
}

/// Step 8: enable automatic light/dark sync on any desktop.
pub fn install_darky_autoswitch(desktop: &str) -> bool {
    println!();
    println!(
        "{}━━━ Step 8: Desktop light/dark sync ━━━{}",
        app::BOLD,
        app::RESET
    );

    let desktop_name = desktop_display_name(desktop);

    let helper = helper_desktop_path();
    if !helper.is_file() {
        app::warn("darky helper files are missing — skipping light/dark sync.");
        return true;
    }

    if !app::ask(&format!(
        "  Keep Darky in sync with {desktop_name}'s light/dark mode automatically?"
    )) {
        app::info("Skipped automatic sync (switch by hand with: darky-theme theme light / dark).");
        return true;
    }

    let autostart = autostart_desktop_path();
    if let Some(parent) = autostart.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if app::copy_file(&helper, &autostart) {
        if !watcher_running() {
            launch_watcher();
        }
        app::success(&format!(
            "{desktop_name} light/dark sync enabled (turn off with: darky-theme auto off)."
        ));
    } else {
        app::warn(&format!("Could not enable {desktop_name} light/dark sync."));
    }
    true
}

// ─── Watcher loop ─────────────────────────────────────────────────

/// Background loop for `darky-theme watch`: poll every available desktop
/// appearance source every 10 seconds and call `darky-theme theme auto` when
/// anything changes. Works on KDE, GNOME, XFCE and generic desktop sessions.
pub fn watch_loop() -> i32 {
    let pid_path = watcher_pid_path();
    if let Some(parent) = pid_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = app::write_atomic(&pid_path, &std::process::id().to_string());
    let local_bin = app::home().join(".local/bin/darky-theme");
    let bin = if executable(&local_bin) {
        local_bin
    } else {
        match std::env::current_exe() {
            Ok(exe) if executable(&exe) => exe,
            _ => return 0,
        }
    };

    let mut last = String::new();
    loop {
        let scheme = theme::appearance_signature();
        if !scheme.is_empty() && scheme != last {
            last = scheme;
            let _ = Command::new(&bin)
                .args(["theme", "auto"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        std::thread::sleep(Duration::from_secs(10));
    }
}

// ─── darky-theme CLI ──────────────────────────────────────────────

fn active_theme() -> String {
    let t = theme::current_theme();
    if t.is_empty() {
        "blue".to_string()
    } else {
        t.chars().filter(|c| !c.is_whitespace()).collect()
    }
}

fn print_usage() {
    print!("{USAGE}");
}

fn list_themes() {
    let cur = active_theme();
    println!("Darky themes (active: {cur})");
    println!();
    for t in palette::THEMES {
        if t == cur {
            println!("  * {t}");
        } else {
            println!("    {t}");
        }
    }
}

fn apply_theme_cli(name: &str) -> i32 {
    let known = matches!(name, "auto" | "light" | "dark")
        || palette::THEMES.contains(&name.to_ascii_lowercase().as_str());
    if !known {
        eprintln!("darky-theme: unknown theme '{name}'");
        eprintln!("Run 'darky-theme list' to see the available themes.");
        return 2;
    }
    let Some(resolved) = theme::resolve_theme_name(name) else {
        eprintln!("darky-theme: unknown theme '{name}'");
        eprintln!("Run 'darky-theme list' to see the available themes.");
        return 2;
    };
    crate::install::retheme_with(&resolved)
}

fn auto_switch(want: &str) -> i32 {
    let helper = helper_desktop_path();
    let autostart = autostart_desktop_path();
    match want {
        "on" => {
            if !helper.is_file() {
                eprintln!("darky-theme: auto-switch files are missing — run ./install.sh again.");
                return 1;
            }
            if let Some(parent) = autostart.parent() {
                if fs::create_dir_all(parent).is_err() {
                    return 1;
                }
            }
            if !app::copy_file(&helper, &autostart) {
                return 1;
            }
            if !watcher_running() {
                launch_watcher();
            }
            println!("Darky now follows your desktop's light/dark mode.");
            0
        }
        "off" => {
            let _ = fs::remove_file(&autostart);
            stop_watcher();
            println!("Darky no longer follows your desktop's light/dark mode.");
            0
        }
        "status" => {
            if autostart.is_file() {
                println!("auto-switch: on");
            } else {
                println!("auto-switch: off");
            }
            0
        }
        _ => {
            eprintln!("Usage: darky-theme auto on|off|status");
            2
        }
    }
}

/// Toggle the opt-in Fastfetch startup banner in the active shell rc.
fn banner_switch(want: &str) -> i32 {
    let shell = crate::shell::current_shell_name();
    let shell = if shell.is_empty() {
        "bash".to_string()
    } else {
        shell
    };
    let rc = shell_rc_for(&shell);
    match want {
        "on" => {
            let cfg = app::home().join(".config/fastfetch/config-startup.jsonc");
            if !cfg.is_file() {
                eprintln!(
                    "darky-theme: {} is missing — run the legacy installer first.",
                    cfg.display()
                );
                return 1;
            }
            if crate::writers::set_fastfetch_startup(&rc, true) {
                println!("Startup banner enabled in {}.", rc.display());
                0
            } else {
                eprintln!("darky-theme: could not update {}.", rc.display());
                1
            }
        }
        "off" => {
            if crate::writers::set_fastfetch_startup(&rc, false) {
                println!("Startup banner disabled in {}.", rc.display());
                0
            } else {
                eprintln!("darky-theme: could not update {}.", rc.display());
                1
            }
        }
        "status" => {
            if crate::writers::fastfetch_startup_enabled(&rc) {
                println!("startup banner: on");
            } else {
                println!("startup banner: off");
            }
            0
        }
        _ => {
            eprintln!("Usage: darky-theme banner on|off|status");
            2
        }
    }
}

/// Entry point for the installed `darky-theme` command (arguments after
/// argv[0]).
pub fn theme_cli(args: &[String]) -> i32 {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    match cmd {
        "" | "list" | "ls" => {
            list_themes();
            0
        }
        "theme" | "use" => {
            let Some(name) = args.get(1) else {
                print_usage();
                return 2;
            };
            apply_theme_cli(name)
        }
        "auto" => auto_switch(args.get(1).map(String::as_str).unwrap_or("status")),
        "banner" => banner_switch(args.get(1).map(String::as_str).unwrap_or("status")),
        "update" => apply_theme_cli(&active_theme()),
        "help" | "-h" | "--help" => {
            print_usage();
            0
        }
        other => {
            eprintln!("darky-theme: unknown command '{other}'");
            eprint!("{USAGE}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fastfetch_arch_maps_known_machine_names() {
        assert_eq!(fastfetch_arch("x86_64"), Some("amd64"));
        assert_eq!(fastfetch_arch("amd64"), Some("amd64"));
        assert_eq!(fastfetch_arch("aarch64"), Some("aarch64"));
        assert_eq!(fastfetch_arch("arm64"), Some("aarch64"));
        assert_eq!(fastfetch_arch("armv7l"), Some("armv7l"));
        assert_eq!(fastfetch_arch("armv7"), Some("armv7l"));
        assert_eq!(fastfetch_arch(" aarch64\n"), Some("aarch64"));
        assert_eq!(fastfetch_arch("riscv64"), None);
        assert_eq!(fastfetch_arch(""), None);
    }

    #[test]
    fn fastfetch_deb_url_uses_mapped_asset_name() {
        for (machine, asset) in [
            ("x86_64", "amd64"),
            ("amd64", "amd64"),
            ("aarch64", "aarch64"),
            ("arm64", "aarch64"),
            ("armv7l", "armv7l"),
            ("armv7", "armv7l"),
        ] {
            assert_eq!(
                fastfetch_deb_url(machine),
                Some(format!(
                    "https://github.com/fastfetch-cli/fastfetch/releases/latest/download/fastfetch-linux-{asset}.deb"
                )),
                "{machine}"
            );
        }
        assert_eq!(fastfetch_deb_url("ppc64le"), None);
    }

    #[test]
    fn parses_github_asset_digest_and_rejects_missing_or_malformed() {
        let hex = "a".repeat(64);
        let asset = format!("fastfetch-linux-{}.deb", "amd64");
        let json = format!(
            r#"{{"assets":[{{"name":"other.deb","digest":"sha256:{hex}"}},{{"name":"{asset}","digest":"sha256:{hex}"}}]}}"#
        );
        assert_eq!(
            parse_asset_digest(&json, &asset).as_deref(),
            Some(hex.as_str())
        );
        assert_eq!(parse_asset_digest(&json, "missing.deb"), None);
        let malformed = r#"{"assets":[{"name":"a","digest":"sha256:abc"}]}"#;
        assert_eq!(parse_asset_digest(malformed, "a"), None);
        assert_eq!(parse_asset_digest("not json", "a"), None);
    }

    #[test]
    fn checksum_and_zip_entry_validation_fail_closed() {
        let hex = "b".repeat(64);
        assert!(valid_sha256_hex(&hex));
        assert!(!valid_sha256_hex("abc"));
        assert_eq!(
            parse_checksum_file(&format!("{hex} *font.zip\n")).as_deref(),
            Some(hex.as_str())
        );
        assert_eq!(parse_checksum_file("not-a-digest  file.zip"), None);
        assert!(zip_entries_safe("font.ttf\nsub/other.ttf\n"));
        assert!(!zip_entries_safe(""));
        assert!(!zip_entries_safe("../evil.ttf\n"));
        assert!(!zip_entries_safe("/etc/passwd\n"));
        assert!(!zip_entries_safe("a\\b.ttf\n"));
        assert!(!zip_entries_safe("ok.ttf\n../../escape\n"));
    }

    #[test]
    fn starship_archive_verifier_accepts_exact_regular_entry_and_rejects_links_and_traversal() {
        assert!(valid_starship_entry("starship"));
        assert!(valid_starship_entry("./starship"));
        for bad in ["../evil", "/starship", "starship/../evil", "other", ""] {
            assert!(!valid_starship_entry(bad), "accepted unsafe entry {bad:?}");
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "darky-legacy-starship-archive-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let src = root.join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("starship"), b"binary").unwrap();

        let plain = root.join("plain.tar.gz");
        assert!(Command::new("tar")
            .arg("-czf")
            .arg(&plain)
            .arg("-C")
            .arg(&src)
            .arg("starship")
            .status()
            .unwrap()
            .success());
        assert_eq!(verify_starship_archive(&plain).as_deref(), Some("starship"));

        let dotted = root.join("dotted.tar.gz");
        assert!(Command::new("tar")
            .arg("-czf")
            .arg(&dotted)
            .arg("-C")
            .arg(&src)
            .arg("./starship")
            .status()
            .unwrap()
            .success());
        assert_eq!(
            verify_starship_archive(&dotted).as_deref(),
            Some("./starship")
        );

        let link_src = root.join("link-src");
        fs::create_dir_all(&link_src).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", link_src.join("starship")).unwrap();
        let link = root.join("link.tar.gz");
        assert!(Command::new("tar")
            .arg("-czf")
            .arg(&link)
            .arg("-C")
            .arg(&link_src)
            .arg("starship")
            .status()
            .unwrap()
            .success());
        assert_eq!(verify_starship_archive(&link), None);

        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();
        fs::write(root.join("evil"), b"x").unwrap();
        let traversal = root.join("traversal.tar.gz");
        assert!(Command::new("tar")
            .arg("-czPf")
            .arg(&traversal)
            .arg("-C")
            .arg(&work)
            .arg("../evil")
            .status()
            .unwrap()
            .success());
        assert_eq!(verify_starship_archive(&traversal), None);

        let absolute = root.join("absolute.tar.gz");
        assert!(Command::new("tar")
            .arg("-czPf")
            .arg(&absolute)
            .arg(src.join("starship"))
            .status()
            .unwrap()
            .success());
        assert_eq!(verify_starship_archive(&absolute), None);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn desktop_exec_quoting_blocks_injection() {
        assert_eq!(
            desktop_exec_quote("/home/a b/.local/bin/darky-theme").as_deref(),
            Some("\"/home/a b/.local/bin/darky-theme\"")
        );
        assert_eq!(
            desktop_exec_quote("/home/$x/\"q\"/100%").as_deref(),
            Some("\"/home/\\$x/\\\"q\\\"/100%%\"")
        );
        assert_eq!(desktop_exec_quote("/home/bad\nExec=/bin/sh"), None);
        assert_eq!(desktop_exec_quote("/home/bad\r"), None);
    }

    #[test]
    fn apt_deb_staging_is_world_readable_and_cleanup_removes_it() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "darky-apt-stage-test-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("private.deb");
        fs::write(&source, b"deb-payload").unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o600)).unwrap();

        let (dir, staged) = prepare_apt_deb_in(&root, &source).expect("stage deb");
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(
            fs::metadata(&staged).unwrap().permissions().mode() & 0o777,
            0o644
        );
        assert_eq!(fs::read(&staged).unwrap(), b"deb-payload");
        let _ = fs::remove_dir_all(&dir);
        assert!(!dir.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn private_staging_dir_is_private() {
        let dir = private_staging_dir("unit-test").expect("create staging dir");
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn starship_download_is_pinned_with_sha256_for_supported_arches() {
        for machine in ["x86_64", "aarch64", "armv7l"] {
            let (url, checksum) = pinned_starship_download(machine).expect("supported arch");
            assert!(url.contains("/releases/download/v1.28.1/"), "{url}");
            assert!(!url.contains("/releases/latest/"), "{url}");
            assert!(valid_sha256_hex(checksum), "{checksum}");
        }
        assert!(pinned_starship_download("riscv64").is_none());
    }

    #[test]
    fn legacy_watcher_match_requires_exact_script_name() {
        let args =
            |parts: &[&str]| -> Vec<String> { parts.iter().map(|part| part.to_string()).collect() };
        assert!(legacy_watcher_cmdline_matches(&args(&[
            "/bin/bash",
            "/home/me/.local/share/darky/darky-lightdark.sh"
        ])));
        assert!(legacy_watcher_cmdline_matches(&args(&[
            "darky-lightdark.sh"
        ])));
        assert!(!legacy_watcher_cmdline_matches(&args(&[
            "sh",
            "-c",
            "pkill -f darky-lightdark.sh"
        ])));
        assert!(!legacy_watcher_cmdline_matches(&args(&[
            "/home/me/.local/share/darky/darky-lightdark.sh.bak"
        ])));
        assert!(!legacy_watcher_cmdline_matches(&args(&[
            "/home/me/.local/share/darky/notdarky-lightdark.sh"
        ])));
    }
}
