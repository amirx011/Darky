//! Shell selection helpers and Starship palette syncing.
//!
//! These live inside the app so the settings panel can switch shells (with
//! an explicit, permission-gated install flow) and rewrite the Starship
//! palette without shelling out to the legacy installer.

use darky_core::config as app_config;
use darky_render::theme::STARSHIP_THEMES;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
    find_executable(binary, path_env.as_deref(), &common_bin_dirs())
}

pub fn find_shell(shell_id: &str) -> Option<PathBuf> {
    if !SHELL_IDS.contains(&shell_id) {
        return None;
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
    if !text.contains("[palettes.darky-blue]") {
        return template;
    }
    if text
        .lines()
        .any(|line| line.trim_start().starts_with("palette = "))
    {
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

fn set_starship_palette_line(text: &str, palette: &str) -> String {
    let replacement = format!("palette = \"{palette}\"");
    let mut replaced = false;
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            if line.trim_start().starts_with("palette = ") {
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
        lines.insert(pos, String::new());
        lines.insert(pos + 1, replacement);
    }
    lines.join("\n")
}

fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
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
        c.arg(&manager_path);
        c
    } else {
        return Err("no way to request administrator permission (pkexec/sudo missing)".into());
    };
    cmd.args(&args);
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
    Ok(PathBuf::from(format!("/usr/bin/{shell}")))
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
        assert!(fixed.starts_with("palette = \"darky-orange\""));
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
}
