use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

pub const TERMUX_GUEST_ROOT: &str = "/data/data/com.termux";
pub const TERMUX_GUEST_HOME: &str = "/data/data/com.termux/files/home";
pub const TERMUX_GUEST_STORAGE: &str = "/sdcard";
pub const TERMUX_GUEST_PREFIX: &str = "/data/data/com.termux/files/usr";
pub const TERMUX_GUEST_APPS: &str = "/data/data/com.termux/files/apps";
pub const TERMUX_GUEST_CACHE: &str = "/data/data/com.termux/cache";

/// Whether the Android build is running inside its bundled Termux userland.
pub fn termux_active() -> bool {
    cfg!(target_os = "android")
        && std::env::var("DARKY_TERMUX")
            .map(|value| value == "1")
            .unwrap_or(false)
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn termux_host_prefix() -> Option<PathBuf> {
    env_path("DARKY_TERMUX_PREFIX")
}

fn termux_host_home() -> Option<PathBuf> {
    env_path("DARKY_TERMUX_HOME").or_else(|| env_path("HOME"))
}

fn termux_host_apps() -> Option<PathBuf> {
    env_path("DARKY_TERMUX_APPS")
}

fn termux_host_cache() -> Option<PathBuf> {
    env_path("DARKY_TERMUX_CACHE")
}

fn termux_host_files() -> Option<PathBuf> {
    env_path("DARKY_TERMUX_FILES")
}

fn termux_host_rootfs() -> Option<PathBuf> {
    env_path("DARKY_TERMUX_ROOTFS")
}

/// Start new tabs in Android's shared storage when it exists, so the shell
/// opens on real Android directories instead of the private Termux home.
/// Falls back to the Termux home on devices without `/sdcard`.
fn termux_default_cwd() -> &'static str {
    if Path::new(TERMUX_GUEST_STORAGE).symlink_metadata().is_ok() {
        TERMUX_GUEST_STORAGE
    } else {
        TERMUX_GUEST_HOME
    }
}

fn map_host_to_guest(path: &Path, root: &Path, guest: &str) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    if rest.as_os_str().is_empty() {
        Some(guest.to_string())
    } else {
        Some(format!("{guest}/{}", rest.to_string_lossy()))
    }
}

/// Translate a host path inside Darky's private data directory to the path
/// the guest userland sees through proot binds.
pub fn termux_host_to_guest(path: &Path) -> String {
    if let Some(rootfs) = termux_host_rootfs() {
        if let Ok(rest) = path.strip_prefix(&rootfs) {
            let guest = rest.to_string_lossy();
            if guest.is_empty() {
                return "/".to_string();
            }
            return format!("/{}", guest.trim_start_matches('/'));
        }
    }
    if let (Some(cache), Some(guest)) = (termux_host_cache(), Some(TERMUX_GUEST_CACHE)) {
        if let Some(mapped) = map_host_to_guest(path, &cache, guest) {
            return mapped;
        }
    }
    if let (Some(home), Some(guest)) = (termux_host_home(), Some(TERMUX_GUEST_HOME)) {
        if let Some(mapped) = map_host_to_guest(path, &home, guest) {
            return mapped;
        }
    }
    if let (Some(prefix), Some(guest)) = (termux_host_prefix(), Some(TERMUX_GUEST_PREFIX)) {
        if let Some(mapped) = map_host_to_guest(path, &prefix, guest) {
            return mapped;
        }
    }
    if let (Some(apps), Some(guest)) = (termux_host_apps(), Some(TERMUX_GUEST_APPS)) {
        if let Some(mapped) = map_host_to_guest(path, &apps, guest) {
            return mapped;
        }
    }
    if let (Some(files), Some(guest)) = (termux_host_files(), Some("/data/data/com.termux/files")) {
        if let Some(mapped) = map_host_to_guest(path, &files, guest) {
            return mapped;
        }
    }
    path.to_string_lossy().into_owned()
}

/// Translate a guest path to its real host location for filesystem checks.
pub fn termux_guest_to_host(path: &str) -> PathBuf {
    let trimmed = path.trim_end_matches('/');
    let trimmed = if trimmed.is_empty() { "/" } else { trimmed };
    let map = |host: Option<PathBuf>, guest: &str| -> Option<PathBuf> {
        let host = host?;
        if trimmed == guest {
            Some(host)
        } else {
            trimmed
                .strip_prefix(&format!("{guest}/"))
                .map(|rest| host.join(rest))
        }
    };
    if let Some(host) = map(termux_host_cache(), TERMUX_GUEST_CACHE) {
        return host;
    }
    if let Some(host) = map(termux_host_home(), TERMUX_GUEST_HOME) {
        return host;
    }
    if let Some(host) = map(termux_host_prefix(), TERMUX_GUEST_PREFIX) {
        return host;
    }
    if let Some(host) = map(termux_host_apps(), TERMUX_GUEST_APPS) {
        return host;
    }
    if let Some(host) = map(termux_host_files(), "/data/data/com.termux/files") {
        return host;
    }
    let direct = PathBuf::from(trimmed);
    if direct.is_dir() {
        return direct;
    }
    if trimmed.starts_with('/') {
        if let Some(rootfs) = termux_host_rootfs() {
            let candidate = rootfs.join(trimmed.trim_start_matches('/'));
            if candidate.exists() {
                return candidate;
            }
        }
    }
    direct
}

/// Whether `cwd` points at an existing directory, translated through the
/// Termux binds when active.
pub fn cwd_exists(cwd: &str) -> bool {
    if termux_active() {
        let candidate = Path::new(cwd);
        if candidate.is_dir() {
            return true;
        }
        termux_guest_to_host(cwd).is_dir()
    } else {
        Path::new(cwd).is_dir()
    }
}

/// Point `~/.termux/shell` at the selected guest shell, or remove it so
/// Termux's login script picks the default shell. No-op on desktop.
pub fn set_termux_shell(shell: Option<&str>) {
    if !termux_active() {
        return;
    }
    let Some(home) = termux_host_home() else {
        return;
    };
    let dir = home.join(".termux");
    let link = dir.join("shell");
    let wanted = shell
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| {
            let prefix = termux_host_prefix()?;
            let guest_prefix = termux_host_to_guest(&prefix);
            let guest = if value.starts_with("/data/data/com.termux/") {
                PathBuf::from(value)
            } else if value.starts_with(prefix.to_string_lossy().as_ref()) {
                PathBuf::from(termux_host_to_guest(Path::new(value)))
            } else {
                PathBuf::from(format!("{guest_prefix}/bin/{value}"))
            };
            let name = guest.file_name()?.to_str()?;
            let host = prefix.join("bin").join(name);
            if !host.is_file() {
                return None;
            }
            Some(guest)
        });
    if let Some(target) = wanted {
        let _ = std::fs::create_dir_all(&dir);
        if std::fs::read_link(&link).ok().as_deref() == Some(target.as_path()) {
            return;
        }
        let _ = std::fs::remove_file(&link);
        #[cfg(unix)]
        {
            let _ = std::os::unix::fs::symlink(&target, &link);
        }
    } else if link.is_symlink() || link.exists() {
        let _ = std::fs::remove_file(&link);
    }
}

fn guest_path_for_cwd(cwd: Option<&str>) -> Option<String> {
    let raw = cwd?.trim();
    if raw.is_empty() {
        return None;
    }
    let candidate = Path::new(raw);
    if raw.starts_with("/data/data/com.termux") {
        return termux_guest_to_host(raw)
            .is_dir()
            .then(|| raw.trim_end_matches('/').to_string());
    }
    let under_host_prefix = |root: Option<PathBuf>| {
        root.is_some_and(|root| !root.as_os_str().is_empty() && candidate.starts_with(root))
    };
    if under_host_prefix(termux_host_home())
        || under_host_prefix(termux_host_prefix())
        || under_host_prefix(termux_host_files())
        || under_host_prefix(termux_host_rootfs())
    {
        return candidate.is_dir().then(|| termux_host_to_guest(candidate));
    }
    if candidate.is_dir() {
        return Some(raw.to_string());
    }
    if raw.starts_with('/') {
        return termux_guest_to_host(raw)
            .is_dir()
            .then(|| raw.trim_end_matches('/').to_string());
    }
    None
}

fn termux_guest_abi() -> &'static str {
    #[cfg(target_arch = "aarch64")]
    {
        "aarch64"
    }
    #[cfg(target_arch = "x86_64")]
    {
        "x86_64"
    }
    #[cfg(target_arch = "arm")]
    {
        "arm"
    }
    #[cfg(target_arch = "x86")]
    {
        "i686"
    }
    #[cfg(not(any(
        target_arch = "aarch64",
        target_arch = "x86_64",
        target_arch = "arm",
        target_arch = "x86"
    )))]
    {
        "unknown"
    }
}

fn termux_guest_env(term: &str, colorfgbg: &str) -> Vec<(String, String)> {
    let uid = unsafe { libc::geteuid() };
    let uid = uid.to_string();
    let sdk = std::env::var("DARKY_ANDROID_SDK_INT").unwrap_or_else(|_| "26".to_string());
    let lang = std::env::var("LANG")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "en_US.UTF-8".to_string());
    let mut env = vec![
        ("PREFIX".to_string(), TERMUX_GUEST_PREFIX.to_string()),
        ("HOME".to_string(), TERMUX_GUEST_HOME.to_string()),
        ("TMPDIR".to_string(), format!("{TERMUX_GUEST_PREFIX}/tmp")),
        ("PATH".to_string(), format!("{TERMUX_GUEST_PREFIX}/bin")),
        ("LANG".to_string(), lang),
        ("TERM".to_string(), term.to_string()),
        ("COLORTERM".to_string(), "truecolor".to_string()),
        ("TERM_PROGRAM".to_string(), "darky".to_string()),
        (
            "TERM_PROGRAM_VERSION".to_string(),
            env!("CARGO_PKG_VERSION").to_string(),
        ),
        ("COLORFGBG".to_string(), colorfgbg.to_string()),
        ("TERMUX_VERSION".to_string(), "0.119.1".to_string()),
        (
            "TERMUX_APP__VERSION_NAME".to_string(),
            env!("CARGO_PKG_VERSION").to_string(),
        ),
        (
            "TERMUX_APP__PACKAGE_NAME".to_string(),
            "dev.darky.darky".to_string(),
        ),
        (
            "TERMUX_APP__PID".to_string(),
            std::process::id().to_string(),
        ),
        ("TERMUX_APP__UID".to_string(), uid.clone()),
        ("TERMUX_APP__USER_ID".to_string(), "0".to_string()),
        ("TERMUX_APP__TARGET_SDK".to_string(), "28".to_string()),
        (
            "TERMUX_APP__IS_DEBUGGABLE_BUILD".to_string(),
            cfg!(debug_assertions).to_string(),
        ),
        ("TERMUX_APP__APK_RELEASE".to_string(), "DARKY".to_string()),
        (
            "TERMUX_APP__IS_INSTALLED_ON_EXTERNAL_STORAGE".to_string(),
            "false".to_string(),
        ),
        (
            "TERMUX_APP__AM_SOCKET_SERVER_ENABLED".to_string(),
            "true".to_string(),
        ),
        ("TERMUX_APP__PACKAGE_MANAGER".to_string(), "apt".to_string()),
        (
            "TERMUX_APP__PACKAGE_VARIANT".to_string(),
            "apt-android-7".to_string(),
        ),
        (
            "TERMUX_APP__FILES_DIR".to_string(),
            "/data/data/com.termux/files".to_string(),
        ),
        ("TERMUX_APP_PACKAGE_MANAGER".to_string(), "apt".to_string()),
        (
            "TERMUX_APP_PACKAGE_VARIANT".to_string(),
            "apt-android-7".to_string(),
        ),
        ("TERMUX_PACKAGE_MANAGER".to_string(), "apt".to_string()),
        (
            "TERMUX_PACKAGE_ARCH".to_string(),
            termux_guest_abi().to_string(),
        ),
        (
            "TERMUX_MAIN_PACKAGE_FORMAT".to_string(),
            "debian".to_string(),
        ),
        ("TERMUX__ROOTFS".to_string(), TERMUX_GUEST_ROOT.to_string()),
        (
            "TERMUX__PREFIX".to_string(),
            TERMUX_GUEST_PREFIX.to_string(),
        ),
        ("TERMUX__UID".to_string(), uid),
        ("TERMUX__USER_ID".to_string(), "0".to_string()),
        ("ANDROID__BUILD_VERSION_SDK".to_string(), sdk),
        ("ANDROID_ROOT".to_string(), "/system".to_string()),
        ("ANDROID_DATA".to_string(), "/data".to_string()),
        ("EXTERNAL_STORAGE".to_string(), "/sdcard".to_string()),
    ];
    env.shrink_to_fit();
    env
}

fn termux_bind_args() -> Vec<OsString> {
    let mut args = Vec::new();
    let push_bind = |args: &mut Vec<OsString>, source: &Path, target: &str| {
        args.push(OsString::from(format!(
            "--bind={}:{}",
            source.to_string_lossy(),
            target
        )));
    };
    // These paths may not exist yet while the background extractor is still
    // unpacking the bootstrap, but proot itself only runs after the launch
    // wrapper sees the ready marker, by which time they all exist.
    if let Some(prefix) = termux_host_prefix() {
        push_bind(&mut args, &prefix, TERMUX_GUEST_PREFIX);
    }
    if let Some(home) = termux_host_home() {
        push_bind(&mut args, &home, TERMUX_GUEST_HOME);
    }
    if let Some(apps) = termux_host_apps() {
        push_bind(&mut args, &apps, TERMUX_GUEST_APPS);
    }
    if let Some(cache) = termux_host_cache() {
        push_bind(&mut args, &cache, TERMUX_GUEST_CACHE);
    }
    // Expose Darky's real Android package data directory under its Android
    // path as well as the Termux-compatible /data/data/com.termux view.
    if let Some(data) = env_path("DARKY_ANDROID_DATA") {
        push_bind(&mut args, &data, "/data/data/dev.darky.darky");
        push_bind(&mut args, &data, "/data/user/0/dev.darky.darky");
    }
    for dir in [
        "/dev",
        "/proc",
        "/sys",
        "/system",
        "/apex",
        "/vendor",
        "/product",
        "/system_ext",
        "/odm",
        "/storage",
        "/sdcard",
        "/mnt",
    ] {
        let path = Path::new(dir);
        if path.exists() {
            push_bind(&mut args, path, dir);
        }
    }
    if Path::new("/system/etc").is_dir() {
        push_bind(&mut args, Path::new("/system/etc"), "/etc");
    }
    for file in [
        "/linkerconfig/ld.config.txt",
        "/linkerconfig/com.android.art/ld.config.txt",
        "/property_contexts",
    ] {
        let path = Path::new(file);
        if path.is_file() {
            push_bind(&mut args, path, file);
        }
    }
    args
}

type TermuxLaunch = (Vec<OsString>, Vec<(String, String)>, PathBuf);

/// Build the host argv/env/cwd for invoking a guest program through the
/// bundled proot. The wrapper waits for background bootstrap extraction.
fn termux_launch_parts(
    cwd_guest: Option<&str>,
    term: &str,
    colorfgbg: &str,
    guest_argv: &[String],
) -> Result<TermuxLaunch, String> {
    let prefix =
        termux_host_prefix().ok_or_else(|| "Termux prefix is not configured".to_string())?;
    let home = termux_host_home().ok_or_else(|| "Termux home is not configured".to_string())?;
    let rootfs =
        termux_host_rootfs().ok_or_else(|| "Termux rootfs is not configured".to_string())?;
    let tmp = env_path("DARKY_TERMUX_TMP").unwrap_or_else(|| home.join("../tmp"));
    let wrapper = env_path("DARKY_TERMUX_LAUNCH")
        .ok_or_else(|| "Termux launch wrapper is not configured".to_string())?;
    let proot = prefix.join("bin/proot");
    let cwd = cwd_guest
        .map(str::to_string)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| termux_default_cwd().to_string());

    let mut argv: Vec<OsString> = vec![
        OsString::from("/system/bin/sh"),
        wrapper.into_os_string(),
        proot.into_os_string(),
        OsString::from("--kill-on-exit"),
        OsString::from("-L"),
        OsString::from(format!("--rootfs={}", rootfs.to_string_lossy())),
        OsString::from(format!("--cwd={cwd}")),
    ];
    argv.extend(termux_bind_args());
    argv.push(OsString::from("/data/data/com.termux/files/usr/bin/env"));
    argv.push(OsString::from("-i"));
    for (key, value) in termux_guest_env(term, colorfgbg) {
        argv.push(OsString::from(format!("{key}={value}")));
    }
    for arg in guest_argv {
        argv.push(OsString::from(arg));
    }

    let mut env = vec![
        ("SHELL".to_string(), "/system/bin/sh".to_string()),
        (
            "PATH".to_string(),
            "/system/bin:/system/xbin:/product/bin:/apex/com.android.runtime/bin".to_string(),
        ),
        ("HOME".to_string(), home.to_string_lossy().into_owned()),
        ("TMPDIR".to_string(), tmp.to_string_lossy().into_owned()),
        (
            "LD_LIBRARY_PATH".to_string(),
            prefix.join("lib").to_string_lossy().into_owned(),
        ),
        (
            "PROOT_LOADER".to_string(),
            prefix
                .join("libexec/proot/loader")
                .to_string_lossy()
                .into_owned(),
        ),
        (
            "PROOT_LOADER32".to_string(),
            prefix
                .join("libexec/proot/loader32")
                .to_string_lossy()
                .into_owned(),
        ),
        (
            "PROOT_TMP_DIR".to_string(),
            tmp.to_string_lossy().into_owned(),
        ),
    ];
    env.shrink_to_fit();
    let host_cwd = if home.is_dir() {
        home
    } else {
        PathBuf::from("/")
    };
    Ok((argv, env, host_cwd))
}

/// Run a non-interactive command inside the Termux guest and capture output.
pub fn run_termux_guest(guest_argv: &[String]) -> Result<std::process::Output, String> {
    if !termux_active() {
        return Err("Termux mode is not active".to_string());
    }
    let (argv, env, cwd) = termux_launch_parts(
        Some(TERMUX_GUEST_HOME),
        "xterm-256color",
        "15;0",
        guest_argv,
    )?;
    let mut cmd = std::process::Command::new(&argv[0]);
    cmd.args(&argv[1..]).current_dir(cwd).env_clear();
    for (key, value) in env {
        cmd.env(key, value);
    }
    cmd.output()
        .map_err(|err| format!("could not run Termux command: {err}"))
}

/// Events sent from a PTY session to the UI.
#[derive(Clone, Debug)]
pub enum PtyEvent {
    Data { data: Vec<u8> },
    Exit { code: Option<i32> },
    Error { message: String },
}

struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: SyncSender<Vec<u8>>,
    child: Box<dyn Child + Send + Sync>,
    pid: Option<u32>,
    reaped: bool,
    last_cwd: PathBuf,
}

/// Owns every live PTY session in the app.
pub struct PtyManager {
    next_id: AtomicU32,
    sessions: Mutex<HashMap<u32, PtySession>>,
}

impl Default for PtyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PtyManager {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU32::new(0),
            sessions: Mutex::new(HashMap::new()),
        }
    }

    /// Resolve the shell command the same way for spawning and for diagnostics.
    pub fn resolve_shell(shell: Option<&str>) -> String {
        if termux_active() {
            return shell
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("{TERMUX_GUEST_PREFIX}/bin/bash"));
        }
        shell
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| {
                std::env::var("SHELL")
                    .ok()
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or_else(|| {
                if cfg!(target_os = "android") {
                    "/system/bin/sh".to_string()
                } else {
                    "/bin/bash".to_string()
                }
            })
    }

    pub fn resolve_cwd(cwd: Option<&str>) -> PathBuf {
        if termux_active() {
            if let Some(path) = guest_path_for_cwd(cwd) {
                return PathBuf::from(path);
            }
            return PathBuf::from(termux_default_cwd());
        }
        cwd.map(str::trim)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
                    .filter(|path| path.is_dir())
            })
            .unwrap_or_else(|| {
                if cfg!(target_os = "android") {
                    PathBuf::from("/system/bin")
                } else {
                    PathBuf::from("/")
                }
            })
    }

    pub fn initial_cwd(cwd: Option<&str>) -> String {
        Self::resolve_cwd(cwd).to_string_lossy().into_owned()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn<F>(
        &self,
        shell: Option<String>,
        cwd: Option<String>,
        cols: u16,
        rows: u16,
        pixel_width: u16,
        pixel_height: u16,
        light_theme: bool,
        on_event: F,
    ) -> Result<u32, String>
    where
        F: Fn(PtyEvent) + Send + 'static,
    {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.max(2),
                cols: cols.max(2),
                pixel_width,
                pixel_height,
            })
            .map_err(|err| format!("could not open PTY: {err}"))?;

        let shell_option = shell.clone();
        let shell = Self::resolve_shell(shell.as_deref());
        let colorfgbg = if light_theme { "0;15" } else { "15;0" };
        let resolved_cwd = Self::resolve_cwd(cwd.as_deref());
        let cmd = if termux_active() {
            set_termux_shell(shell_option.as_deref());
            let (argv, env, host_cwd) = termux_launch_parts(
                Some(&resolved_cwd.to_string_lossy()),
                "xterm-256color",
                colorfgbg,
                &["/data/data/com.termux/files/usr/bin/login".to_string()],
            )?;
            let mut builder = CommandBuilder::from_argv(argv);
            builder.env_clear();
            for (key, value) in env {
                builder.env(key, value);
            }
            builder.cwd(host_cwd);
            builder
        } else {
            let mut cmd = CommandBuilder::new(shell);
            cmd.env("TERM", "xterm-256color");
            cmd.env("COLORTERM", "truecolor");
            cmd.env("TERM_PROGRAM", "darky");
            cmd.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
            cmd.env("COLORFGBG", colorfgbg);
            cmd.cwd(&resolved_cwd);
            cmd
        };

        let mut child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|err| format!("could not start shell: {err}"))?;
        drop(pair.slave);

        let mut reader = match pair.master.try_clone_reader() {
            Ok(reader) => reader,
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("could not read from PTY: {err}"));
            }
        };
        let mut writer = match pair.master.take_writer() {
            Ok(writer) => writer,
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("could not write to PTY: {err}"));
            }
        };
        let pid = child.process_id();

        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (writer_tx, writer_rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(1024);
        if let Err(err) = thread::Builder::new()
            .name(format!("darky-pty-writer-{id}"))
            .spawn(move || {
                while let Ok(data) = writer_rx.recv() {
                    if writer
                        .write_all(&data)
                        .and_then(|_| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("could not start PTY writer: {err}"));
        }
        if let Err(err) = thread::Builder::new()
            .name(format!("darky-pty-{id}"))
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => {
                            on_event(PtyEvent::Exit { code: None });
                            break;
                        }
                        Ok(n) => {
                            on_event(PtyEvent::Data {
                                data: buf[..n].to_vec(),
                            });
                        }
                        Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                        Err(err) => {
                            #[cfg(unix)]
                            let is_pty_eof = err.raw_os_error() == Some(libc::EIO);
                            #[cfg(not(unix))]
                            let is_pty_eof = false;
                            if err.kind() != ErrorKind::UnexpectedEof && !is_pty_eof {
                                on_event(PtyEvent::Error {
                                    message: err.to_string(),
                                });
                            }
                            on_event(PtyEvent::Exit { code: None });
                            break;
                        }
                    }
                }
            })
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("could not start PTY reader: {err}"));
        }

        let mut sessions = self.sessions.lock().map_err(|_| "PTY lock poisoned")?;
        sessions.insert(
            id,
            PtySession {
                master: pair.master,
                writer: writer_tx,
                child,
                pid,
                reaped: false,
                last_cwd: resolved_cwd,
            },
        );
        Ok(id)
    }

    /// Current working directory of the shell process (Linux `/proc`, with a
    /// cached fallback for exited or non-Linux processes).
    pub fn cwd(&self, id: u32) -> Result<String, String> {
        let mut sessions = self.sessions.lock().map_err(|_| "PTY lock poisoned")?;
        let session = sessions.get_mut(&id).ok_or("unknown terminal session")?;
        if let Some(pid) = session.pid {
            if let Some(path) = read_session_cwd(pid) {
                session.last_cwd = path;
            }
        }
        Ok(session.last_cwd.to_string_lossy().into_owned())
    }

    pub fn write(&self, id: u32, data: &str) -> Result<(), String> {
        self.write_bytes(id, data.as_bytes())
    }

    /// Queue raw bytes (keyboard input, terminal replies, bracketed paste) for
    /// a dedicated writer thread, so a shell that stops reading never blocks
    /// the UI thread.
    pub fn write_bytes(&self, id: u32, data: &[u8]) -> Result<(), String> {
        let sessions = self.sessions.lock().map_err(|_| "PTY lock poisoned")?;
        let session = sessions.get(&id).ok_or("unknown terminal session")?;
        session
            .writer
            .try_send(data.to_vec())
            .map_err(|err| format!("could not write to terminal: {err}"))
    }

    pub fn resize(
        &self,
        id: u32,
        cols: u16,
        rows: u16,
        pixel_width: u16,
        pixel_height: u16,
    ) -> Result<(), String> {
        let sessions = self.sessions.lock().map_err(|_| "PTY lock poisoned")?;
        let session = sessions.get(&id).ok_or("unknown terminal session")?;
        session
            .master
            .resize(PtySize {
                rows: rows.max(2),
                cols: cols.max(2),
                pixel_width,
                pixel_height,
            })
            .map_err(|err| format!("could not resize terminal: {err}"))
    }

    /// Close a session without stalling the UI: send SIGHUP to the shell's
    /// process group (so jobs can save state), then reap and escalate to
    /// SIGKILL on a background thread if it does not exit.
    pub fn close(&self, id: u32) -> Result<(), String> {
        let session = {
            let mut sessions = self.sessions.lock().map_err(|_| "PTY lock poisoned")?;
            sessions.remove(&id)
        };
        if let Some(session) = session {
            let _ = thread::Builder::new()
                .name("darky-pty-reap".into())
                .spawn(move || reap_session(session, Duration::from_millis(1500)));
        }
        Ok(())
    }

    /// Exit status of the child, if it has already finished.
    pub fn exit_code(&self, id: u32) -> Option<i32> {
        let mut sessions = self.sessions.lock().ok()?;
        let session = sessions.get_mut(&id)?;
        let status = session.child.try_wait().ok().flatten();
        if status.is_some() {
            session.reaped = true;
            session.pid = None;
        }
        status.map(|s| s.exit_code() as i32)
    }

    pub fn close_all(&self) {
        let drained: Vec<PtySession> = match self.sessions.lock() {
            Ok(mut sessions) => sessions.drain().map(|(_, session)| session).collect(),
            Err(_) => Vec::new(),
        };
        let mut live_children = Vec::with_capacity(drained.len());
        for mut session in drained {
            drop(session.writer);
            drop(session.master);
            if session.reaped || matches!(session.child.try_wait(), Ok(Some(_))) {
                continue;
            }
            #[cfg(unix)]
            if let Some(pid) = session.pid {
                if pid > 1 && pid <= i32::MAX as u32 {
                    unsafe {
                        libc::kill(-(pid as i32), libc::SIGHUP);
                    }
                }
            }
            live_children.push(session.child);
        }
        let deadline = Instant::now() + Duration::from_millis(300);
        while !live_children.is_empty() && Instant::now() < deadline {
            live_children.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
            if !live_children.is_empty() {
                thread::sleep(Duration::from_millis(15));
            }
        }
        for mut child in live_children {
            // `portable_pty`'s kill() sends SIGHUP and then sleeps for up to
            // 200 ms before escalating, so use SIGKILL directly here to keep
            // the shared deadline for every session.
            #[cfg(unix)]
            if let Some(pid) = child.process_id() {
                if pid > 1 && pid <= i32::MAX as u32 {
                    unsafe {
                        libc::kill(-(pid as i32), libc::SIGKILL);
                        libc::kill(pid as i32, libc::SIGKILL);
                    }
                }
            } else {
                let _ = child.kill();
            }
            #[cfg(not(unix))]
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Ask the child's process group to hang up, wait briefly for a clean exit,
/// then kill it.
fn reap_session(mut session: PtySession, grace: Duration) {
    // Close our ends first so the child sees EOF/HUP immediately instead of
    // staying blocked for the full grace period.
    drop(session.writer);
    drop(session.master);
    if session.reaped || matches!(session.child.try_wait(), Ok(Some(_))) {
        return;
    }
    #[cfg(unix)]
    if let Some(pid) = session.pid {
        if pid > 1 && pid <= i32::MAX as u32 {
            // The shell is a session leader, so its pid is its process group id.
            unsafe {
                libc::kill(-(pid as i32), libc::SIGHUP);
            }
        }
    }
    let deadline = Instant::now() + grace;
    loop {
        match session.child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(20));
            }
            _ => break,
        }
    }
    let _ = session.child.kill();
    let _ = session.child.wait();
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn read_process_cwd(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn read_process_cwd(_pid: u32) -> Option<PathBuf> {
    None
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn direct_child_pids(pid: u32) -> Vec<u32> {
    let Ok(raw) = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")) else {
        return Vec::new();
    };
    raw.split_whitespace()
        .filter_map(|value| value.parse::<u32>().ok())
        .collect()
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn read_process_tree_cwd(pid: u32) -> Option<PathBuf> {
    // The proot process itself stays in Darky's host directory; its tracee
    // child is the actual login/shell process.
    let children = direct_child_pids(pid);
    for child in children {
        if let Some(path) = read_process_cwd(child) {
            return Some(path);
        }
    }
    let mut stack = vec![pid];
    let mut seen = 0usize;
    while let Some(current) = stack.pop() {
        if seen > 256 {
            break;
        }
        seen += 1;
        for child in direct_child_pids(current) {
            if let Some(path) = read_process_cwd(child) {
                return Some(path);
            }
            stack.push(child);
        }
    }
    read_process_cwd(pid)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn read_session_cwd(pid: u32) -> Option<PathBuf> {
    if termux_active() {
        let host = read_process_tree_cwd(pid)?;
        Some(PathBuf::from(termux_host_to_guest(&host)))
    } else {
        read_process_cwd(pid)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn read_session_cwd(_pid: u32) -> Option<PathBuf> {
    None
}

impl Drop for PtyManager {
    fn drop(&mut self) {
        self.close_all();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn spawns_shell_streams_output_and_accepts_input() {
        let manager = PtyManager::new();
        let (tx, rx) = mpsc::channel();
        let id = manager
            .spawn(
                Some("/bin/sh".to_string()),
                None,
                80,
                24,
                640,
                384,
                false,
                move |event| {
                    let _ = tx.send(event);
                },
            )
            .expect("spawn shell");
        manager.write(id, "printf 'DARKY_PTY_OK\\n'\n").unwrap();
        manager.resize(id, 100, 30, 800, 480).unwrap();

        let mut output = String::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < deadline && !output.contains("DARKY_PTY_OK") {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(PtyEvent::Data { data }) => {
                    output.push_str(&String::from_utf8_lossy(&data));
                }
                Ok(PtyEvent::Exit { .. }) => break,
                Ok(PtyEvent::Error { .. }) => {}
                Err(_) => {}
            }
        }
        assert!(output.contains("DARKY_PTY_OK"), "got: {output:?}");
        manager.write(id, "exit 0\n").unwrap();
        manager.close(id).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn tracks_shell_working_directory() {
        let dir = std::env::temp_dir().join(format!("darky-cwd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let manager = PtyManager::new();
        let id = manager
            .spawn(
                Some("/bin/sh".to_string()),
                Some(dir.to_string_lossy().into_owned()),
                80,
                24,
                0,
                0,
                false,
                |_| {},
            )
            .expect("spawn shell");
        let initial = manager.cwd(id).expect("initial cwd");
        assert_eq!(
            std::fs::canonicalize(initial).unwrap(),
            std::fs::canonicalize(&dir).unwrap()
        );
        manager.write(id, "cd /tmp\n").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut current = String::new();
        while std::time::Instant::now() < deadline {
            current = manager.cwd(id).unwrap();
            if current == "/tmp" || current == "/private/tmp" {
                break;
            }
            thread::sleep(Duration::from_millis(40));
        }
        assert_eq!(current, "/tmp");
        manager.close(id).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pty_normal_exit_does_not_emit_eio_error() {
        let manager = PtyManager::new();
        let (tx, rx) = mpsc::channel();
        let id = manager
            .spawn(
                Some("/bin/sh".to_string()),
                None,
                80,
                24,
                0,
                0,
                false,
                move |event| {
                    let _ = tx.send(event);
                },
            )
            .expect("spawn shell");
        manager.write(id, "exit 0\n").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut errors = 0usize;
        let mut exited = false;
        while Instant::now() < deadline && !exited {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(PtyEvent::Error { .. }) => errors += 1,
                Ok(PtyEvent::Exit { .. }) => exited = true,
                _ => {}
            }
        }
        assert!(exited, "shell did not exit");
        assert_eq!(errors, 0);
        manager.close(id).unwrap();
    }

    #[test]
    fn pty_reap_after_exit_code_does_not_signal() {
        let manager = PtyManager::new();
        let id = manager
            .spawn(
                Some("/bin/sh".to_string()),
                None,
                80,
                24,
                0,
                0,
                false,
                |_| {},
            )
            .expect("spawn shell");
        manager.write(id, "exit 0\n").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut code = None;
        while Instant::now() < deadline {
            code = manager.exit_code(id);
            if code.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(code, Some(0));
        {
            let sessions = manager.sessions.lock().unwrap();
            let session = sessions.get(&id).expect("session retained");
            assert!(session.reaped);
            assert!(session.pid.is_none());
        }
        manager.close(id).unwrap();
    }

    #[test]
    fn pty_missing_cwd_falls_back_cleanly() {
        let dir = std::env::temp_dir().join(format!("darky-missing-cwd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let gone = dir.join("gone");
        std::fs::create_dir_all(&gone).unwrap();
        std::fs::remove_dir(&gone).unwrap();
        let manager = PtyManager::new();
        let id = manager
            .spawn(
                Some("/bin/sh".to_string()),
                Some(gone.to_string_lossy().into_owned()),
                80,
                24,
                0,
                0,
                false,
                |_| {},
            )
            .expect("spawn with missing cwd");
        let cwd = manager.cwd(id).unwrap();
        assert!(
            std::path::Path::new(&cwd).is_dir(),
            "cwd not a directory: {cwd}"
        );
        manager.close(id).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pty_close_all_reaps_multiple_sessions_in_parallel() {
        let manager = PtyManager::new();
        let mut ready = Vec::new();
        for _ in 0..4 {
            let (tx, rx) = mpsc::channel();
            let id = manager
                .spawn(
                    Some("/bin/sh".to_string()),
                    None,
                    80,
                    24,
                    0,
                    0,
                    false,
                    move |event| {
                        if let PtyEvent::Data { data } = event {
                            if String::from_utf8_lossy(&data).contains("DARKY_READY") {
                                let _ = tx.send(());
                            }
                        }
                    },
                )
                .expect("spawn shell");
            manager
                .write(
                    id,
                    "trap '' HUP; printf 'DARKY_READY\\n'; while :; do :; done\n",
                )
                .unwrap();
            ready.push(rx);
        }
        for rx in ready {
            rx.recv_timeout(Duration::from_secs(3))
                .expect("shell did not install HUP trap");
        }
        let started = Instant::now();
        manager.close_all();
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_millis(900),
            "close_all took {elapsed:?}; sessions were reaped sequentially"
        );
    }
}
