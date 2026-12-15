use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::thread;

/// Events sent from a PTY session to the UI.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PtyEvent {
    Data { data: String },
    Exit { code: Option<i32> },
    Error { message: String },
}

struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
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

    /// Resolve the shell command the same way for spawning and for the tab title.
    pub fn resolve_shell(shell: Option<&str>) -> String {
        shell
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| std::env::var("SHELL").ok().filter(|value| !value.is_empty()))
            .unwrap_or_else(|| "/bin/bash".to_string())
    }

    pub fn spawn<F>(
        &self,
        shell: Option<String>,
        cwd: Option<String>,
        cols: u16,
        rows: u16,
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
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| format!("could not open PTY: {err}"))?;

        let shell = Self::resolve_shell(shell.as_deref());
        let mut cmd = CommandBuilder::new(shell);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "darky-terminal");
        cmd.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
        cmd.env("COLORFGBG", "15;0");
        if let Some(dir) = cwd.filter(|value| !value.is_empty()) {
            cmd.cwd(dir);
        } else if let Some(home) = std::env::var_os("HOME").filter(|value| !value.is_empty()) {
            cmd.cwd(home);
        }

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|err| format!("could not start shell: {err}"))?;
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|err| format!("could not read from PTY: {err}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|err| format!("could not write to PTY: {err}"))?;

        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        thread::Builder::new()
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
                            let data = STANDARD.encode(&buf[..n]);
                            on_event(PtyEvent::Data { data });
                        }
                        Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                        Err(err) => {
                            if err.kind() != ErrorKind::UnexpectedEof {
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
            .map_err(|err| format!("could not start PTY reader: {err}"))?;

        let mut sessions = self.sessions.lock().map_err(|_| "PTY lock poisoned")?;
        sessions.insert(
            id,
            PtySession {
                master: pair.master,
                writer,
                child,
            },
        );
        Ok(id)
    }

    pub fn write(&self, id: u32, data: &str) -> Result<(), String> {
        let mut sessions = self.sessions.lock().map_err(|_| "PTY lock poisoned")?;
        let session = sessions.get_mut(&id).ok_or("unknown terminal session")?;
        session
            .writer
            .write_all(data.as_bytes())
            .and_then(|_| session.writer.flush())
            .map_err(|err| format!("could not write to shell: {err}"))
    }

    pub fn resize(&self, id: u32, cols: u16, rows: u16) -> Result<(), String> {
        let sessions = self.sessions.lock().map_err(|_| "PTY lock poisoned")?;
        let session = sessions.get(&id).ok_or("unknown terminal session")?;
        session
            .master
            .resize(PtySize {
                rows: rows.max(2),
                cols: cols.max(2),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| format!("could not resize terminal: {err}"))
    }

    pub fn close(&self, id: u32) -> Result<(), String> {
        let mut sessions = self.sessions.lock().map_err(|_| "PTY lock poisoned")?;
        if let Some(mut session) = sessions.remove(&id) {
            let _ = session.child.kill();
            let _ = session.child.wait();
        }
        Ok(())
    }

    pub fn close_all(&self) {
        if let Ok(mut sessions) = self.sessions.lock() {
            for (_, mut session) in sessions.drain() {
                let _ = session.child.kill();
                let _ = session.child.wait();
            }
        }
    }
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
                move |event| {
                    let _ = tx.send(event);
                },
            )
            .expect("spawn shell");
        manager.write(id, "printf 'DARKY_PTY_OK\\n'\n").unwrap();
        manager.resize(id, 100, 30).unwrap();

        let mut output = String::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < deadline && !output.contains("DARKY_PTY_OK") {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(PtyEvent::Data { data }) => {
                    let bytes = STANDARD.decode(data).unwrap();
                    output.push_str(&String::from_utf8_lossy(&bytes));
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
}
