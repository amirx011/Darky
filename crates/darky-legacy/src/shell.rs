//! Login-shell selection, shell rc integration, migration and cleanup.
//!
//! Ports the shell-related helpers from `legacy/install.sh` and the undo path
//! from `legacy/uninstall.sh`. The bash original kept everything in globals;
//! the Rust port carries the same values in [`ShellState`].

use crate::app;
use crate::distro;
use crate::palette::Palette;
use crate::theme;
use crate::writers;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Shared state that the bash script kept in `CHOSEN_SHELL`, `SHELL_RC`,
/// `PREV_SHELL_NAME`, `OLD_SHELL` and the matching migration flag.
#[derive(Clone, Debug, Default)]
pub struct ShellState {
    pub chosen_shell: String,
    pub shell_rc: Option<PathBuf>,
    pub prev_shell_name: String,
    /// `$SHELL` as seen by the installer (the process that launched us).
    pub prev_shell_path: String,
    pub migrated: bool,
    /// The passwd entry captured by `install_shell`, used by
    /// `login_shell_matches`.
    pub old_shell: String,
    /// Package manager name from `distro::detect_distro` (`pacman`, `apt`, …).
    pub manager: String,
    /// Mirrors `DARKY_NIX_SHELL_HINTED`.
    pub nix_shell_hinted: bool,
    /// Allow this run to call `chsh`/edit `/etc/shells`.
    ///
    /// `install_shell` turns this on; it stays off for a bare
    /// `apply_shell_default` call so unit tests and retheme-style runs can
    /// never change the machine's login shell.
    pub manage_login_shell: bool,
}

const ZOXIDE_GUARD_SUFFIX: &str = "  # Darky guard";
const ZOXIDE_GUARD_PREFIX: &str = "command -v zoxide >/dev/null 2>&1 && ";

fn user() -> String {
    // Resolve the account from the real effective uid via /proc + /etc/passwd
    // so an untrusted $USER cannot make sudo chsh target another account.
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        if let Some(euid) = status
            .lines()
            .find_map(|line| line.strip_prefix("Uid:"))
            .and_then(|rest| rest.split_whitespace().nth(1))
        {
            if let Ok(passwd) = fs::read_to_string("/etc/passwd") {
                for line in passwd.lines() {
                    let mut parts = line.split(':');
                    let name = parts.next().unwrap_or("");
                    let _password = parts.next();
                    let uid = parts.next().unwrap_or("");
                    if uid == euid && !name.is_empty() {
                        return name.to_string();
                    }
                }
            }
        }
    }
    let name = app::capture_trim("id", &["-un"]);
    if !name.is_empty() {
        return name;
    }
    app::env_nonempty("USER").unwrap_or_default()
}

/// `getent passwd "$USER" | cut -d: -f7`.
fn getent_shell() -> String {
    let account = user();
    let text = app::output_str("getent", &["passwd", &account]);
    text.lines()
        .next()
        .and_then(|line| line.split(':').nth(6))
        .unwrap_or("")
        .trim()
        .to_string()
}

fn basename(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

fn add_exec(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(perms.mode() | 0o111);
        let _ = fs::set_permissions(path, perms);
    }
}

fn touch(path: &Path) -> bool {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .is_ok()
}

fn append(path: &Path, line: &str) -> bool {
    app::append_line(path, line)
}

fn file_has_line(path: &Path, wanted: &str) -> bool {
    app::lines_of(path).iter().any(|line| line == wanted)
}

/// `echo "$value" | sudo tee -a <path> >/dev/null 2>&1`
fn sudo_tee_append(path: &str, value: &str) -> bool {
    let Ok(mut child) = Command::new("sudo")
        .args(["tee", "-a", path])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(format!("{value}\n").as_bytes());
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

// ─── Shell selection ──────────────────────────

const NIXOS_USERNAME_HINT: &str = "  (replace <username> with your login username)";

/// Static NixOS snippets use a placeholder instead of the current account
/// name so installer logs never contain local user identifiers.
fn nixos_shell_snippet(shell: &str) -> Option<&'static str> {
    match shell {
        "zsh" => Some("  users.users.<username>.shell = pkgs.zsh;"),
        "fish" => Some("  users.users.<username>.shell = pkgs.fish;"),
        "bash" => Some("  users.users.<username>.shell = pkgs.bash;"),
        _ => None,
    }
}

/// `set_login_shell`: chsh, or the configuration.nix equivalent on NixOS.
fn set_login_shell(state: &mut ShellState, shell: &str) -> bool {
    if state.manager == "nix" {
        let cur = getent_shell();
        if !cur.is_empty() && basename(&cur) == shell {
            app::success(&format!("{shell} is already your login shell."));
            return true;
        }
        if state.nix_shell_hinted {
            return true;
        }
        state.nix_shell_hinted = true;
        match shell {
            "zsh" => {
                app::info("NixOS: set the login shell in configuration.nix:");
                app::info("  programs.zsh.enable = true;");
                if let Some(snippet) = nixos_shell_snippet("zsh") {
                    app::info(snippet);
                    app::info(NIXOS_USERNAME_HINT);
                }
            }
            "fish" => {
                app::info("NixOS: set the login shell in configuration.nix:");
                app::info("  programs.fish.enable = true;");
                if let Some(snippet) = nixos_shell_snippet("fish") {
                    app::info(snippet);
                    app::info(NIXOS_USERNAME_HINT);
                }
            }
            _ => app::info("NixOS: bash is already the default login shell."),
        }
        app::info("Then run: sudo nixos-rebuild switch");
        return true;
    }

    let Some(shell_path) = app::which(shell) else {
        app::warn(&format!(
            "Could not locate the {shell} binary. Skipping login shell change."
        ));
        return false;
    };
    // Only allow root-owned, non-writable system shell binaries to be
    // whitelisted in /etc/shells and passed to sudo chsh.
    let resolved = fs::canonicalize(&shell_path).unwrap_or_else(|_| shell_path.clone());
    let trusted = fs::metadata(&resolved).ok().is_some_and(|meta| {
        meta.uid() == 0
            && meta.is_file()
            && meta.mode() & 0o022 == 0
            && [
                "/usr/bin",
                "/bin",
                "/usr/local/bin",
                "/usr/sbin",
                "/sbin",
                "/run/current-system/sw/bin",
            ]
            .iter()
            .any(|dir| resolved.starts_with(dir))
    });
    if !trusted {
        app::warn(&format!(
            "Refusing to use a non-system or writable shell binary: {}",
            resolved.display()
        ));
        return false;
    }
    let shell_path = resolved.to_string_lossy().into_owned();

    if !app::file_has_line(Path::new("/etc/shells"), &shell_path) {
        let _ = sudo_tee_append("/etc/shells", &shell_path);
    }

    let current = getent_shell();
    if current == shell_path {
        app::success(&format!("{shell} is already your login shell."));
        return true;
    }

    let account = user();
    if app::run_quiet("sudo", &["chsh", "-s", &shell_path, &account]) {
        app::success(&format!(
            "Default shell changed to {shell}. Takes effect on next login."
        ));
    } else {
        app::warn(&format!("chsh failed. Run manually: chsh -s {shell_path}"));
    }
    true
}

/// `prepare_shell_rc`: point `shell_rc` at the chosen rc, create it and take
/// the first pre-change snapshot when a shell switch will migrate settings.
fn prepare_shell_rc(state: &mut ShellState, shell: &str) {
    let rc = shell_rc_path(shell).unwrap_or_else(|| app::home().join(".bashrc"));
    if let Some(parent) = rc.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = touch(&rc);
    if !state.prev_shell_name.is_empty() && state.prev_shell_name != shell {
        app::backup_once(&rc);
    }
    state.shell_rc = Some(rc);
}

/// `login_shell_matches`: compare against the passwd entry, not `$SHELL`.
fn login_shell_matches(want: &str, state: &ShellState) -> bool {
    let mut cur = state.old_shell.clone();
    if !cur.is_empty() {
        cur = basename(&cur);
    }
    if cur.is_empty() {
        cur = state.prev_shell_name.clone();
    }
    cur == want
}

fn read_choice() -> String {
    let mut line = String::new();
    match io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => String::new(),
        Ok(_) => line.trim_end_matches(['\n', '\r']).to_string(),
    }
}

/// `install_shell`: Step 0, pick Bash/Zsh/Fish and make it the login shell.
pub fn install_shell(state: &mut ShellState, manager: &str) -> bool {
    state.manager = manager.to_string();
    state.manage_login_shell = true;

    println!();
    println!("{}━━━ Step 0: Shell ━━━{}", app::BOLD, app::RESET);
    println!();
    println!(
        "  {}Which shell do you want to use?{}",
        app::BOLD,
        app::RESET
    );
    println!("  {}1){} Zsh  (recommended)", app::CYAN, app::RESET);
    println!("  {}2){} Bash", app::CYAN, app::RESET);
    println!("  {}3){} Fish", app::CYAN, app::RESET);
    println!();

    loop {
        print!("{}  Enter choice [1/2/3]: {}", app::BOLD, app::RESET);
        let _ = io::stdout().flush();
        let answer = read_choice();
        match answer.as_str() {
            "1" => {
                state.chosen_shell = "zsh".into();
                break;
            }
            "2" => {
                state.chosen_shell = "bash".into();
                break;
            }
            "3" => {
                state.chosen_shell = "fish".into();
                break;
            }
            "" => break,
            _ => println!("  Please enter 1, 2 or 3."),
        }
    }

    if state.chosen_shell.is_empty() {
        state.chosen_shell = match current_shell_name().as_str() {
            "zsh" | "bash" | "fish" => current_shell_name(),
            _ => "bash".into(),
        };
        app::info(&format!(
            "No input — keeping your current shell ({}).",
            state.chosen_shell
        ));
    }

    // Capture the shell actually in use before chsh or ml4w is touched.
    state.prev_shell_name = current_shell_name();
    state.prev_shell_path = app::env_nonempty("SHELL").unwrap_or_default();

    state.old_shell = getent_shell();
    if !state.old_shell.is_empty() {
        let backup_dir = app::state_dir();
        let _ = fs::create_dir_all(&backup_dir);
        let saved = backup_dir.join("old-shell");
        let already_saved = fs::metadata(&saved).map(|m| m.len() > 0).unwrap_or(false);
        if !already_saved {
            let _ = app::write_atomic(&saved, &format!("{}\n", state.old_shell));
            app::info(&format!("Original shell saved: {}", state.old_shell));
        } else {
            app::info(&format!(
                "Original shell already saved: {}",
                app::read_lossy(&saved).trim_end_matches(['\n', '\r'])
            ));
        }
    }

    match state.chosen_shell.as_str() {
        "zsh" => {
            if !app::cmd_exists("zsh") {
                app::info("zsh is not installed. Installing...");
                if !distro::install_pkg_silent(&state.manager, "zsh") {
                    app::warn("zsh could not be installed — falling back to bash.");
                    state.chosen_shell = "bash".into();
                    prepare_shell_rc(state, "bash");
                    return true;
                }
            } else {
                app::success("zsh is already installed.");
            }
            if login_shell_matches("zsh", state) {
                app::success("zsh is already your default shell.");
            } else {
                set_login_shell(state, "zsh");
            }
            prepare_shell_rc(state, "zsh");
        }
        "fish" => {
            if !app::cmd_exists("fish") {
                app::info("fish is not installed. Installing...");
                if !distro::install_pkg_silent(&state.manager, "fish") {
                    app::warn("fish could not be installed — falling back to bash.");
                    state.chosen_shell = "bash".into();
                    prepare_shell_rc(state, "bash");
                    return true;
                }
            } else {
                app::success("fish is already installed.");
            }
            if login_shell_matches("fish", state) {
                app::success("fish is already your default shell.");
            } else {
                set_login_shell(state, "fish");
            }
            prepare_shell_rc(state, "fish");
        }
        _ => {
            if !app::cmd_exists("bash") {
                if !distro::install_pkg_silent(&state.manager, "bash") {
                    app::warn("bash could not be installed — continuing.");
                }
            } else {
                app::success("bash is already installed.");
            }
            if login_shell_matches("bash", state) {
                app::success("bash is already your default shell.");
            } else {
                set_login_shell(state, "bash");
            }
            prepare_shell_rc(state, "bash");
        }
    }
    true
}

// ─── Shell names and rc paths ─────────────────

pub fn shell_rc_path(shell: &str) -> Option<PathBuf> {
    match shell {
        "zsh" => Some(app::home().join(".zshrc")),
        "bash" => Some(app::home().join(".bashrc")),
        "fish" => Some(app::home().join(".config/fish/config.fish")),
        _ => None,
    }
}

pub fn shell_display_name(shell: &str) -> String {
    match shell {
        "zsh" => "Zsh".into(),
        "bash" => "Bash".into(),
        "fish" => "Fish".into(),
        other => other.to_string(),
    }
}

/// The shell name after a `-e <shell>` flag in an ml4w launcher line.
fn launcher_shell(line: &str) -> Option<&'static str> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'-' && bytes[i + 1] == b'e' {
            let mut j = i + 2;
            if j < bytes.len() && bytes[j].is_ascii_whitespace() {
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let rest = &line[j..];
                for name in ["bash", "zsh", "fish", "sh"] {
                    if rest.starts_with(name) {
                        return Some(name);
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// `current_shell_name`: passwd entry, `$SHELL`, then the ml4w launcher.
pub fn current_shell_name() -> String {
    let mut path = getent_shell();
    if path.is_empty() {
        path = app::env_nonempty("SHELL").unwrap_or_default();
    }

    let ml4w = app::home().join(".config/ml4w/settings/terminal.sh");
    if ml4w.is_file() {
        if let Some(first) = app::lines_of(&ml4w).first() {
            if let Some(name) = launcher_shell(first) {
                path = name.to_string();
            }
        }
    }

    if path.ends_with("zsh") {
        "zsh".into()
    } else if path.ends_with("fish") {
        "fish".into()
    } else if path.ends_with("bash") {
        "bash".into()
    } else {
        String::new()
    }
}

// ─── Apply the chosen shell ───────────────────

/// Remove a trailing ` -e <shell> ...` from an ml4w launcher line, then all
/// whitespace (the bash `sed` + `tr -d` pair).
fn strip_launcher_shell(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut cut = chars.len();
    let mut i = 0;
    'outer: while i < chars.len() {
        if chars[i].is_whitespace() {
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j + 1 < chars.len() && chars[j] == '-' && chars[j + 1] == 'e' {
                let mut k = j + 2;
                if k < chars.len() && chars[k].is_whitespace() {
                    while k < chars.len() && chars[k].is_whitespace() {
                        k += 1;
                    }
                    let rest: String = chars[k..].iter().collect();
                    for name in ["bash", "zsh", "fish", "sh"] {
                        if rest.starts_with(name) {
                            cut = i;
                            break 'outer;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    chars[..cut].iter().filter(|c| !c.is_whitespace()).collect()
}

fn is_bare_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// `apply_shell_default`: make the chosen shell effective now and persistent.
pub fn apply_shell_default(state: &mut ShellState) -> bool {
    let chosen = state.chosen_shell.clone();
    let binary = match chosen.as_str() {
        "zsh" => "zsh",
        "fish" => "fish",
        _ => "bash",
    };
    if !app::cmd_exists(binary) {
        app::warn(&format!(
            "Could not locate the {chosen} binary. Skipping shell setup."
        ));
        return true;
    }

    // The pre-change snapshot is the real answer; live detection is fallback.
    let mut prev_shell = state.prev_shell_name.clone();
    if prev_shell.is_empty() {
        prev_shell = current_shell_name();
    }

    // 1) Login shell. install_shell already did this; only retry when the live
    //    passwd entry still disagrees, and only when this run owns chsh.
    if state.manage_login_shell {
        let live_login = getent_shell();
        let live_name = if live_login.is_empty() {
            String::new()
        } else {
            basename(&live_login)
        };
        if live_login.is_empty() || live_name != chosen {
            set_login_shell(state, &chosen);
        }
    }

    // 2) ml4w terminal launcher.
    let ml4w = app::home().join(".config/ml4w/settings/terminal.sh");
    if ml4w.is_file() {
        let first = app::lines_of(&ml4w).first().cloned().unwrap_or_default();
        let base = strip_launcher_shell(&first);
        if is_bare_name(&base) {
            app::backup_once(&ml4w);
            if app::write_atomic(&ml4w, &format!("{base} -e {chosen}\n")) {
                add_exec(&ml4w);
                app::success(&format!("ml4w terminal launcher now starts {chosen}."));
            } else {
                app::warn(&format!("Could not update {}.", ml4w.display()));
            }
        } else {
            app::info("ml4w terminal.sh has custom flags — left unchanged.");
            app::info(&format!("To use {chosen}, set: {base} -e {chosen}"));
        }
    }

    // 3) ml4w bash loader bridge.
    let bridge = app::home().join(".config/bashrc/99-darky-shell");
    let bashrc_dir = app::home().join(".config/bashrc");
    if bashrc_dir.is_dir() && chosen != "bash" && prev_shell != chosen {
        let content = format!(
            "# Darky — start {chosen} instead of bash (generated)\n\
             if [ -z \"$DARKY_SHELL_BRIDGE\" ] && [ -t 1 ]; then\n\
             \x20   export DARKY_SHELL_BRIDGE=1\n\
             \x20   exec {chosen}\n\
             fi\n"
        );
        if app::write_atomic(&bridge, &content) {
            app::success(&format!("ml4w bash loader will hand over to {chosen}."));
        } else {
            app::warn(&format!("Could not write {}.", bridge.display()));
        }
    } else if bridge.is_file() {
        let _ = fs::remove_file(&bridge);
        app::success("Removed the old shell bridge.");
    }

    // 4) Make the new shell read the same starship/fastfetch setup.
    if chosen == "zsh" {
        let zshrc = app::home().join(".zshrc");
        if !zshrc.is_file() {
            let _ = touch(&zshrc);
        }
        if !app::file_contains(&zshrc, "starship init zsh") && app::cmd_exists("starship") {
            if !app::file_contains(&zshrc, ".local/bin") {
                let _ = append(&zshrc, "export PATH=\"$HOME/.local/bin:$PATH\"  # Darky");
            }
            if append(&zshrc, "eval \"$(starship init zsh)\"  # Darky") {
                app::success("Starship init added to ~/.zshrc.");
            } else {
                app::warn(&format!("Could not write to {}.", zshrc.display()));
            }
        }
        if writers::strip_fastfetch_startup(&zshrc) {
            app::success("Removed old fastfetch startup from ~/.zshrc.");
        }
    } else if chosen == "fish" && !writers::setup_fish(None) {
        app::warn("Step 'fish setup' did not finish cleanly — continuing with the rest.");
    }

    // 5) Carry personal settings across shells.
    if prev_shell.is_empty() {
        app::info("Could not detect your current shell. Skipping config migration.");
    } else if prev_shell == chosen {
        app::success(&format!(
            "You are already on {chosen} — nothing to migrate."
        ));
    } else {
        println!();
        println!("{}━━━ Shell config migration ━━━{}", app::BOLD, app::RESET);
        app::info(&format!(
            "Switching from {} to {}.",
            shell_display_name(&prev_shell),
            shell_display_name(&chosen)
        ));
        state.migrated = true;
        if !migrate_shell_config(&prev_shell, &chosen) {
            app::warn("Step 'shell migration' did not finish cleanly — continuing with the rest.");
        }
    }

    // 6) A stale zoxide init line would trigger command-not-found install
    //    prompts in every new terminal.
    if chosen == "zsh" || chosen == "bash" {
        if let Some(rc) = state.shell_rc.clone().or_else(|| shell_rc_path(&chosen)) {
            guard_stale_zoxide_init(&rc);
        }
    }
    true
}

// ─── Migration helpers ────────────────────────

/// Lines that are Darky-generated or shell-init boilerplate.
pub fn is_shell_boilerplate(line: &str) -> bool {
    if line.is_empty() {
        return true;
    }
    [
        "starship init",
        "config-startup.jsonc",
        "DARKY_SHELL_BRIDGE",
        "Darky —",
        "Darky -",
        "Darky]",
        "# Darky",
        "fastfetch",
    ]
    .iter()
    .any(|needle| line.contains(needle))
}

pub fn is_plain_comment(line: &str) -> bool {
    line.starts_with('#')
}

fn ident_prefix(s: &str) -> Option<(&str, &str)> {
    let mut chars = s.char_indices();
    let (_, first) = chars.next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    let mut end = first.len_utf8();
    for (i, c) in chars {
        if c.is_ascii_alphanumeric() || c == '_' {
            end = i + c.len_utf8();
        } else {
            break;
        }
    }
    Some((&s[..end], &s[end..]))
}

pub fn is_block_start(line: &str) -> bool {
    let t = line.trim_start();
    if let Some(rest) = t.strip_prefix("function") {
        if rest
            .chars()
            .next()
            .map(char::is_whitespace)
            .unwrap_or(false)
            && ident_prefix(rest.trim_start()).is_some()
        {
            return true;
        }
    }
    if let Some((_, rest)) = ident_prefix(t) {
        let after_name = rest.trim_start();
        if let Some(after_parens) = after_name.strip_prefix("()") {
            let tail = after_parens.trim_start();
            if let Some(body) = tail.strip_prefix('{') {
                if body.trim().is_empty() {
                    return true;
                }
            }
        }
        let after_plus = after_name.strip_prefix('+').unwrap_or(after_name);
        if let Some(body) = after_plus.strip_prefix("=(") {
            if body.trim().is_empty() {
                return true;
            }
        }
    }
    false
}

pub fn is_block_end(line: &str) -> bool {
    let t = line.trim_start();
    let Some(first) = t.chars().next() else {
        return false;
    };
    match first {
        '}' | ')' => {
            let rest = &t[1..];
            rest.trim().is_empty() || rest.trim_start().starts_with('#')
        }
        'e' => {
            if let Some(rest) = t.strip_prefix("end") {
                rest.trim().is_empty() || rest.trim_start().starts_with('#')
            } else {
                false
            }
        }
        _ => false,
    }
}

pub fn block_name_from_line(line: &str) -> Option<String> {
    let t = line.trim_start();
    if let Some(rest) = t.strip_prefix("function") {
        if rest
            .chars()
            .next()
            .map(char::is_whitespace)
            .unwrap_or(false)
        {
            if let Some((name, _)) = ident_prefix(rest.trim_start()) {
                return Some(name.to_string());
            }
        }
    }
    let (name, rest) = ident_prefix(t)?;
    let after_name = rest.trim_start();
    if after_name.starts_with("()") {
        return Some(name.to_string());
    }
    let after_plus = after_name.strip_prefix('+').unwrap_or(after_name);
    if after_plus.starts_with("=(") {
        return Some(name.to_string());
    }
    None
}

fn matches_definition(line: &str, name: &str) -> bool {
    let mut t = line.trim_start();
    if let Some(rest) = t.strip_prefix("function") {
        if rest
            .chars()
            .next()
            .map(char::is_whitespace)
            .unwrap_or(false)
        {
            t = rest.trim_start();
        }
    }
    if !t.starts_with(name) {
        return false;
    }
    let after_name = t[name.len()..].trim_start();
    if after_name.starts_with("()") {
        return true;
    }
    let after_plus = after_name.strip_prefix('+').unwrap_or(after_name);
    after_plus.starts_with("=(")
}

fn matches_function_name(line: &str, name: &str) -> bool {
    let t = line.trim_start();
    let Some(rest) = t.strip_prefix("function") else {
        return false;
    };
    if !rest
        .chars()
        .next()
        .map(char::is_whitespace)
        .unwrap_or(false)
    {
        return false;
    }
    let rest = rest.trim_start();
    if !rest.starts_with(name) {
        return false;
    }
    rest[name.len()..]
        .chars()
        .next()
        .map(char::is_whitespace)
        .unwrap_or(true)
}

pub fn block_defined_in(rc: &Path, name: &str) -> bool {
    app::lines_of(rc)
        .iter()
        .any(|line| matches_definition(line, name) || matches_function_name(line, name))
}

fn block_defined_in_lines(lines: &[String], name: &str) -> bool {
    lines
        .iter()
        .any(|line| matches_definition(line, name) || matches_function_name(line, name))
}

/// `$(cmd)` → `(cmd)`, like the bash `sed` conversion.
fn command_sub_to_fish(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("$(") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find(')') {
            Some(end) => {
                out.push('(');
                out.push_str(&after[..end]);
                out.push(')');
                rest = &after[end + 1..];
            }
            None => {
                out.push_str("$(");
                rest = after;
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `(cmd)` → `$(cmd)`, like the bash `sed` conversion.
fn command_sub_to_posix(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find('(') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find(')') {
            Some(end) => {
                out.push_str("$(");
                out.push_str(&after[..end]);
                out.push(')');
                rest = &after[end + 1..];
            }
            None => {
                out.push('(');
                rest = after;
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

fn is_quoted(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 2
        && ((bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\''))
}

pub fn bash_line_to_fish(line: &str) -> Option<String> {
    if let Some(rest) = line.strip_prefix("export ") {
        let (key, value) = rest.split_once('=')?;
        let value = command_sub_to_fish(value);
        return Some(format!("set -gx {key} {value}"));
    }
    if let Some(rest) = line.strip_prefix("alias ") {
        let (key, value) = rest.split_once('=')?;
        return Some(format!("alias {key} {value}"));
    }
    None
}

pub fn fish_line_to_posix(line: &str) -> Option<String> {
    if let Some(rest) = line.strip_prefix("set -gx ") {
        let (key, mut value) = match rest.find(' ') {
            Some(pos) => (&rest[..pos], rest[pos + 1..].to_string()),
            None => (rest, rest.to_string()),
        };
        value = command_sub_to_posix(&value);
        if !is_quoted(&value) && value.chars().any(char::is_whitespace) {
            value = format!("\"{value}\"");
        }
        return Some(format!("export {key}={value}"));
    }
    if let Some(rest) = line.strip_prefix("alias ") {
        let name_end = rest
            .char_indices()
            .find(|(_, c)| *c == ' ' || *c == '=')
            .map(|(i, _)| i)
            .unwrap_or(rest.len());
        let name = &rest[..name_end];
        let mut value = &rest[name_end..];
        value = value.strip_prefix('=').unwrap_or(value);
        value = value.strip_prefix(' ').unwrap_or(value);
        let value = if is_quoted(value) {
            &value[1..value.len() - 1]
        } else {
            value
        };
        if value.contains('\'') && !value.contains('"') {
            return Some(format!("alias {name}=\"{value}\""));
        }
        let escaped = value.replace('\'', "'\\''");
        return Some(format!("alias {name}='{escaped}'"));
    }
    None
}

// ─── Migrate personal config between shells ───

pub fn migrate_shell_config(from: &str, to: &str) -> bool {
    if from == to {
        app::success(&format!(
            "Already using {} — nothing to migrate.",
            shell_display_name(to)
        ));
        return true;
    }

    let (Some(from_rc), Some(to_rc)) = (shell_rc_path(from), shell_rc_path(to)) else {
        app::warn(&format!(
            "Unsupported shell pair: {from} -> {to}. Skipping migration."
        ));
        return true;
    };

    if from_rc == to_rc {
        app::warn("Source and destination are the same file. Skipping migration.");
        return true;
    }

    if !from_rc.is_file() {
        app::info(&format!(
            "No {from} config found at {}. Nothing to migrate.",
            from_rc.display()
        ));
        return true;
    }

    let source = app::lines_of(&from_rc);
    let candidates = source
        .iter()
        .filter(|line| !is_shell_boilerplate(line))
        .count();
    if candidates == 0 {
        app::info(&format!(
            "Nothing personal found in {}. Nothing to migrate.",
            from_rc.display()
        ));
        return true;
    }

    println!();
    app::info(&format!(
        "Found {candidates} personal line(s) in {}",
        from_rc.display()
    ));
    app::info("(aliases, environment variables, PATH changes, functions...)");
    println!();

    if !app::ask(&format!("  Copy your {from} settings into {to}?")) {
        app::warn(&format!("Skipped. Your {from} config was left untouched."));
        return true;
    }

    if let Some(parent) = to_rc.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = touch(&to_rc);
    app::backup_once(&to_rc);

    let mut to_lines = app::lines_of(&to_rc);
    let marker = format!("# ── Migrated from {from} by Darky ──");
    if !to_lines.iter().any(|line| line == &marker) {
        to_lines.push(String::new());
        to_lines.push(marker);
    }

    let mut moved = 0usize;
    let mut skipped = 0usize;
    let mut in_block = false;
    let mut block: Vec<String> = Vec::new();
    let mut block_name = String::new();

    for line in source {
        if in_block {
            block.push(line.clone());
            if is_block_end(&line) {
                in_block = false;
                if !block_name.is_empty() && block_defined_in_lines(&to_lines, &block_name) {
                    skipped += 1;
                } else if to == "fish" || from == "fish" {
                    let label = if block_name.is_empty() {
                        "block"
                    } else {
                        block_name.as_str()
                    };
                    to_lines.push(format!("# [Darky] needs manual port ({label}):"));
                    for block_line in &block {
                        to_lines.push(format!("#   {block_line}"));
                    }
                    moved += 1;
                } else {
                    to_lines.extend(block.iter().cloned());
                    moved += 1;
                }
                block.clear();
                block_name.clear();
            }
            continue;
        }

        if is_shell_boilerplate(&line) {
            continue;
        }

        if is_plain_comment(&line) {
            to_lines.push(line);
            moved += 1;
            continue;
        }

        if is_block_start(&line) {
            in_block = true;
            block_name = block_name_from_line(&line).unwrap_or_default();
            block.push(line);
            continue;
        }

        // grep -qF -- "$line": a substring match, not a whole-line match.
        if to_lines.iter().any(|existing| existing.contains(&line)) {
            skipped += 1;
            continue;
        }

        if to == "fish" {
            if let Some(converted) = bash_line_to_fish(&line) {
                to_lines.push(converted);
                moved += 1;
            } else {
                to_lines.push(format!("# [Darky] needs manual port: {line}"));
                skipped += 1;
            }
        } else if from == "fish" {
            if let Some(converted) = fish_line_to_posix(&line) {
                to_lines.push(converted);
                moved += 1;
            } else {
                to_lines.push(format!("# [Darky] needs manual port: {line}"));
                skipped += 1;
            }
        } else {
            to_lines.push(line);
            moved += 1;
        }
    }

    if !block.is_empty() {
        for block_line in &block {
            to_lines.push(format!("#   {block_line}"));
        }
        app::warn(&format!(
            "Unterminated block in {} — copied as a comment.",
            from_rc.display()
        ));
    }

    app::write_lines(&to_rc, &to_lines);
    app::success(&format!(
        "Migrated {moved} line(s) into {} ({skipped} skipped).",
        to_rc.display()
    ));
    app::info(&format!(
        "Backup of the previous file: {}.darky-backup",
        to_rc.display()
    ));

    ensure_ssh_gpg_agent(from, to, &to_rc);
    true
}

/// Re-attach ssh-agent/gpg-agent in a new shell session.
fn ensure_ssh_gpg_agent(from: &str, to: &str, to_rc: &Path) {
    let _ = from;
    let marker = "Darky — ssh/gpg agent";
    if app::file_contains(to_rc, marker) {
        return;
    }

    let mut has_keys = false;
    let ssh_dir = app::home().join(".ssh");
    if ssh_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(&ssh_dir) {
            has_keys = entries
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().starts_with("id_"));
        }
    }
    if !has_keys && app::home().join(".gnupg").is_dir() {
        has_keys = true;
    }
    if !has_keys {
        return;
    }

    let mut lines = app::lines_of(to_rc);
    lines.push(String::new());
    lines.push(format!("# {marker}"));
    if to == "fish" {
        lines.push("if not set -q SSH_AUTH_SOCK".into());
        lines.push(
            "    set -gx SSH_AUTH_SOCK (gpgconf --list-dirs agent-ssh-socket 2>/dev/null)".into(),
        );
        lines.push("end".into());
    } else {
        lines.push(
            "if [ -z \"$SSH_AUTH_SOCK\" ] && command -v gpgconf >/dev/null 2>&1; then".into(),
        );
        lines.push(
            "    export SSH_AUTH_SOCK=\"$(gpgconf --list-dirs agent-ssh-socket 2>/dev/null)\""
                .into(),
        );
        lines.push("fi".into());
        lines.push(
            "if [ -z \"$SSH_AUTH_SOCK\" ] && command -v ssh-agent >/dev/null 2>&1; then".into(),
        );
        lines.push("    eval \"$(ssh-agent -s)\" >/dev/null 2>&1".into());
        lines.push("fi".into());
    }
    app::write_lines(to_rc, &lines);
    app::success(&format!(
        "ssh/gpg agent re-attach added to {}.",
        to_rc.display()
    ));
}

// ─── Zoxide guard ─────────────────────────────

fn split_indent(line: &str) -> (usize, &str) {
    match line.char_indices().find(|(_, c)| !c.is_whitespace()) {
        Some((idx, _)) => (idx, &line[idx..]),
        None => (line.len(), ""),
    }
}

fn skip_required_whitespace(s: &str) -> Option<&str> {
    if s.chars().next().map(char::is_whitespace).unwrap_or(false) {
        Some(s.trim_start())
    } else {
        None
    }
}

fn tail_is_blank_or_comment(tail: &str) -> bool {
    let trimmed = tail.trim_start();
    trimmed.is_empty() || trimmed.starts_with('#')
}

/// Matches the bash ERE for an unguarded zoxide init line.
fn is_zoxide_init_line(line: &str) -> bool {
    let (_, rest) = split_indent(line);

    if let Some(after) = rest.strip_prefix("eval") {
        let Some(after) = skip_required_whitespace(after) else {
            return false;
        };
        let Some(body) = after.strip_prefix("\"$(zoxide") else {
            return false;
        };
        let Some(body) = skip_required_whitespace(body) else {
            return false;
        };
        let Some(body) = body.strip_prefix("init") else {
            return false;
        };
        let Some(close) = body.find(')') else {
            return false;
        };
        let Some(tail) = body[close + 1..].strip_prefix('"') else {
            return false;
        };
        return tail_is_blank_or_comment(tail);
    }

    if let Some(after) = rest.strip_prefix("source") {
        let Some(after) = skip_required_whitespace(after) else {
            return false;
        };
        let Some(body) = after.strip_prefix("<(zoxide") else {
            return false;
        };
        let Some(body) = skip_required_whitespace(body) else {
            return false;
        };
        let Some(body) = body.strip_prefix("init") else {
            return false;
        };
        let Some(close) = body.find(')') else {
            return false;
        };
        return tail_is_blank_or_comment(&body[close + 1..]);
    }

    false
}

/// Wrap unguarded `eval "$(zoxide init …)"` / `source <(zoxide init …)`
/// lines in a `command -v zoxide` check. Returns the number guarded.
pub fn guard_stale_zoxide_init(path: &Path) -> usize {
    if !path.is_file() {
        return 0;
    }
    let mut guarded = 0usize;
    let mut out: Vec<String> = Vec::new();
    for line in app::lines_of(path) {
        if is_zoxide_init_line(&line)
            && !line.contains("command -v zoxide")
            && !line.contains("# Darky guard")
        {
            let (indent_len, rest) = split_indent(&line);
            let indent = &line[..indent_len];
            out.push(format!(
                "{indent}{ZOXIDE_GUARD_PREFIX}{rest}{ZOXIDE_GUARD_SUFFIX}"
            ));
            guarded += 1;
        } else {
            out.push(line);
        }
    }

    if guarded > 0 {
        if app::write_lines(path, &out) {
            app::success(&format!(
                "Guarded {guarded} stale zoxide init line(s) in {} (skipped when zoxide is absent).",
                path.display()
            ));
        } else {
            app::warn(&format!(
                "Could not update zoxide init in {}.",
                path.display()
            ));
        }
    }
    guarded
}

// ─── Konsole default profile ──────────────────

fn detect_kwrite() -> Option<&'static str> {
    if app::cmd_exists("kwriteconfig6") {
        Some("kwriteconfig6")
    } else if app::cmd_exists("kwriteconfig5") {
        Some("kwriteconfig5")
    } else {
        None
    }
}

/// `apply_konsole_profile`: make Darky the default Konsole profile.
pub fn apply_konsole_profile(pal: &Palette) -> bool {
    if !app::cmd_exists("konsole") {
        app::info("Konsole is not installed. Skipping default-profile setup.");
        return true;
    }

    let profile = "Darky.profile";
    let target = format!("DefaultProfile={profile}");
    let konsolerc = app::home().join(".config/konsolerc");
    if let Some(parent) = konsolerc.parent() {
        let _ = fs::create_dir_all(parent);
    }

    if let Some(kwrite) = detect_kwrite() {
        let _ = app::run_quiet(
            kwrite,
            &[
                "--file",
                &konsolerc.to_string_lossy(),
                "--group",
                "Desktop Entry",
                "--key",
                "DefaultProfile",
                profile,
            ],
        );
    }

    if !file_has_line(&konsolerc, &target) {
        let mut lines = app::lines_of(&konsolerc);
        if let Some(pos) = lines
            .iter()
            .position(|line| line.starts_with("DefaultProfile="))
        {
            for line in lines.iter_mut() {
                if line.starts_with("DefaultProfile=") {
                    *line = target.clone();
                }
            }
            let _ = pos;
        } else if let Some(pos) = lines.iter().position(|line| line == "[Desktop Entry]") {
            lines.insert(pos + 1, target.clone());
        } else {
            lines.push(String::new());
            lines.push("[Desktop Entry]".into());
            lines.push(target.clone());
        }
        app::write_lines(&konsolerc, &lines);
    }

    if file_has_line(&konsolerc, &target) {
        app::success(&format!("{} set as default Konsole profile.", pal.name));
        return true;
    }

    app::warn("Konsole: could not set Darky as the default profile.");
    app::warn("Open Konsole → Settings → Configure Konsole → Profiles and pick 'Darky'.");
    false
}

// ─── Source / validate the rc ─────────────────

/// `apply_shell_rc`: syntax-check the rc with the chosen shell.
pub fn apply_shell_rc(state: &mut ShellState) -> bool {
    let chosen = state.chosen_shell.clone();
    let Some(rc) = state.shell_rc.clone().or_else(|| shell_rc_path(&chosen)) else {
        return true;
    };
    let rc_arg = rc.to_string_lossy().into_owned();

    if chosen == "fish" {
        if app::cmd_exists("fish") && rc.is_file() {
            if app::run_quiet("fish", &["-n", &rc_arg]) {
                app::success(&format!("Shell config checked ({}).", rc.display()));
            } else {
                app::warn(&format!("Fish config has errors — check {}.", rc.display()));
            }
        }
        return true;
    }

    if !rc.is_file() {
        return true;
    }

    if chosen == "zsh" {
        if app::cmd_exists("zsh") {
            if app::run_quiet("zsh", &["-n", &rc_arg]) {
                app::success(&format!("Shell config checked ({}).", rc.display()));
            } else {
                app::warn(&format!("Zsh config has errors — check {}.", rc.display()));
            }
        }
        return true;
    }

    // Syntax-check only; never execute the user's startup file.
    let ok = Command::new("bash")
        .args(["-n", &rc_arg])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        app::success(&format!("Shell config checked ({}).", rc.display()));
    } else {
        app::warn(&format!(
            "Shell config reported errors — check {}.",
            rc.display()
        ));
    }
    true
}

// ─── Relaunch terminal ────────────────────────

fn spawn_detached(program: &str, args: &[&str]) {
    let _ = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// `relaunch_terminal`: open a new window with the Darky profile.
pub fn relaunch_terminal(state: &ShellState) {
    let _ = state;
    let terminals = theme::detect_terminals();
    let term = terminals.first().cloned().unwrap_or_default();
    if term.is_empty() {
        app::warn("No terminal found. Please restart your terminal manually.");
        return;
    }

    app::info(&format!("Relaunching {term} with Darky theme..."));
    match term.as_str() {
        "konsole" => spawn_detached("konsole", &["--profile", "Darky"]),
        "alacritty" => spawn_detached("alacritty", &[]),
        "wezterm" => spawn_detached("wezterm", &[]),
        "foot" => spawn_detached("foot", &[]),
        "ghostty" => spawn_detached("ghostty", &[]),
        "blackbox" => {
            if app::cmd_exists("blackbox-terminal") {
                spawn_detached("blackbox-terminal", &[]);
            } else {
                spawn_detached("flatpak", &["run", "com.raggesilver.BlackBox"]);
            }
        }
        "tilix" => spawn_detached("tilix", &[]),
        "gnome-terminal" => spawn_detached("gnome-terminal", &[]),
        "xfce4-terminal" => spawn_detached("xfce4-terminal", &[]),
        "terminator" => spawn_detached("terminator", &[]),
        "xterm" => spawn_detached("xterm", &[]),
        "urxvt" => spawn_detached("urxvt", &[]),
        "st" => spawn_detached("st", &[]),
        _ => {
            app::warn(&format!(
                "Don't know how to relaunch '{term}'. Restart it manually."
            ));
            return;
        }
    }
    app::success("New terminal window opened with Darky theme.");

    // Close the old window only if we were launched from that same terminal.
    if let Some(ppid) = app::parent_pid() {
        let mut parent_name = app::read_to_string(Path::new(&format!("/proc/{ppid}/comm")))
            .trim_end()
            .to_string();
        if parent_name.is_empty() {
            let pid = ppid.to_string();
            parent_name = app::capture_trim("ps", &["-o", "comm=", "-p", &pid]);
        }
        if !parent_name.is_empty() && parent_name == term {
            std::thread::sleep(Duration::from_secs(1));
            let pid = ppid.to_string();
            app::run_quiet("kill", &["-TERM", &pid]);
        }
    }
}

// ─── Cleanup ──────────────────────────────────

/// `cleanup`: remove only the unique checkout this run created.
pub fn cleanup() -> bool {
    let Some(path) = distro::cloned_dir() else {
        return true;
    };
    let valid = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.starts_with("darky-install-"))
        && path.parent() == Some(std::env::temp_dir().as_path());
    if !valid {
        return true;
    }
    fs::remove_dir_all(path).is_ok() || !path.exists()
}

// ─── Uninstall: restore the original shell ────

/// `strip_darky_shell_lines`: remove only the init lines Darky added, and
/// undo the zoxide guard.
pub fn strip_darky_shell_lines(path: &Path) -> bool {
    if !path.is_file() {
        return true;
    }
    let preexisting = app::home()
        .join(".config/darky-backup/starship-preexisting")
        .is_file();

    let mut lines = app::lines_of(path);

    lines.retain(|line| !contains_before(line, "starship init", "# Darky"));
    lines.retain(|line| !contains_before(line, "fish_greeting", "# Darky"));
    lines.retain(|line| !is_darky_path_export(line));
    lines.retain(|line| !contains_before(line, "darky/zsh/", "# Darky"));
    lines.retain(|line| !contains_before(line, "fish_add_path", "# Darky"));

    for line in lines.iter_mut() {
        if let Some(restored) = unguard_zoxide_line(line) {
            *line = restored;
        }
    }

    if !preexisting {
        // Only drop the exact Starship init boilerplate Darky adds; a
        // user-authored line that merely mentions `starship init` stays.
        lines.retain(|line| {
            let t = line.trim();
            !(t == "eval \"$(starship init bash)\""
                || t == "eval \"$(starship init zsh)\""
                || t == "starship init fish | source")
        });
    }
    lines.retain(|line| !is_fastfetch_startup_line(line));

    app::write_lines(path, &lines)
}

/// A legacy auto-run Fastfetch line (the banner is opt-in now).
fn is_fastfetch_startup_line(line: &str) -> bool {
    line.contains("config-startup.jsonc")
        && (line.contains("fastfetch") || line.contains("# Darky"))
}

fn contains_before(line: &str, first: &str, second: &str) -> bool {
    line.find(first)
        .and_then(|idx| line[idx + first.len()..].find(second))
        .is_some()
}

fn is_darky_path_export(line: &str) -> bool {
    let prefix = "export PATH=\"";
    line.starts_with(prefix) && line.ends_with("# Darky") && line[prefix.len()..].contains('"')
}

fn unguard_zoxide_line(line: &str) -> Option<String> {
    let (indent_len, rest) = split_indent(line);
    let rest = rest.strip_prefix(ZOXIDE_GUARD_PREFIX)?;
    let body = rest.strip_suffix(ZOXIDE_GUARD_SUFFIX)?;
    Some(format!("{}{}", &line[..indent_len], body))
}

fn is_migration_marker(line: &str) -> bool {
    contains_before(line, "Migrated from ", " by Darky")
}

/// Tokenize the small shell keywords we care about, ignoring quoted text and
/// comments so a string or comment cannot close a generated block early.
fn shell_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut at_boundary = true;
    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if q == '"' && ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            at_boundary = false;
            continue;
        }
        if ch == '\\' {
            let _ = chars.next();
            at_boundary = false;
            continue;
        }
        if ch == '#' && at_boundary {
            break;
        }
        let is_word =
            ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '=' | ':' | '/' | '.' | '$');
        if is_word {
            current.push(ch);
            at_boundary = false;
        } else {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            at_boundary = matches!(ch, ';' | '&' | '|' | '(' | ')' | '\n' | ' ' | '\t');
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn shell_if_delta(line: &str) -> i32 {
    let mut delta = 0;
    for word in shell_words(line) {
        match word.as_str() {
            "if" => delta += 1,
            "fi" | "end" => delta -= 1,
            _ => {}
        }
    }
    delta
}

fn is_generated_agent_if(line: &str) -> bool {
    let trimmed = line.trim_start();
    let Some(rest) = trimmed.strip_prefix("if") else {
        return false;
    };
    if !rest
        .chars()
        .next()
        .map(|c| c.is_whitespace())
        .unwrap_or(false)
    {
        return false;
    }
    line.contains("SSH_AUTH_SOCK")
}

fn remove_agent_blocks(lines: Vec<String>) -> Vec<String> {
    let marker = "Darky — ssh/gpg agent";
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        if lines[index].contains(marker) {
            index += 1;
            while index < lines.len() && is_generated_agent_if(&lines[index]) {
                let mut depth = 0i32;
                while index < lines.len() {
                    depth += shell_if_delta(&lines[index]);
                    index += 1;
                    if depth <= 0 {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(lines[index].clone());
        index += 1;
    }
    out
}

/// `remove_migrated_config`: restore migrated rc files from backup, otherwise
/// delete the migrated block, then strip Darky's own lines.
pub fn remove_migrated_config() -> bool {
    let mut found = false;
    for rc in [
        app::home().join(".zshrc"),
        app::home().join(".bashrc"),
        app::home().join(".config/fish/config.fish"),
    ] {
        if !rc.is_file() {
            continue;
        }
        let initial = app::lines_of(&rc);
        if !initial.iter().any(|line| is_migration_marker(line)) {
            strip_darky_shell_lines(&rc);
            continue;
        }
        found = true;
        let backup = app::backup_path(&rc);
        if backup.is_file() {
            if app::copy_file(&backup, &rc) {
                let _ = fs::remove_file(&backup);
                app::success(&format!(
                    "Restored {} from backup (migrated settings removed).",
                    rc.display()
                ));
            } else {
                app::warn(&format!("Could not restore {} from backup.", rc.display()));
            }
        } else {
            let mut lines = initial;
            lines = delete_range(lines, is_migration_marker, |line| line.is_empty());
            lines = remove_agent_blocks(lines);
            app::write_lines(&rc, &lines);
            app::success(&format!("Removed migrated block from {}.", rc.display()));
        }
        strip_darky_shell_lines(&rc);
    }

    if !found {
        app::info("No migrated shell settings found.");
    }
    true
}

fn delete_range(
    lines: Vec<String>,
    start: impl Fn(&str) -> bool,
    end: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_range = false;
    for line in lines {
        if in_range {
            if end(&line) {
                in_range = false;
            }
        } else if start(&line) {
            in_range = true;
        } else {
            out.push(line);
        }
    }
    out
}

/// `remove_shell`: put the login shell and ml4w launcher back.
pub fn remove_shell(manager: &str) -> bool {
    println!();
    println!(
        "{}━━━ Step 5: Restore Original Shell ━━━{}",
        app::BOLD,
        app::RESET
    );

    let backup_file = app::state_dir().join("old-shell");
    let mut restore_login_shell = true;

    if !backup_file.is_file() {
        app::info("No shell backup found — leaving your login shell unchanged.");
    } else {
        let old_shell = app::read_lossy(&backup_file)
            .trim_end_matches(['\n', '\r'])
            .to_string();

        if old_shell.is_empty() || !is_executable(Path::new(&old_shell)) {
            let shown = if old_shell.is_empty() {
                "unknown"
            } else {
                old_shell.as_str()
            };
            app::warn(&format!(
                "Original shell ({shown}) not found. Leaving your login shell unchanged."
            ));
        } else {
            let current = getent_shell();
            if current == old_shell {
                app::success(&format!("Shell is already set to original ({old_shell})."));
                let _ = fs::remove_file(&backup_file);
                restore_login_shell = false;
            } else if !app::ask(&format!("  Restore original shell ({old_shell})?")) {
                app::warn("Skipped shell restore.");
                restore_login_shell = false;
            }

            if restore_login_shell {
                if manager == "nix" {
                    let old_name = basename(&old_shell);
                    match old_name.as_str() {
                        "zsh" | "fish" | "bash" => {
                            app::info("NixOS: set the login shell back in configuration.nix:");
                            if let Some(snippet) = nixos_shell_snippet(&old_name) {
                                app::info(snippet);
                                app::info(NIXOS_USERNAME_HINT);
                            }
                        }
                        _ => {
                            app::info("NixOS: set your login shell back in configuration.nix.");
                            app::info(&format!("Original shell was: {old_shell}"));
                        }
                    }
                    app::info("Then run: sudo nixos-rebuild switch");
                    let _ = fs::remove_file(&backup_file);
                } else if app::run_quiet("sudo", &["chsh", "-s", &old_shell, &user()]) {
                    app::success(&format!(
                        "Default shell restored to {old_shell}. Takes effect on next login."
                    ));
                    let _ = fs::remove_file(&backup_file);
                } else {
                    app::warn("Could not restore the shell automatically.");
                    app::warn(&format!("Run manually: chsh -s {old_shell}"));
                }
            }
        }
    }

    // Undo the ml4w terminal launcher override.
    let ml4w = app::home().join(".config/ml4w/settings/terminal.sh");
    let ml4w_backup = app::tmp_suffix(&ml4w, ".darky-backup");
    if ml4w_backup.is_file() && app::copy_file(&ml4w_backup, &ml4w) {
        let _ = fs::remove_file(&ml4w_backup);
        add_exec(&ml4w);
        app::success("ml4w terminal launcher restored.");
    }

    remove_migrated_config();

    // Remove the bash -> other-shell bridge.
    let bridge = app::home().join(".config/bashrc/99-darky-shell");
    let _ = fs::remove_file(&bridge);
    app::success("Shell bridge removed.");
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nixos_shell_snippets_use_placeholder_instead_of_account() {
        for shell in ["zsh", "fish", "bash"] {
            let snippet = nixos_shell_snippet(shell).expect("known shell snippet");
            assert_eq!(
                snippet,
                format!("  users.users.<username>.shell = pkgs.{shell};")
            );
        }
        assert!(NIXOS_USERNAME_HINT.contains("<username>"));
        assert!(nixos_shell_snippet("sh").is_none());
    }
}
