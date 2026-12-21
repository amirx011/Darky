use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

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
    child: Box<dyn Child + Send + Sync>,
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
        // Unbounded queue: the UI thread must never block on a stalled shell,
        // and typed input or terminal protocol replies must never be dropped.
        let (writer_tx, writer_rx) = std::sync::mpsc::channel::<Vec<u8>>();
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
            // Reap first so a reused PID can never leak an unrelated cwd.
            match session.child.try_wait() {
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
        session
            .writer
            .send(data.to_vec())
            .map_err(|_| "could not write to terminal: session closed".to_string())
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
