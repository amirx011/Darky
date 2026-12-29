use portable_pty::{native_pty_system, Child, CommandBuilder, ExitStatus, MasterPty, PtySize};
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Upper bound on bytes waiting to be written to a stalled shell. Without it a
/// program that floods terminal queries without reading stdin could grow the
/// writer queue until the process runs out of memory.
const MAX_PENDING_WRITE_BYTES: usize = 8 * 1024 * 1024;

/// The child handle is shared with the PTY reader thread so it can wait for
/// the exit status after the PTY reaches EOF instead of racing `exit_code()`.
type SharedChild = Arc<Mutex<Box<dyn Child + Send + Sync>>>;

fn try_wait_child(child: &SharedChild) -> std::io::Result<Option<ExitStatus>> {
    let mut guard = child
        .lock()
        .map_err(|_| std::io::Error::other("PTY child lock poisoned"))?;
    guard.try_wait()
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
    writer: Sender<Vec<u8>>,
    pending: Arc<AtomicUsize>,
    child: SharedChild,
    pid: Option<u32>,
    reaped: bool,
    last_cwd: PathBuf,
}

pub fn cwd_exists(cwd: &str) -> bool {
    Path::new(cwd).is_dir()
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
        shell
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| {
                std::env::var("SHELL")
                    .ok()
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or_else(|| "/bin/bash".to_string())
    }

    pub fn resolve_cwd(cwd: Option<&str>) -> PathBuf {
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
            .unwrap_or_else(|| PathBuf::from("/"))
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

        let shell = Self::resolve_shell(shell.as_deref());
        let colorfgbg = if light_theme { "0;15" } else { "15;0" };
        let resolved_cwd = Self::resolve_cwd(cwd.as_deref());
        let mut cmd = CommandBuilder::new(shell);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "darky");
        cmd.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
        cmd.env("COLORFGBG", colorfgbg);
        cmd.cwd(&resolved_cwd);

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
        // The UI thread must never block on a stalled shell, so writes are
        // queued for a dedicated writer thread. The queue is bounded by
        // MAX_PENDING_WRITE_BYTES so a stalled child cannot exhaust memory.
        let (writer_tx, writer_rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let pending = Arc::new(AtomicUsize::new(0));
        let writer_pending = Arc::clone(&pending);
        if let Err(err) = thread::Builder::new()
            .name(format!("darky-pty-writer-{id}"))
            .spawn(move || {
                while let Ok(data) = writer_rx.recv() {
                    let len = data.len();
                    let result = writer.write_all(&data).and_then(|_| writer.flush());
                    writer_pending.fetch_sub(len, Ordering::AcqRel);
                    if result.is_err() {
                        break;
                    }
                }
            })
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("could not start PTY writer: {err}"));
        }
        let child: SharedChild = Arc::new(Mutex::new(child));
        let reader_child = Arc::clone(&child);
        if let Err(err) = thread::Builder::new()
            .name(format!("darky-pty-{id}"))
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => {
                            let code = wait_child_exit_code(&reader_child);
                            on_event(PtyEvent::Exit { code });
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
                            let code = wait_child_exit_code(&reader_child);
                            on_event(PtyEvent::Exit { code });
                            break;
                        }
                    }
                }
            })
        {
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
            return Err(format!("could not start PTY reader: {err}"));
        }

        let mut sessions = self.sessions.lock().map_err(|_| "PTY lock poisoned")?;
        sessions.insert(
            id,
            PtySession {
                master: pair.master,
                writer: writer_tx,
                pending,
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
            // Reap first so a reused PID can never leak an unrelated cwd.
            match try_wait_child(&session.child) {
                Ok(Some(_)) => {
                    session.reaped = true;
                    session.pid = None;
                }
                _ => {
                    if let Some(path) = read_session_cwd(pid) {
                        session.last_cwd = path;
                    }
                }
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
        let len = data.len();
        let mut current = session.pending.load(Ordering::Acquire);
        loop {
            let Some(next) = current
                .checked_add(len)
                .filter(|next| *next <= MAX_PENDING_WRITE_BYTES)
            else {
                return Err("could not write to terminal: input queue is full".to_string());
            };
            match session.pending.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(actual) => current = actual,
            }
        }
        if session.writer.send(data.to_vec()).is_err() {
            session.pending.fetch_sub(len, Ordering::AcqRel);
            return Err("could not write to terminal: session closed".to_string());
        }
        Ok(())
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
            let slot = Arc::new(Mutex::new(Some(session)));
            let thread_slot = Arc::clone(&slot);
            let spawned = thread::Builder::new()
                .name("darky-pty-reap".into())
                .spawn(move || {
                    let session = thread_slot.lock().ok().and_then(|mut guard| guard.take());
                    if let Some(session) = session {
                        reap_session(session, Duration::from_millis(1500));
                    }
                });
            if spawned.is_err() {
                let session = slot.lock().ok().and_then(|mut guard| guard.take());
                if let Some(session) = session {
                    reap_session(session, Duration::from_millis(200));
                }
            }
        }
        Ok(())
    }

    /// Exit status of the child, if it has already finished.
    pub fn exit_code(&self, id: u32) -> Option<i32> {
        let mut sessions = self.sessions.lock().ok()?;
        let session = sessions.get_mut(&id)?;
        let status = try_wait_child(&session.child).ok().flatten();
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
        for session in drained {
            drop(session.writer);
            drop(session.master);
            if session.reaped || matches!(try_wait_child(&session.child), Ok(Some(_))) {
                continue;
            }
            #[cfg(unix)]
            if let Some(pid) = session.pid {
                signal_process(pid, libc::SIGHUP, true);
            }
            live_children.push(session.child);
        }
        let deadline = Instant::now() + Duration::from_millis(300);
        while !live_children.is_empty() && Instant::now() < deadline {
            live_children.retain(|child| matches!(try_wait_child(child), Ok(None)));
            if !live_children.is_empty() {
                thread::sleep(Duration::from_millis(15));
            }
        }
        for child in live_children {
            // `portable_pty`'s kill() sends SIGHUP and then sleeps for up to
            // 200 ms before escalating, so use SIGKILL directly here to keep
            // the shared deadline for every session.
            #[cfg(unix)]
            {
                let pid = child.lock().ok().and_then(|child| child.process_id());
                if let Some(pid) = pid {
                    signal_process(pid, libc::SIGKILL, true);
                    signal_process(pid, libc::SIGKILL, false);
                }
            }
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

/// Ask the child's process group to hang up, wait briefly for a clean exit,
/// then kill it.
fn reap_session(session: PtySession, grace: Duration) {
    // Close our ends first so the child sees EOF/HUP immediately instead of
    // staying blocked for the full grace period.
    drop(session.writer);
    drop(session.master);
    if session.reaped || matches!(try_wait_child(&session.child), Ok(Some(_))) {
        return;
    }
    #[cfg(unix)]
    if let Some(pid) = session.pid {
        // The shell is a session leader, so its pid is its process group id.
        signal_process(pid, libc::SIGHUP, true);
    }
    let deadline = Instant::now() + grace;
    loop {
        match try_wait_child(&session.child) {
            Ok(Some(_)) => return,
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(20));
            }
            _ => break,
        }
    }
    #[cfg(unix)]
    if let Some(pid) = session.pid {
        // Escalate to the whole process group, matching `close_all`.
        signal_process(pid, libc::SIGKILL, true);
        signal_process(pid, libc::SIGKILL, false);
    }
    if let Ok(mut child) = session.child.lock() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Wait briefly for the child status after the PTY reader sees EOF/EIO, since
/// the kernel can report EIO a moment before `waitpid` sees the exit status.
fn wait_child_exit_code(child: &SharedChild) -> Option<i32> {
    let deadline = Instant::now() + Duration::from_millis(250);
    loop {
        match try_wait_child(child) {
            Ok(Some(status)) => return Some(status.exit_code() as i32),
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            _ => return None,
        }
    }
}

/// Convert a child PID to the actual `kill(2)` target, rejecting invalid PIDs
/// (`<= 1` would signal init/our own process group; values above `i32::MAX`
/// would wrap into a negative process-group target).
#[cfg(unix)]
fn signal_target(pid: u32, process_group: bool) -> Option<i32> {
    if pid > 1 && pid <= i32::MAX as u32 {
        Some(if process_group {
            -(pid as i32)
        } else {
            pid as i32
        })
    } else {
        None
    }
}

#[cfg(unix)]
fn signal_process(pid: u32, signal: i32, process_group: bool) {
    if let Some(target) = signal_target(pid, process_group) {
        // SAFETY: `target` is a validated positive PID (or its process group)
        // and `signal` is a valid signal number supplied by this module.
        unsafe {
            libc::kill(target, signal);
        }
    }
}

#[cfg(target_os = "linux")]
fn read_process_cwd(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(not(target_os = "linux"))]
fn read_process_cwd(_pid: u32) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "linux")]
fn read_session_cwd(pid: u32) -> Option<PathBuf> {
    read_process_cwd(pid)
}

#[cfg(not(target_os = "linux"))]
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
    fn write_queue_is_bounded_when_shell_stops_reading() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("darky-pty-stall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("stall.sh");
        std::fs::write(&script, "#!/bin/sh\nsleep 30\n").unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();

        let manager = PtyManager::new();
        let id = manager
            .spawn(
                Some(script.to_string_lossy().into_owned()),
                None,
                80,
                24,
                0,
                0,
                false,
                |_| {},
            )
            .expect("spawn stall script");
        let chunk = vec![b'x'; 64 * 1024];
        let mut full = None;
        for _ in 0..2048 {
            if let Err(err) = manager.write_bytes(id, &chunk) {
                full = Some(err);
                break;
            }
        }
        let err = full.expect("stalled PTY writer queue grew without bound");
        assert!(err.contains("queue is full"), "unexpected error: {err}");
        manager.close(id).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pty_write_backpressure_is_nonblocking_and_bounded() {
        use std::os::unix::fs::PermissionsExt;
        let dir =
            std::env::temp_dir().join(format!("darky-pty-backpressure-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("stall.sh");
        std::fs::write(&script, "#!/bin/sh\nsleep 30\n").unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();

        let manager = PtyManager::new();
        let id = manager
            .spawn(
                Some(script.to_string_lossy().into_owned()),
                None,
                80,
                24,
                0,
                0,
                false,
                |_| {},
            )
            .expect("spawn stall script");
        let chunk = vec![b'x'; 64 * 1024];
        let started = Instant::now();
        let mut err = None;
        for _ in 0..2048 {
            if let Err(e) = manager.write_bytes(id, &chunk) {
                err = Some(e);
                break;
            }
        }
        let elapsed = started.elapsed();
        let err = err.expect("stalled PTY writer queue grew without bound");
        assert!(err.contains("queue is full"), "unexpected error: {err}");
        assert!(
            elapsed < Duration::from_secs(2),
            "writes blocked caller for {elapsed:?}"
        );
        let pending = manager
            .sessions
            .lock()
            .unwrap()
            .get(&id)
            .expect("session")
            .pending
            .load(Ordering::Acquire);
        assert!(
            pending <= MAX_PENDING_WRITE_BYTES,
            "pending bytes {pending} exceeded cap {MAX_PENDING_WRITE_BYTES}"
        );
        // Writing after the queue is full must keep failing fast, not block.
        let rejected_at = Instant::now();
        assert!(manager.write_bytes(id, b"x").is_err());
        assert!(rejected_at.elapsed() < Duration::from_millis(250));
        manager.close(id).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pty_close_reaps_child_without_zombie() {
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
        let pid = {
            let sessions = manager.sessions.lock().unwrap();
            sessions.get(&id).expect("session").pid.expect("child pid")
        };
        assert!(pid_exists(pid as i32), "child should be alive");
        manager.close(id).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while pid_exists(pid as i32) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !pid_exists(pid as i32),
            "child {pid} was left as a zombie after close()"
        );
        assert!(!manager.sessions.lock().unwrap().contains_key(&id));
    }

    #[test]
    fn signal_target_rejects_invalid_pids_for_sighup() {
        let hup = libc::SIGHUP;
        assert_eq!(signal_target(0, false), None);
        assert_eq!(signal_target(0, true), None);
        assert_eq!(signal_target(1, false), None);
        assert_eq!(signal_target(1, true), None);
        assert_eq!(signal_target(i32::MAX as u32 + 1, false), None);
        assert_eq!(signal_target(i32::MAX as u32 + 1, true), None);
        assert_eq!(signal_target(u32::MAX, false), None);
        assert_eq!(signal_target(u32::MAX, true), None);
        assert_eq!(signal_target(2, false), Some(2));
        assert_eq!(signal_target(2, true), Some(-2));
        assert_eq!(signal_target(i32::MAX as u32, false), Some(i32::MAX));
        assert_eq!(signal_target(i32::MAX as u32, true), Some(-i32::MAX));
        // Calling the signalling helper with invalid PIDs is a no-op (should
        // never panic or deliver SIGHUP to init/our own process group).
        signal_process(0, hup, false);
        signal_process(0, hup, true);
        signal_process(1, hup, false);
        signal_process(1, hup, true);
        signal_process(i32::MAX as u32 + 1, hup, false);
        signal_process(i32::MAX as u32 + 1, hup, true);
        signal_process(u32::MAX, hup, false);
        signal_process(u32::MAX, hup, true);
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
    fn pid_exists(pid: i32) -> bool {
        // SAFETY: signal 0 only probes whether the process exists.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    #[test]
    fn pty_exit_event_reports_shell_code() {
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
        manager.write(id, "exit 7\n").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut code = None;
        while Instant::now() < deadline && code.is_none() {
            if let Ok(PtyEvent::Exit { code: c }) = rx.recv_timeout(Duration::from_millis(200)) {
                code = Some(c);
            }
        }
        assert_eq!(
            code,
            Some(Some(7)),
            "reader thread did not wait for exit status"
        );
        manager.close(id).unwrap();
    }

    #[test]
    fn reap_session_kills_process_group_on_timeout() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("darky-pty-reap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let child_pid_file = dir.join("child.pid");
        let script = dir.join("group.sh");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\ntrap '' HUP\nsh -c 'trap \"\" HUP; echo $$ > {}; while :; do sleep 1; done' &\nwhile :; do sleep 1; done\n",
                child_pid_file.display()
            ),
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();

        let manager = PtyManager::new();
        let id = manager
            .spawn(
                Some(script.to_string_lossy().into_owned()),
                None,
                80,
                24,
                0,
                0,
                false,
                |_| {},
            )
            .expect("spawn group script");
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut child_pid: Option<i32> = None;
        while Instant::now() < deadline && child_pid.is_none() {
            if let Ok(text) = std::fs::read_to_string(&child_pid_file) {
                child_pid = text.trim().parse().ok();
            }
            if child_pid.is_none() {
                thread::sleep(Duration::from_millis(20));
            }
        }
        let child_pid = child_pid.expect("child pid file");
        assert!(pid_exists(child_pid), "grandchild should be running");
        let session = {
            let mut sessions = manager.sessions.lock().unwrap();
            sessions.remove(&id).expect("session")
        };
        reap_session(session, Duration::from_millis(80));
        let deadline = Instant::now() + Duration::from_secs(2);
        while pid_exists(child_pid) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !pid_exists(child_pid),
            "grandchild survived process-group kill"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
