//! Shell selection helpers and Starship palette syncing.
//!
//! These live inside the app so the settings panel can switch shells (with
//! an explicit, permission-gated install flow) and rewrite the Starship
//! palette without shelling out to the legacy installer.

use darky_core::config as app_config;
use darky_render::theme::STARSHIP_THEMES;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const STARSHIP_TEMPLATE: &str = include_str!("../../../legacy/starship.toml");

pub const SHELL_IDS: [&str; 3] = ["bash", "zsh", "fish"];

pub fn shell_display_name(id: &str) -> &'static str {
    match id {
        "bash" => "Bash",
        "zsh" => "Zsh",
        "fish" => "Fish",
        _ => "System",
    }
}

/// Map the persisted `shell` path back to one of the selector buttons.
pub fn shell_id_from_config(shell: &str) -> Option<&'static str> {
    let trimmed = shell.trim();
    if trimmed.is_empty() {
        return Some("system");
    }
    let name = Path::new(trimmed)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(trimmed);
    SHELL_IDS.iter().copied().find(|id| *id == name)
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

fn guest_bin_path(name: &str) -> PathBuf {
    PathBuf::from(format!("{}/bin/{name}", darky_core::pty::GUEST_PREFIX))
}

fn guest_shell_path(shell_id: &str) -> Option<PathBuf> {
    if !SHELL_IDS.contains(&shell_id) {
        return None;
    }
    for guest in [
        format!("{}/bin/{shell_id}", darky_core::pty::GUEST_PREFIX),
        format!("/bin/{shell_id}"),
    ] {
        if is_executable(&darky_core::pty::guest_to_host(&guest)) {
            return Some(PathBuf::from(guest));
        }
    }
    None
}

static APT_LISTS_UPDATED: AtomicBool = AtomicBool::new(false);

/// Run `apt-get update` at most once per app install session before
/// installing packages with `--no-install-recommends`.
fn android_guest_apt_install(package: &str) -> Result<(), String> {
    if package.is_empty() || package.starts_with('-') || package.contains('/') {
        return Err(format!("invalid package name: {package}"));
    }
    let env = guest_bin_path("env");
    let apt = guest_bin_path("apt-get");
    if !APT_LISTS_UPDATED.load(Ordering::SeqCst) {
        let update = darky_core::pty::run_android_guest(&[
            env.to_string_lossy().into_owned(),
            "DEBIAN_FRONTEND=noninteractive".to_string(),
            apt.to_string_lossy().into_owned(),
            "update".to_string(),
        ])?;
        if !update.status.success() {
            return Err(short_error(&update));
        }
        APT_LISTS_UPDATED.store(true, Ordering::SeqCst);
    }
    let output = darky_core::pty::run_android_guest(&[
        env.to_string_lossy().into_owned(),
        "DEBIAN_FRONTEND=noninteractive".to_string(),
        apt.to_string_lossy().into_owned(),
        "install".to_string(),
        "-y".to_string(),
        "--no-install-recommends".to_string(),
        package.to_string(),
    ])?;
    if !output.status.success() {
        return Err(short_error(&output));
    }
    Ok(())
}

/// Debian's zsh package creates `/etc/zsh/zshrc`; append the Darky hook
/// include after installation so OSC 7 works without re-extracting rootfs.
fn ensure_guest_zsh_osc7() -> Result<(), String> {
    if !darky_core::pty::android_guest_active() {
        return Ok(());
    }
    let zshrc = darky_core::pty::guest_to_host("/etc/zsh/zshrc");
    if !zshrc.is_file() {
        return Ok(());
    }
    let mut text = fs::read_to_string(&zshrc)
        .map_err(|err| format!("could not read /etc/zsh/zshrc: {err}"))?;
    if text.contains("Darky shell integration") || text.contains("00-darky-osc7.zsh") {
        return Ok(());
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(
        "# Darky shell integration: 00-darky-osc7.zsh\nfor __darky_hook in /etc/zsh/zshrc.d/*.zsh; do\n  [ -r \"$__darky_hook\" ] && source \"$__darky_hook\"\ndone\nunset __darky_hook\n",
    );
    fs::write(&zshrc, text).map_err(|err| format!("could not update /etc/zsh/zshrc: {err}"))
}

/// Search `PATH` (plus optional extra directories) for an executable.
pub fn find_executable(
    binary: &str,
    path_env: Option<&str>,
    extra_dirs: &[PathBuf],
) -> Option<PathBuf> {
    if binary.contains('/') {
        let path = PathBuf::from(binary);
        return is_executable(&path).then_some(path);
    }
    let mut dirs: Vec<PathBuf> = path_env
        .unwrap_or("")
        .split(':')
        .filter(|entry| !entry.is_empty())
        .map(PathBuf::from)
        .collect();
    dirs.extend(extra_dirs.iter().cloned());
    for dir in dirs {
        let candidate = dir.join(binary);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

pub fn common_bin_dirs() -> [PathBuf; 3] {
    [
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/bin"),
    ]
}

pub fn find_in_env(binary: &str) -> Option<PathBuf> {
    let path_env = std::env::var("PATH").ok();
    let extra = common_bin_dirs();
    find_executable(binary, path_env.as_deref(), &extra)
}

pub fn find_shell(shell_id: &str) -> Option<PathBuf> {
    if !SHELL_IDS.contains(&shell_id) {
        return None;
    }
    if darky_core::pty::android_guest_active() {
        return guest_shell_path(shell_id);
    }
    find_in_env(shell_id)
}

/// Palette key (`blue`, `purple`, ...) for a `darky-*` Starship palette.
pub fn palette_short(id: &str) -> &str {
    id.strip_prefix("darky-").unwrap_or(id)
}

/// Produce the new Starship config text for `palette`.
///
/// If the existing file already carries the Darky palette tables we only
/// rewrite the top-level `palette` key, keeping personal prompt tweaks.
/// Otherwise the shipped Darky template is used so every palette exists.
pub fn starship_config_with_palette(existing: Option<&str>, palette: &str) -> String {
    let template = set_starship_palette_line(STARSHIP_TEMPLATE, palette);
    let Some(text) = existing.filter(|text| !text.trim().is_empty()) else {
        return template;
    };
    if !text.contains(&format!("[palettes.{palette}]")) {
        return template;
    }
    let has_top_level_palette = text
        .lines()
        .take_while(|line| !line.trim_start().starts_with('['))
        .any(is_palette_assignment);
    if has_top_level_palette {
        return set_starship_palette_line(text, palette);
    }
    // Our palette tables are present but the top-level key was removed:
    // insert it before the first table header.
    let mut out = String::with_capacity(text.len() + 40);
    let mut inserted = false;
    for line in text.split_inclusive('\n') {
        if !inserted && line.trim_start().starts_with('[') {
            out.push_str(&format!("palette = \"{palette}\"\n\n"));
            inserted = true;
        }
        out.push_str(line);
    }
    if !inserted {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("palette = \"{palette}\"\n"));
    }
    out
}

fn is_palette_assignment(line: &str) -> bool {
    line.trim_start()
        .strip_prefix("palette")
        .is_some_and(|rest| rest.trim_start().starts_with('='))
}

fn set_starship_palette_line(text: &str, palette: &str) -> String {
    let replacement = format!("palette = \"{palette}\"");
    let mut replaced = false;
    let mut in_table = false;
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            if line.trim_start().starts_with('[') {
                in_table = true;
            }
            if !in_table && is_palette_assignment(line) {
                replaced = true;
                replacement.clone()
            } else {
                line.to_string()
            }
        })
        .collect();
    if !replaced {
        let pos = lines
            .iter()
            .position(|line| line.trim_start().starts_with('['))
            .unwrap_or(lines.len());
        if pos == 0 {
            lines.insert(0, replacement);
        } else {
            lines.insert(pos, String::new());
            lines.insert(pos + 1, replacement);
        }
    }
    lines.join("\n")
}

fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    // Follow dotfile symlinks so Stow/chezmoi/Nix-managed files keep their
    // symlink instead of being replaced by a regular file.
    let resolved;
    let path = if path.is_symlink() {
        resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        resolved.as_path()
    } else {
        path
    };
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("starship.toml");
    let tmp = path.with_file_name(format!("{name}.{}.darky-tmp", std::process::id()));
    {
        let mut file = fs::File::create(&tmp)
            .map_err(|err| format!("could not write {}: {err}", tmp.display()))?;
        file.write_all(content.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|err| format!("could not write {}: {err}", tmp.display()))?;
    }
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        format!("could not replace {}: {err}", path.display())
    })
}

pub fn starship_config_path() -> PathBuf {
    if darky_core::pty::android_guest_active() {
        if let Ok(home) = home_dir() {
            return home.join(".config/starship.toml");
        }
    }
    app_config::config_base().join("starship.toml")
}

/// Apply a Starship palette to `~/.config/starship.toml` atomically.
pub fn apply_starship_palette(path: &Path, palette: &str) -> Result<(), String> {
    if !STARSHIP_THEMES.contains(&palette) {
        return Err(format!("unknown Starship palette: {palette}"));
    }
    let existing = fs::read_to_string(path).ok();
    let next = starship_config_with_palette(existing.as_deref(), palette);
    if existing.as_deref() == Some(next.as_str()) {
        return Ok(());
    }
    if let Some(raw) = &existing {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("starship.toml");
        let backup = path.with_file_name(format!("{name}.darky-backup"));
        if !backup.exists() {
            let _ = fs::write(&backup, raw);
        }
    }
    write_atomic(path, &next)
}

// ─── Starship shell setup ───────────────────────────────────────────

fn home_dir() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set".to_string())
}

/// Map a shell path or basename to one of the supported shell ids.
pub fn shell_id_from_path(path: &str) -> Option<&'static str> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let name = Path::new(trimmed).file_name().and_then(|n| n.to_str())?;
    SHELL_IDS.iter().copied().find(|id| *id == name)
}

pub fn shell_rc_path(home: &Path, shell_id: &str) -> Option<PathBuf> {
    match shell_id {
        "bash" => Some(home.join(".bashrc")),
        "zsh" => Some(home.join(".zshrc")),
        "fish" => Some(home.join(".config/fish/config.fish")),
        _ => None,
    }
}

fn rc_path_with_config_base(home: &Path, shell_id: &str, config_base: &Path) -> Option<PathBuf> {
    match shell_id {
        "fish" => Some(config_base.join("fish/config.fish")),
        _ => shell_rc_path(home, shell_id),
    }
}

/// Whether any non-comment line contains `needle`.
fn has_active_line(text: &str, needle: &str) -> bool {
    text.lines()
        .map(str::trim_start)
        .filter(|line| !line.starts_with('#'))
        .any(|line| line.contains(needle))
}

pub fn starship_init_line(shell_id: &str) -> Option<&'static str> {
    match shell_id {
        "bash" => Some("eval \"$(starship init bash)\"  # Darky"),
        "zsh" => Some("eval \"$(starship init zsh)\"  # Darky"),
        "fish" => Some("starship init fish | source  # Darky"),
        _ => None,
    }
}

fn append_rc_line(text: &mut String, line: &str) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(line);
    text.push('\n');
}

/// Make sure `rc` loads Starship and can find a user-local binary.
/// Returns `true` when the file was changed.
pub fn ensure_starship_init(rc: &Path, shell_id: &str) -> Result<bool, String> {
    let init =
        starship_init_line(shell_id).ok_or_else(|| format!("unsupported shell: {shell_id}"))?;
    let existing = fs::read_to_string(rc).unwrap_or_default();
    let mut next = existing.clone();
    if !has_active_line(&next, ".local/bin") {
        let path_line = if shell_id == "fish" {
            "fish_add_path \"$HOME/.local/bin\"  # Darky"
        } else {
            "export PATH=\"$HOME/.local/bin:$PATH\"  # Darky"
        };
        append_rc_line(&mut next, path_line);
    }
    if !has_active_line(&next, "starship init") {
        append_rc_line(&mut next, init);
    }
    if next == existing && rc.exists() {
        return Ok(false);
    }
    write_atomic(rc, &next)?;
    Ok(true)
}

/// Enable Starship in the configured shell and the login shell (when they
/// differ). Returns the rc files that were created or changed.
pub fn enable_starship_for_shells(
    configured_shell: &str,
    login_shell: Option<&str>,
    home: &Path,
) -> Result<Vec<PathBuf>, String> {
    let mut ids: Vec<&'static str> = Vec::new();
    if let Some(id) = shell_id_from_path(configured_shell) {
        ids.push(id);
    }
    if let Some(login) = login_shell {
        if let Some(id) = shell_id_from_path(login) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    if ids.is_empty() {
        return Err("no supported shell found for Starship init".to_string());
    }
    let actual_home = home_dir().ok();
    let config_base = if darky_core::pty::android_guest_active() {
        home.join(".config")
    } else if actual_home.as_deref() == Some(home) {
        app_config::config_base()
    } else {
        home.join(".config")
    };
    let mut changed = Vec::new();
    for id in ids {
        let rc = rc_path_with_config_base(home, id, &config_base)
            .ok_or_else(|| format!("no rc file for shell: {id}"))?;
        if ensure_starship_init(&rc, id)? {
            changed.push(rc);
        }
    }
    Ok(changed)
}

fn android_guest_default_shell() -> Option<PathBuf> {
    if !darky_core::pty::android_guest_active() {
        return None;
    }
    let home = home_dir().ok()?;
    let link = home.join(".config/darky/shell");
    if let Ok(target) = fs::read_link(&link) {
        if shell_id_from_path(&target.to_string_lossy()).is_some() {
            let text = target.to_string_lossy().into_owned();
            if darky_core::pty::guest_to_host(&text).is_file() {
                return Some(PathBuf::from(text));
            }
            if let Some(name) = target.file_name().and_then(|name| name.to_str()) {
                for guest in [
                    format!("{}/bin/{name}", darky_core::pty::GUEST_PREFIX),
                    format!("/bin/{name}"),
                ] {
                    if darky_core::pty::guest_to_host(&guest).is_file() {
                        return Some(PathBuf::from(guest));
                    }
                }
            }
        }
    }
    for name in ["bash", "sh"] {
        for guest in [
            format!("{}/bin/{name}", darky_core::pty::GUEST_PREFIX),
            format!("/bin/{name}"),
        ] {
            if darky_core::pty::guest_to_host(&guest).is_file() {
                return Some(PathBuf::from(guest));
            }
        }
    }
    None
}

pub fn enable_starship_prompt(configured_shell: &str) -> Result<Vec<PathBuf>, String> {
    let home = home_dir()?;
    let configured =
        if configured_shell.trim().is_empty() && darky_core::pty::android_guest_active() {
            android_guest_default_shell()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            configured_shell.to_string()
        };
    let login = std::env::var("SHELL").ok();
    enable_starship_for_shells(&configured, login.as_deref(), &home)
}

/// Locate the Starship binary on PATH, in common system dirs, or in
/// `~/.local/bin`.
pub fn find_starship_in(path_env: Option<&str>, home: Option<&Path>) -> Option<PathBuf> {
    let mut extra = common_bin_dirs().to_vec();
    if let Some(home) = home {
        extra.push(home.join(".local/bin"));
    }
    find_executable("starship", path_env, &extra)
}

pub fn find_starship() -> Option<PathBuf> {
    if darky_core::pty::android_guest_active() {
        for guest in [
            format!("{}/.local/bin/starship", darky_core::pty::GUEST_HOME),
            format!("{}/bin/starship", darky_core::pty::GUEST_PREFIX),
            "/usr/local/bin/starship".to_string(),
        ] {
            let host = darky_core::pty::guest_to_host(&guest);
            if is_executable(&host) {
                return Some(PathBuf::from(guest));
            }
        }
        return None;
    }
    let path_env = std::env::var("PATH").ok();
    let home = home_dir().ok();
    find_starship_in(path_env.as_deref(), home.as_deref())
}

fn starship_release_arch(machine: &str) -> Option<&'static str> {
    match machine.trim() {
        "x86_64" | "amd64" => Some("x86_64-unknown-linux-musl"),
        "aarch64" | "arm64" => Some("aarch64-unknown-linux-musl"),
        "armv7l" | "armv7" => Some("armv7-unknown-linux-gnueabihf"),
        _ => None,
    }
}

pub fn starship_release_url(machine: &str) -> Option<String> {
    let arch = starship_release_arch(machine)?;
    Some(format!(
        "https://github.com/starship/starship/releases/latest/download/starship-{arch}.tar.gz"
    ))
}

pub const STARSHIP_PINNED_VERSION: &str = "1.28.0";
const STARSHIP_PINNED_AARCH64_ASSET: &str = "aarch64-unknown-linux-musl";
const STARSHIP_PINNED_AARCH64_SHA256: &str =
    "d29296faadd11db877086492dca0a3e8bb042ddaf9c3501323102a35ea20a499";
const STARSHIP_PINNED_X86_64_ASSET: &str = "x86_64-unknown-linux-musl";
const STARSHIP_PINNED_X86_64_SHA256: &str =
    "fbb1a6b10f148b0cc7a174601430d0f29b80df2a115f2ab2cfc3b1c744df0e04";

fn starship_pinned_url(asset: &str) -> String {
    format!(
        "https://github.com/starship/starship/releases/download/v{STARSHIP_PINNED_VERSION}/starship-{asset}.tar.gz"
    )
}

/// Pinned official Starship release for the Android guest architectures.
pub fn starship_pinned_release(machine: &str) -> Option<(String, &'static str)> {
    match machine.trim() {
        "aarch64" | "arm64" => Some((
            starship_pinned_url(STARSHIP_PINNED_AARCH64_ASSET),
            STARSHIP_PINNED_AARCH64_SHA256,
        )),
        "x86_64" | "amd64" => Some((
            starship_pinned_url(STARSHIP_PINNED_X86_64_ASSET),
            STARSHIP_PINNED_X86_64_SHA256,
        )),
        _ => None,
    }
}

/// Create a private (0700) staging directory under `~/.cache/darky` instead
/// of a predictable world-writable `/tmp` path.
fn private_staging_dir(tag: &str) -> Result<PathBuf, String> {
    let home = home_dir()?;
    let base = home.join(".cache/darky");
    fs::create_dir_all(&base)
        .map_err(|err| format!("could not create {}: {err}", base.display()))?;
    let _ = fs::set_permissions(&base, fs::Permissions::from_mode(0o700));
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = base.join(format!("{tag}-{}-{nanos}", std::process::id()));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|err| format!("could not create {}: {err}", dir.display()))?;
    Ok(dir)
}

/// Download the official Starship release into `~/.local/bin` without
/// requiring administrator rights.
pub fn install_starship_local() -> Result<PathBuf, String> {
    if let Some(existing) = find_starship() {
        return Ok(existing);
    }
    let home = home_dir()?;
    if darky_core::pty::android_guest_active() {
        return install_starship_android_guest(&home);
    }
    let machine = Command::new("uname")
        .arg("-m")
        .output()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| std::env::consts::ARCH.to_string());
    let url = starship_release_url(&machine)
        .ok_or_else(|| format!("unsupported architecture for Starship: {machine}"))?;
    let curl = find_in_env("curl").ok_or_else(|| "curl is not installed".to_string())?;
    let tar = find_in_env("tar").ok_or_else(|| "tar is not installed".to_string())?;
    let tmp = private_staging_dir("starship")?;
    let result = (|| -> Result<PathBuf, String> {
        let archive = tmp.join("starship.tar.gz");
        let output = Command::new(&curl)
            .args(["-fsSL", "--connect-timeout", "20", "--max-time", "180"])
            .arg(&url)
            .arg("-o")
            .arg(&archive)
            .output()
            .map_err(|err| format!("could not run curl: {err}"))?;
        if !output.status.success() {
            return Err(format!(
                "could not download Starship: {}",
                short_error(&output)
            ));
        }
        let output = Command::new(&tar)
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&tmp)
            .output()
            .map_err(|err| format!("could not run tar: {err}"))?;
        if !output.status.success() {
            return Err(format!(
                "could not unpack Starship: {}",
                short_error(&output)
            ));
        }
        let binary = tmp.join("starship");
        if !binary.is_file() {
            return Err("the Starship archive did not contain a binary".to_string());
        }
        let dest = home.join(".local/bin/starship");
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
        }
        let staged = dest.with_file_name(format!(".starship.{}.tmp", std::process::id()));
        let _ = fs::remove_file(&staged);
        let staged_result = (|| -> Result<(), String> {
            fs::copy(&binary, &staged)
                .map_err(|err| format!("could not write {}: {err}", staged.display()))?;
            fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))
                .map_err(|err| format!("could not mark {} executable: {err}", staged.display()))?;
            let check = Command::new(&staged)
                .arg("--version")
                .output()
                .map_err(|err| format!("could not run Starship: {err}"))?;
            if !check.status.success() {
                return Err(format!("Starship did not start: {}", short_error(&check)));
            }
            fs::rename(&staged, &dest)
                .map_err(|err| format!("could not install {}: {err}", dest.display()))?;
            Ok(())
        })();
        if let Err(err) = staged_result {
            let _ = fs::remove_file(&staged);
            return Err(err);
        }
        Ok(dest)
    })();
    let _ = fs::remove_dir_all(&tmp);
    result
}

/// Install the pinned official Starship release into the guest-visible
/// `$HOME/.local/bin/starship` using the guest's curl/tar/sha256sum. The
/// binary is downloaded and verified inside proot, then copied atomically
/// into the host home bind.
fn install_starship_android_guest(home: &Path) -> Result<PathBuf, String> {
    let machine = std::env::consts::ARCH;
    let (url, expected_sha) = starship_pinned_release(machine)
        .ok_or_else(|| format!("unsupported architecture for Starship: {machine}"))?;
    let tmp_host = private_staging_dir("starship")?;
    let guest_tmp = darky_core::pty::host_to_guest(&tmp_host);
    if !guest_tmp.starts_with('/') {
        let _ = fs::remove_dir_all(&tmp_host);
        return Err("could not map Starship staging directory into the guest".to_string());
    }
    let guest_archive = format!("{guest_tmp}/starship.tar.gz");
    let guest_binary = format!("{guest_tmp}/starship");
    let result = (|| -> Result<PathBuf, String> {
        let curl = guest_bin_path("curl");
        let download = darky_core::pty::run_android_guest(&[
            curl.to_string_lossy().into_owned(),
            "-fsSL".to_string(),
            "--connect-timeout".to_string(),
            "20".to_string(),
            "--max-time".to_string(),
            "180".to_string(),
            url.clone(),
            "-o".to_string(),
            guest_archive.clone(),
        ])?;
        if !download.status.success() {
            return Err(format!(
                "could not download Starship: {}",
                short_error(&download)
            ));
        }

        let sha256sum = guest_bin_path("sha256sum");
        let checksum = darky_core::pty::run_android_guest(&[
            sha256sum.to_string_lossy().into_owned(),
            guest_archive.clone(),
        ])?;
        if !checksum.status.success() {
            return Err(format!(
                "could not checksum Starship: {}",
                short_error(&checksum)
            ));
        }
        let actual_sha = String::from_utf8_lossy(&checksum.stdout)
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if actual_sha != expected_sha.to_ascii_lowercase() {
            return Err(format!(
                "Starship checksum mismatch: expected {expected_sha}, got {actual_sha}"
            ));
        }

        let tar = guest_bin_path("tar");
        let unpack = darky_core::pty::run_android_guest(&[
            tar.to_string_lossy().into_owned(),
            "-xzf".to_string(),
            guest_archive.clone(),
            "-C".to_string(),
            guest_tmp.clone(),
        ])?;
        if !unpack.status.success() {
            return Err(format!(
                "could not unpack Starship: {}",
                short_error(&unpack)
            ));
        }
        let source = tmp_host.join("starship");
        let metadata = fs::symlink_metadata(&source)
            .map_err(|err| format!("the Starship archive did not contain a binary: {err}"))?;
        if !metadata.file_type().is_file() {
            return Err("the Starship archive entry is not a regular binary".to_string());
        }

        let check =
            darky_core::pty::run_android_guest(&[guest_binary.clone(), "--version".to_string()])?;
        if !check.status.success() {
            return Err(format!("Starship did not start: {}", short_error(&check)));
        }

        let dest = home.join(".local/bin/starship");
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
        }
        let staged = dest.with_file_name(format!(".starship.{}.tmp", std::process::id()));
        let _ = fs::remove_file(&staged);
        let staged_result = (|| -> Result<(), String> {
            fs::copy(&source, &staged)
                .map_err(|err| format!("could not write {}: {err}", staged.display()))?;
            fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))
                .map_err(|err| format!("could not mark {} executable: {err}", staged.display()))?;
            fs::rename(&staged, &dest)
                .map_err(|err| format!("could not install {}: {err}", dest.display()))?;
            Ok(())
        })();
        if let Err(err) = staged_result {
            let _ = fs::remove_file(&staged);
            return Err(err);
        }
        Ok(dest)
    })();
    let _ = fs::remove_dir_all(&tmp_host);
    result
}

// ─── Shell installation ─────────────────────────────────────────────

pub fn manager_from_os_release(text: &str) -> Option<&'static str> {
    let mut id = String::new();
    let mut like = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("ID=") {
            id = value.trim_matches('"').to_ascii_lowercase();
        } else if let Some(value) = line.strip_prefix("ID_LIKE=") {
            like = value.trim_matches('"').to_ascii_lowercase();
        }
    }
    let tokens: Vec<&str> = id
        .split_whitespace()
        .chain(like.split_whitespace())
        .collect();
    for token in tokens {
        let manager = match token {
            "fedora" | "rhel" | "centos" | "rocky" | "almalinux" | "ol" => Some("dnf"),
            "debian" | "ubuntu" | "linuxmint" | "pop" | "kali" | "raspbian" => Some("apt-get"),
            "arch" | "manjaro" | "endeavouros" | "garuda" => Some("pacman"),
            "opensuse" | "opensuse-leap" | "opensuse-tumbleweed" | "suse" | "sles" => {
                Some("zypper")
            }
            "alpine" => Some("apk"),
            "gentoo" | "funtoo" => Some("emerge"),
            "void" => Some("xbps-install"),
            "solus" => Some("eopkg"),
            _ => None,
        };
        if manager.is_some() {
            return manager;
        }
    }
    None
}

pub fn package_install_args(manager: &str, shell: &str) -> Option<Vec<String>> {
    if !SHELL_IDS.contains(&shell) {
        return None;
    }
    let args: &[&str] = match manager {
        "dnf" => &["install", "-y", shell],
        "pacman" => &["-S", "--needed", "--noconfirm", shell],
        "apt-get" => &["install", "-y", shell],
        "zypper" => &["--non-interactive", "install", shell],
        "apk" => &["add", shell],
        "emerge" => &[shell],
        "xbps-install" => &["-y", shell],
        "eopkg" => &["install", "-y", shell],
        _ => return None,
    };
    Some(args.iter().map(|arg| arg.to_string()).collect())
}

fn detect_manager() -> Option<&'static str> {
    let os_release = std::env::var("DARKY_OS_RELEASE")
        .ok()
        .and_then(|path| fs::read_to_string(path).ok())
        .or_else(|| fs::read_to_string("/etc/os-release").ok())
        .unwrap_or_default();
    if let Some(manager) = manager_from_os_release(&os_release) {
        return Some(manager);
    }
    [
        "dnf",
        "apt-get",
        "pacman",
        "zypper",
        "apk",
        "emerge",
        "xbps-install",
        "eopkg",
    ]
    .into_iter()
    .find(|manager| find_in_env(manager).is_some())
}

fn is_root() -> bool {
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim() == "0")
        .unwrap_or(false)
}

/// Build the elevated package-manager command. Returns the command and the
/// program display name for error messages.
fn shell_install_command(shell: &str) -> Result<Command, String> {
    let manager =
        detect_manager().ok_or_else(|| "no supported package manager found".to_string())?;
    let args = package_install_args(manager, shell)
        .ok_or_else(|| format!("unsupported shell: {shell}"))?;
    let manager_path = find_in_env(manager)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| manager.to_string());
    let mut cmd = if is_root() {
        Command::new(&manager_path)
    } else if let Some(pkexec) = find_in_env("pkexec") {
        let mut c = Command::new(pkexec);
        c.arg(&manager_path);
        c
    } else if let Some(sudo) = find_in_env("sudo") {
        let mut c = Command::new(sudo);
        c.arg("-n");
        c.arg(&manager_path);
        c
    } else {
        return Err("no way to request administrator permission (pkexec/sudo missing)".into());
    };
    cmd.args(&args);
    if manager == "apt-get" {
        cmd.env("DEBIAN_FRONTEND", "noninteractive");
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(cmd)
}

fn short_error(output: &std::process::Output) -> String {
    let text = if output.stderr.is_empty() {
        String::from_utf8_lossy(&output.stdout).into_owned()
    } else {
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        format!("exit status {}", output.status)
    } else {
        trimmed
            .lines()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Install a shell package after the user granted permission. Returns the
/// installed shell path on success.
pub fn install_shell(shell: &str) -> Result<PathBuf, String> {
    if !SHELL_IDS.contains(&shell) {
        return Err(format!("unsupported shell: {shell}"));
    }
    if darky_core::pty::android_guest_active() {
        android_guest_apt_install(shell)?;
        if shell == "zsh" {
            ensure_guest_zsh_osc7()?;
        }
        return find_shell(shell)
            .ok_or_else(|| format!("{shell} was installed but could not be found"));
    }
    let mut cmd = shell_install_command(shell)?;
    let output = cmd
        .output()
        .map_err(|err| format!("could not run installer: {err}"))?;
    if !output.status.success() {
        return Err(short_error(&output));
    }
    if let Some(path) = find_shell(shell) {
        return Ok(path);
    }
    for dir in common_bin_dirs() {
        let candidate = dir.join(shell);
        if is_executable(&candidate) {
            return Ok(candidate);
        }
    }
    Err(format!("{shell} was installed but could not be found"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "darky-app-integrations-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn starship_palette_rewrites_only_palette_line() {
        let text = starship_config_with_palette(None, "darky-purple");
        assert!(text.contains("palette = \"darky-purple\""));
        assert!(!text.contains("palette = \"darky-blue\""));
        assert!(text.contains("[palettes.darky-purple]"));
        let custom = format!("{text}\n[custom]\nkey = \"value\"\n");
        let again = starship_config_with_palette(Some(&custom), "darky-green");
        assert!(again.contains("palette = \"darky-green\""));
        assert!(again.contains("[custom]"));
        assert!(again.contains("key = \"value\""));
    }

    #[test]
    fn starship_palette_inserts_missing_key_and_upgrades_old_config() {
        let with_tables = "[palettes.darky-blue]\nprimary = \"#fff\"\n";
        let fixed = starship_config_with_palette(Some(with_tables), "darky-orange");
        assert!(fixed.contains("palette = \"darky-orange\""));
        assert!(fixed.contains("[palettes.darky-orange]"));
        assert!(fixed.contains("[palettes.darky-blue]"));
        // Old configuration without the Darky palettes falls back to the template.
        let old = "add_newline = true\npalette = \"darky\"\n";
        let upgraded = starship_config_with_palette(Some(old), "darky-green");
        assert!(upgraded.contains("palette = \"darky-green\""));
        assert!(upgraded.contains("[palettes.darky-green]"));
        assert!(!upgraded.contains("palette = \"darky\""));
    }

    #[test]
    fn apply_starship_palette_writes_atomically_with_backup() {
        let dir = temp_dir("starship-apply");
        let path = dir.join("starship.toml");
        let original = starship_config_with_palette(None, "darky-blue");
        fs::write(&path, &original).unwrap();
        apply_starship_palette(&path, "darky-orange").unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("palette = \"darky-orange\""));
        assert_eq!(
            fs::read_to_string(dir.join("starship.toml.darky-backup")).unwrap(),
            original
        );
        assert!(!dir
            .join(format!("starship.toml.{}.darky-tmp", std::process::id()))
            .exists());
        assert!(apply_starship_palette(&path, "bogus").is_err());
        let missing = dir.join("fresh/starship.toml");
        apply_starship_palette(&missing, "darky-blue").unwrap();
        assert!(missing.is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shell_id_maps_paths_and_system() {
        assert_eq!(shell_id_from_config(""), Some("system"));
        assert_eq!(shell_id_from_config("   "), Some("system"));
        assert_eq!(shell_id_from_config("/usr/bin/fish"), Some("fish"));
        assert_eq!(shell_id_from_config("zsh"), Some("zsh"));
        assert_eq!(shell_id_from_config("/opt/bin/bash"), Some("bash"));
        assert_eq!(shell_id_from_config("/opt/bin/tcsh"), None);
    }

    #[test]
    fn executable_search_respects_path_order_and_permissions() {
        let dir = temp_dir("find-exe");
        let first = dir.join("first");
        let second = dir.join("second");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let non_exec = second.join("fish");
        fs::write(&non_exec, "#!/bin/sh\n").unwrap();
        let path_env = format!("{}:{}", first.display(), second.display());
        assert_eq!(find_executable("fish", Some(&path_env), &[]), None);
        let exec = second.join("fish");
        fs::write(&exec, "#!/bin/sh\n").unwrap();
        let mut perms = fs::metadata(&exec).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&exec, perms).unwrap();
        assert_eq!(
            find_executable("fish", Some(&path_env), &[]),
            Some(exec.clone())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_or_unsupported_shells_are_reported_without_installing() {
        assert_eq!(SHELL_IDS, ["bash", "zsh", "fish"]);
        assert_eq!(find_executable("darky-no-such-shell", Some(""), &[]), None);
        assert_eq!(find_shell("sh"), None);
        assert_eq!(find_shell("bash; rm -rf /"), None);
        // Unsupported names are rejected before any package manager is touched.
        assert!(install_shell("sh").is_err());
        assert!(install_shell("bash; rm -rf /").is_err());
    }

    #[test]
    fn every_starship_palette_exists_in_the_shipped_template() {
        for palette in STARSHIP_THEMES {
            assert!(
                STARSHIP_TEMPLATE.contains(&format!("[palettes.{palette}]")),
                "missing table for {palette}"
            );
            let text = starship_config_with_palette(None, palette);
            assert!(text.contains(&format!("palette = \"{palette}\"")));
            assert_eq!(
                text.matches("\npalette = ").count() + usize::from(text.starts_with("palette = ")),
                1,
                "exactly one top-level palette for {palette}"
            );
        }
    }

    #[test]
    fn shell_rc_paths_and_starship_init_lines_cover_supported_shells() {
        let home = Path::new("/tmp/example-home");
        assert_eq!(shell_rc_path(home, "bash"), Some(home.join(".bashrc")));
        assert_eq!(shell_rc_path(home, "zsh"), Some(home.join(".zshrc")));
        assert_eq!(
            shell_rc_path(home, "fish"),
            Some(home.join(".config/fish/config.fish"))
        );
        assert_eq!(shell_rc_path(home, "sh"), None);
        assert_eq!(shell_id_from_path("/usr/bin/zsh"), Some("zsh"));
        assert_eq!(shell_id_from_path("fish"), Some("fish"));
        assert_eq!(shell_id_from_path(""), None);
        assert_eq!(shell_id_from_path("/bin/tcsh"), None);
        assert_eq!(
            starship_init_line("zsh"),
            Some("eval \"$(starship init zsh)\"  # Darky")
        );
        assert_eq!(
            starship_init_line("fish"),
            Some("starship init fish | source  # Darky")
        );
        assert_eq!(starship_init_line("tcsh"), None);
    }

    #[test]
    fn ensure_starship_init_appends_path_and_init_once() {
        let dir = temp_dir("starship-rc");
        let zshrc = dir.join(".zshrc");
        fs::write(&zshrc, "export EDITOR=nano").unwrap();
        assert!(ensure_starship_init(&zshrc, "zsh").unwrap());
        let first = fs::read_to_string(&zshrc).unwrap();
        assert!(first.contains("export EDITOR=nano\n"));
        assert!(first.contains("export PATH=\"$HOME/.local/bin:$PATH\"  # Darky"));
        assert!(first.contains("eval \"$(starship init zsh)\"  # Darky"));
        assert!(!ensure_starship_init(&zshrc, "zsh").unwrap());
        assert_eq!(fs::read_to_string(&zshrc).unwrap(), first);

        let fish = dir.join(".config/fish/config.fish");
        assert!(ensure_starship_init(&fish, "fish").unwrap());
        let fish_text = fs::read_to_string(&fish).unwrap();
        assert!(fish_text.contains("fish_add_path \"$HOME/.local/bin\"  # Darky"));
        assert!(fish_text.contains("starship init fish | source  # Darky"));
        assert!(ensure_starship_init(&fish, "fish").is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn enable_starship_updates_configured_and_login_shells() {
        let dir = temp_dir("starship-enable");
        fs::create_dir_all(dir.join(".config/fish")).unwrap();
        fs::write(dir.join(".config/fish/config.fish"), "# fish\n").unwrap();
        fs::write(dir.join(".zshrc"), "# zsh\n").unwrap();
        let changed =
            enable_starship_for_shells("/usr/bin/fish", Some("/usr/bin/zsh"), &dir).unwrap();
        assert_eq!(changed.len(), 2);
        assert!(fs::read_to_string(dir.join(".config/fish/config.fish"))
            .unwrap()
            .contains("starship init fish | source  # Darky"));
        assert!(fs::read_to_string(dir.join(".zshrc"))
            .unwrap()
            .contains("starship init zsh"));
        // Same shell twice keeps one set of lines.
        let changed =
            enable_starship_for_shells("/usr/bin/zsh", Some("/usr/bin/zsh"), &dir).unwrap();
        assert!(changed.is_empty());
        assert!(enable_starship_for_shells("", None, &dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn starship_pinned_release_has_verified_guest_checksums() {
        let (arm_url, arm_sha) = starship_pinned_release("aarch64").unwrap();
        assert_eq!(
            arm_url,
            "https://github.com/starship/starship/releases/download/v1.28.0/starship-aarch64-unknown-linux-musl.tar.gz"
        );
        assert_eq!(arm_sha.len(), 64);
        assert!(arm_sha.starts_with("d29296fa"));
        let (x86_url, x86_sha) = starship_pinned_release("x86_64").unwrap();
        assert_eq!(
            x86_url,
            "https://github.com/starship/starship/releases/download/v1.28.0/starship-x86_64-unknown-linux-musl.tar.gz"
        );
        assert_eq!(x86_sha.len(), 64);
        assert!(x86_sha.starts_with("fbb1a6b1"));
        assert!(starship_pinned_release("riscv64").is_none());
        assert_eq!(starship_pinned_release("arm64"), Some((arm_url, arm_sha)));
    }

    #[test]
    fn starship_release_url_maps_supported_arches() {
        assert_eq!(
            starship_release_url("x86_64").unwrap(),
            "https://github.com/starship/starship/releases/latest/download/starship-x86_64-unknown-linux-musl.tar.gz"
        );
        assert!(starship_release_url("aarch64")
            .unwrap()
            .contains("aarch64-unknown-linux-musl"));
        assert!(starship_release_url("armv7l").is_some());
        assert!(starship_release_url("riscv64").is_none());
    }

    #[test]
    fn find_starship_checks_user_local_bin() {
        let dir = temp_dir("starship-find");
        let bin_dir = dir.join(".local/bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let starship = bin_dir.join("starship");
        fs::write(&starship, "#!/bin/sh\nexit 0\n").unwrap();
        let mut perms = fs::metadata(&starship).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&starship, perms).unwrap();
        assert_eq!(
            find_starship_in(Some(""), Some(&dir)),
            Some(starship.clone())
        );
        assert_eq!(
            find_starship_in(Some(""), Some(&dir.join("empty-home"))),
            None
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_manager_mapping_covers_common_distros() {
        assert_eq!(
            manager_from_os_release("ID=fedora\nVERSION_ID=45\n"),
            Some("dnf")
        );
        assert_eq!(
            manager_from_os_release("ID=ubuntu\nID_LIKE=debian\n"),
            Some("apt-get")
        );
        assert_eq!(
            manager_from_os_release("ID=endeavouros\nID_LIKE=arch\n"),
            Some("pacman")
        );
        assert_eq!(
            manager_from_os_release("ID=\"opensuse-tumbleweed\"\n"),
            Some("zypper")
        );
        assert_eq!(manager_from_os_release("ID=unknown\n"), None);
        assert_eq!(
            package_install_args("dnf", "zsh").unwrap(),
            vec!["install", "-y", "zsh"]
        );
        assert_eq!(
            package_install_args("pacman", "fish").unwrap(),
            vec!["-S", "--needed", "--noconfirm", "fish"]
        );
        assert!(package_install_args("dnf", "sh").is_none());
        assert_eq!(palette_short("darky-blue-light"), "blue-light");
    }

    #[test]
    fn starship_palette_upgrades_when_target_table_missing() {
        let old = "[palettes.darky-blue]\nprimary = \"#fff\"\n";
        let fixed = starship_config_with_palette(Some(old), "darky-teal");
        assert!(fixed.contains("palette = \"darky-teal\""));
        assert!(fixed.contains("[palettes.darky-teal]"));
    }

    #[test]
    fn starship_no_space_palette_is_replaced_once() {
        let text =
            STARSHIP_TEMPLATE.replacen("palette = \"darky-blue\"", "palette=\"darky-blue\"", 1);
        let fixed = starship_config_with_palette(Some(&text), "darky-rose");
        assert_eq!(
            fixed.matches("\npalette = ").count() + usize::from(fixed.starts_with("palette = ")),
            1
        );
        assert!(fixed.contains("palette = \"darky-rose\""));
        assert!(!fixed.contains("palette=\"darky-blue\""));
    }

    #[test]
    fn commented_starship_init_does_not_block_setup() {
        let dir = temp_dir("starship-commented");
        let rc = dir.join(".bashrc");
        fs::write(
            &rc,
            "# eval \"$(starship init bash)\"\n# export PATH=\"$HOME/.local/bin:$PATH\"\n",
        )
        .unwrap();
        assert!(ensure_starship_init(&rc, "bash").unwrap());
        let text = fs::read_to_string(&rc).unwrap();
        assert!(text.contains("eval \"$(starship init bash)\"  # Darky"));
        assert!(text.contains("export PATH=\"$HOME/.local/bin:$PATH\"  # Darky"));
        let _ = fs::remove_dir_all(&dir);
    }
}
