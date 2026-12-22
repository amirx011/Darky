//! Shared runtime context, logging and small process/filesystem helpers.

use serde_json::Value;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CYAN: &str = "\x1b[0;36m";
pub const GREEN: &str = "\x1b[0;32m";
pub const YELLOW: &str = "\x1b[1;33m";
pub const RED: &str = "\x1b[0;31m";
pub const BOLD: &str = "\x1b[1m";
pub const RESET: &str = "\x1b[0m";

pub fn info(msg: &str) {
    println!("{CYAN}[INFO]{RESET}  {msg}");
}

pub fn success(msg: &str) {
    println!("{GREEN}[OK]{RESET}    {msg}");
}

pub fn warn(msg: &str) {
    println!("{YELLOW}[WARN]{RESET}  {msg}");
}

pub fn error_exit(msg: &str) -> ! {
    println!("{RED}[ERROR]{RESET} {msg}");
    std::process::exit(1);
}

pub fn home() -> PathBuf {
    if let Some(value) = std::env::var_os("HOME") {
        let path = PathBuf::from(value);
        if !path.as_os_str().is_empty() && path.is_absolute() {
            return path;
        }
    }
    // Fall back to the passwd database entry for the real uid instead of
    // trusting an empty/relative HOME (which could point at `/` or the cwd).
    let uid = capture_trim("id", &["-u"]);
    if !uid.is_empty() {
        let passwd = output_str("getent", &["passwd", &uid]);
        if let Some(home) = passwd.trim().split(':').nth(5) {
            if home.starts_with('/') {
                return PathBuf::from(home);
            }
        }
    }
    PathBuf::from("/")
}

pub fn config_home() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => home().join(".config"),
    }
}

pub fn state_dir() -> PathBuf {
    home().join(".config/darky-backup")
}

pub fn darky_config_path() -> PathBuf {
    config_home().join("darky/config.json")
}

pub fn repo_root() -> PathBuf {
    if let Some(v) = std::env::var_os("DARKY_REPO_ROOT") {
        return PathBuf::from(v);
    }
    // crates/darky-legacy -> repository root
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Directory holding the theme assets (`themes/`, `Darky.profile`,
/// `starship.toml`, fastfetch configs). In a checkout this is `<repo>/legacy`;
/// for an installed copy it is the snapshot under `~/.local/share/darky`.
pub fn assets_dir() -> PathBuf {
    if let Some(v) = env_nonempty("DARKY_TMP_DIR") {
        return PathBuf::from(v);
    }
    let root = repo_root();
    let mut candidates = vec![root.join("legacy"), root.clone()];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("legacy"));
        }
    }
    candidates.push(home().join(".local/share/darky"));
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("legacy"),
    );
    for candidate in &candidates {
        if candidate.join("themes").is_dir() || candidate.join("Darky.profile").is_file() {
            return candidate.clone();
        }
    }
    root.join("legacy")
}

pub fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

pub fn path_env() -> String {
    std::env::var("PATH")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into())
}

pub fn which(cmd: &str) -> Option<PathBuf> {
    if cmd.contains('/') {
        let p = PathBuf::from(cmd);
        return executable(&p).then_some(p);
    }
    for dir in path_env().split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = Path::new(dir).join(cmd);
        if executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

pub fn cmd_exists(cmd: &str) -> bool {
    which(cmd).is_some()
}

/// Run a command inheriting stdio.
pub fn run_status(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Run a command with stdio detached from the terminal.
pub fn run_quiet(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn output(program: &str, args: &[&str]) -> Option<Output> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()
}

pub fn run_capture(program: &str, args: &[&str]) -> Option<String> {
    output(program, args).and_then(|o| {
        if o.status.success() {
            Some(String::from_utf8_lossy(&o.stdout).into_owned())
        } else {
            None
        }
    })
}

/// Like shell command substitution: strips trailing newlines.
pub fn capture_trim(program: &str, args: &[&str]) -> String {
    run_capture(program, args)
        .map(|s| s.trim_end_matches(['\n', '\r']).to_string())
        .unwrap_or_default()
}

pub fn output_str(program: &str, args: &[&str]) -> String {
    output(program, args)
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

pub fn run_with_input(program: &str, args: &[&str], input: &str) -> bool {
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

pub fn ask(question: &str) -> bool {
    if std::env::var_os("DARKY_TEST_ASSUME_YES").is_some() {
        return true;
    }
    loop {
        print!("{BOLD}{question} [y/N]{RESET} ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_err() {
            return false;
        }
        if line.is_empty() {
            return false;
        }
        match line.trim().to_ascii_lowercase().as_str() {
            "y" | "yes" => return true,
            "n" | "no" | "" => return false,
            _ => println!("Please enter y or n."),
        }
    }
}

pub fn stdin_is_tty() -> bool {
    io::stdin().is_terminal()
}

pub fn read_to_string(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

pub fn read_lossy(path: &Path) -> String {
    let mut buf = Vec::new();
    if let Ok(mut f) = fs::File::open(path) {
        let _ = f.read_to_end(&mut buf);
    }
    String::from_utf8_lossy(&buf).into_owned()
}

pub fn file_contains(path: &Path, needle: &str) -> bool {
    read_lossy(path).contains(needle)
}

/// Whether `path` has a line that equals `line` after trimming whitespace.
/// Used for membership checks such as `/etc/shells`, where substring matching
/// would wrongly treat `/bin/zsh` as listed when only `/usr/bin/zsh` is.
pub fn file_has_line(path: &Path, line: &str) -> bool {
    lines_of(path).iter().any(|entry| entry.trim() == line)
}

pub fn lines_of(path: &Path) -> Vec<String> {
    if !path.exists() {
        return Vec::new();
    }
    let text = read_lossy(path);
    if text.is_empty() {
        return Vec::new();
    }
    // split like text files: drop a single trailing empty element.
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|s| s.trim_end_matches('\r').to_string())
        .collect();
    if lines.last().map(|s| s.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines
}

pub fn write_lines(path: &Path, lines: &[String]) -> bool {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    // Preserve CRLF files' line endings instead of silently converting them.
    let newline = match fs::read(path) {
        Ok(raw) if raw.windows(2).any(|w| w == b"\r\n") => "\r\n",
        _ => "\n",
    };
    let mut text = lines.join(newline);
    if !lines.is_empty() {
        text.push_str(newline);
    }
    write_atomic(path, &text)
}

pub fn append_line(path: &Path, line: &str) -> bool {
    ensure_trailing_newline(path);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut f = match fs::OpenOptions::new().create(true).append(true).open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    writeln!(f, "{line}").is_ok()
}

pub fn ensure_trailing_newline(path: &Path) {
    let Ok(meta) = fs::metadata(path) else { return };
    if meta.len() == 0 {
        return;
    }
    let Ok(mut f) = fs::File::open(path) else {
        return;
    };
    let mut buf = [0u8; 1];
    use std::io::{Seek, SeekFrom};
    if f.seek(SeekFrom::End(-1)).is_err() {
        return;
    }
    if f.read(&mut buf).unwrap_or(0) == 1 && buf[0] != b'\n' {
        let _ = fs::OpenOptions::new()
            .append(true)
            .open(path)
            .and_then(|mut w| w.write_all(b"\n"));
    }
}

pub fn backup_once(path: &Path) {
    if !path.is_file() {
        return;
    }
    let backup = backup_path(path);
    if backup.exists() {
        return;
    }
    let _ = copy_file(path, &backup);
}

pub fn backup_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".darky-backup");
    PathBuf::from(s)
}

pub fn tmp_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_temp_path(target: &Path) -> PathBuf {
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    tmp_suffix(
        target,
        &format!(".{}.{}.{}.darky-tmp", std::process::id(), nanos, seq),
    )
}

/// Follow a final symlink (including a chain) so atomic replacements write the
/// target instead of unlinking the link. Parent-directory symlinks are left to
/// the kernel.
fn resolve_write_target(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    for _ in 0..40 {
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => match fs::read_link(&current) {
                Ok(link) if link.is_absolute() => current = link,
                Ok(link) => {
                    let parent = current.parent().unwrap_or_else(|| Path::new("."));
                    current = parent.join(link);
                }
                Err(_) => break,
            },
            _ => break,
        }
    }
    current
}

fn ensure_parent_dir(path: &Path) -> bool {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => fs::create_dir_all(parent).is_ok(),
        _ => true,
    }
}

fn sync_parent_dir(path: &Path) {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
}

pub fn write_atomic(path: &Path, content: &str) -> bool {
    let target = resolve_write_target(path);
    if !ensure_parent_dir(&target) {
        return false;
    }
    let mode = fs::metadata(&target)
        .map(|m| m.mode() & 0o777)
        .unwrap_or(0o600);
    let mut attempts = 0u32;
    let tmp = loop {
        let candidate = unique_temp_path(&target);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&candidate)
        {
            Ok(mut file) => {
                if file
                    .write_all(content.as_bytes())
                    .and_then(|_| file.sync_all())
                    .is_err()
                {
                    let _ = fs::remove_file(&candidate);
                    return false;
                }
                break candidate;
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists && attempts < 16 => {
                attempts += 1;
            }
            Err(_) => return false,
        }
    };
    if fs::rename(&tmp, &target).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    sync_parent_dir(&target);
    true
}

pub fn copy_file(src: &Path, dest: &Path) -> bool {
    let target = resolve_write_target(dest);
    if !ensure_parent_dir(&target) {
        return false;
    }
    let Ok(meta) = fs::metadata(src) else {
        return false;
    };
    let mut attempts = 0u32;
    let tmp = loop {
        let candidate = unique_temp_path(&target);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&candidate)
        {
            Ok(mut out) => {
                let copy_result = (|| -> io::Result<()> {
                    let mut input = fs::File::open(src)?;
                    io::copy(&mut input, &mut out)?;
                    out.sync_all()?;
                    fs::set_permissions(&candidate, meta.permissions())?;
                    Ok(())
                })();
                if copy_result.is_err() {
                    let _ = fs::remove_file(&candidate);
                    return false;
                }
                break candidate;
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists && attempts < 16 => {
                attempts += 1;
            }
            Err(_) => return false,
        }
    };
    if fs::rename(&tmp, &target).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    sync_parent_dir(&target);
    true
}

pub fn darky_glob(dir: &Path, suffix: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("Darky") && name.ends_with(suffix) && entry.path().is_file() {
                out.push(entry.path());
            }
        }
    }
    out.sort();
    out
}

pub fn remove_darky_glob(dir: &Path, suffix: &str, keep: Option<&Path>) {
    for f in darky_glob(dir, suffix) {
        if let Some(k) = keep {
            if f == k {
                continue;
            }
        }
        let _ = fs::remove_file(f);
    }
}

pub fn chmod_exec(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(perms.mode() | 0o755);
        let _ = fs::set_permissions(path, perms);
    }
}

pub fn parse_key_value_file(path: &Path, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    for line in lines_of(path) {
        if let Some(rest) = line.strip_prefix(&prefix) {
            return Some(rest.to_string());
        }
    }
    None
}

pub fn parse_key_value_text(text: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(&prefix) {
            return Some(rest.to_string());
        }
    }
    None
}

pub fn json_pretty(value: &Value) -> String {
    let mut s = serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".into());
    s.push('\n');
    s
}

pub fn uuid_from_kernel() -> String {
    read_to_string(Path::new("/proc/sys/kernel/random/uuid"))
        .trim()
        .to_string()
}

pub fn parent_pid() -> Option<u32> {
    let stat = read_to_string(Path::new("/proc/self/stat"));
    // field 4 after the "(comm)" prefix
    let close = stat.rfind(')')?;
    let rest = stat.get(close + 2..)?;
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// Read the first matching line from `text`, like `grep -m1`.
pub fn first_matching_line(text: &str, pred: impl Fn(&str) -> bool) -> Option<String> {
    text.lines().find(|l| pred(l)).map(|l| l.to_string())
}
