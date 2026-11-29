//! POSIX PTY process session manager and headless loopback terminal handle.

#[cfg(unix)]
use std::io::Write;
#[cfg(unix)]
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::emulator::{TerminalEmulator, TerminalSnapshot, DEFAULT_MAX_SCROLLBACK};
use crate::profile::TerminalProfile;

/// Configurable spawn options for [`PtyTerminal::spawn_with_options`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtySpawnOptions {
    /// Working directory for the spawned shell (falls back to current directory if invalid).
    pub cwd: String,
    /// Initial terminal width in character columns (minimum 20).
    pub cols: u16,
    /// Initial terminal height in character rows (minimum 4).
    pub rows: u16,
    /// `TERM` environment variable (default `"xterm-256color"`).
    pub term: String,
    /// `TERM_PROGRAM` environment variable (default `"StrataTerminal"`).
    pub term_program: String,
    /// `TERM_PROGRAM_VERSION` environment variable (default crate version).
    pub term_program_version: String,
    /// Maximum lines retained in the scrollback ring buffer (default `3000`).
    pub max_scrollback: usize,
    /// Extra environment variables injected into the spawned child process.
    pub env: Vec<(String, String)>,
}

impl Default for PtySpawnOptions {
    fn default() -> Self {
        Self {
            cwd: ".".to_string(),
            cols: 80,
            rows: 24,
            term: "xterm-256color".to_string(),
            term_program: "StrataTerminal".to_string(),
            term_program_version: env!("CARGO_PKG_VERSION").to_string(),
            max_scrollback: DEFAULT_MAX_SCROLLBACK,
            env: Vec::new(),
        }
    }
}

/// Live OS PTY terminal session (or deterministic headless emulator) with thread-safe snapshots.
pub struct PtyTerminal {
    emulator: Arc<Mutex<TerminalEmulator>>,
    revision: Arc<AtomicU64>,
    alive: Arc<AtomicBool>,
    headless_echo: bool,
    #[cfg(unix)]
    writer: Option<Arc<Mutex<std::fs::File>>>,
    #[cfg(unix)]
    master_fd: Option<std::os::unix::io::RawFd>,
    #[cfg(unix)]
    child_pid: i32,
}

impl PtyTerminal {
    /// Spawns a real interactive shell on a POSIX PTY at `cwd` with `(cols, rows)`.
    pub fn spawn(profile: &TerminalProfile, cwd: &str, cols: u16, rows: u16) -> Result<Self, String> {
        Self::spawn_with_options(
            profile,
            &PtySpawnOptions {
                cwd: cwd.to_string(),
                cols,
                rows,
                ..Default::default()
            },
        )
    }

    /// Spawns a real interactive shell on a POSIX PTY using detailed [`PtySpawnOptions`].
    pub fn spawn_with_options(
        profile: &TerminalProfile,
        options: &PtySpawnOptions,
    ) -> Result<Self, String> {
        #[cfg(unix)]
        {
            Self::spawn_unix(profile, options)
        }
        #[cfg(not(unix))]
        {
            let _ = profile;
            let emu = Arc::new(Mutex::new(TerminalEmulator::with_scrollback(
                options.cols as usize,
                options.rows as usize,
                options.max_scrollback,
            )));
            Ok(Self {
                emulator: emu,
                revision: Arc::new(AtomicU64::new(1)),
                alive: Arc::new(AtomicBool::new(false)),
                headless_echo: false,
            })
        }
    }

    /// Creates an in-memory headless terminal backed directly by [`TerminalEmulator`] without
    /// spawning an OS subprocess. Useful for log viewers, deterministic tests, and custom transports.
    ///
    /// When `local_echo` is `true`, [`Self::write_bytes`] feeds written bytes back into the emulator.
    pub fn new_headless(cols: u16, rows: u16, local_echo: bool) -> Self {
        let emu = Arc::new(Mutex::new(TerminalEmulator::new(
            cols as usize,
            rows as usize,
        )));
        Self {
            emulator: emu,
            revision: Arc::new(AtomicU64::new(1)),
            alive: Arc::new(AtomicBool::new(true)),
            headless_echo: local_echo,
            #[cfg(unix)]
            writer: None,
            #[cfg(unix)]
            master_fd: None,
            #[cfg(unix)]
            child_pid: 0,
        }
    }

    /// Feeds raw ANSI/VT100 output bytes directly into the underlying emulator and increments
    /// [`Self::revision`].
    pub fn feed_output(&self, bytes: &[u8]) -> Vec<u8> {
        if bytes.is_empty() {
            return Vec::new();
        }
        let replies = if let Ok(mut emu) = self.emulator.lock() {
            emu.process_bytes(bytes)
        } else {
            Vec::new()
        };
        self.revision.fetch_add(1, Ordering::Release);
        replies
    }

    #[cfg(unix)]
    fn spawn_unix(profile: &TerminalProfile, options: &PtySpawnOptions) -> Result<Self, String> {
        use std::ffi::CStr;
        use std::fs::File;
        use std::io::Read;
        use std::os::unix::io::FromRawFd;
        use std::os::unix::process::CommandExt;
        use std::process::{Command, Stdio};

        let cols = options.cols.max(20);
        let rows = options.rows.max(4);

        // 1. Open POSIX PTY master/slave pair
        let (master_fd, slave_fd) = unsafe {
            let m = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
            if m < 0 {
                return Err(format!(
                    "posix_openpt failed: {}",
                    std::io::Error::last_os_error()
                ));
            }
            if libc::grantpt(m) != 0 || libc::unlockpt(m) != 0 {
                libc::close(m);
                return Err(format!(
                    "grantpt/unlockpt failed: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let _ = libc::fcntl(m, libc::F_SETFD, libc::FD_CLOEXEC);
            let name_ptr = libc::ptsname(m);
            if name_ptr.is_null() {
                libc::close(m);
                return Err("ptsname returned null".to_string());
            }
            let slave_name = CStr::from_ptr(name_ptr).to_owned();
            let s = libc::open(slave_name.as_ptr(), libc::O_RDWR | libc::O_NOCTTY);
            if s < 0 {
                libc::close(m);
                return Err(format!(
                    "open(pty slave) failed: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let ws = libc::winsize {
                ws_row: rows,
                ws_col: cols,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            let _ = libc::ioctl(m, libc::TIOCSWINSZ, &ws);
            (m, s)
        };

        // 2. Duplicate slave fd for stdin, stdout, stderr
        let (stdin_fd, stdout_fd, stderr_fd) = unsafe {
            let s_in = libc::dup(slave_fd);
            let s_out = libc::dup(slave_fd);
            let s_err = libc::dup(slave_fd);
            if s_in < 0 || s_out < 0 || s_err < 0 {
                if s_in >= 0 {
                    libc::close(s_in);
                }
                if s_out >= 0 {
                    libc::close(s_out);
                }
                if s_err >= 0 {
                    libc::close(s_err);
                }
                libc::close(slave_fd);
                libc::close(master_fd);
                return Err("Failed duplicating PTY slave descriptors".to_string());
            }
            (s_in, s_out, s_err)
        };

        let mut cmd = Command::new(&profile.program);
        cmd.args(&profile.args);
        if Path::new(&options.cwd).is_dir() {
            cmd.current_dir(&options.cwd);
        }
        cmd.env("TERM", &options.term);
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", &options.term_program);
        cmd.env("TERM_PROGRAM_VERSION", &options.term_program_version);
        if std::env::var_os("LANG").is_none() {
            cmd.env("LANG", "C.UTF-8");
        }
        for (k, v) in &options.env {
            cmd.env(k, v);
        }

        unsafe {
            cmd.stdin(Stdio::from_raw_fd(stdin_fd));
            cmd.stdout(Stdio::from_raw_fd(stdout_fd));
            cmd.stderr(Stdio::from_raw_fd(stderr_fd));
            cmd.pre_exec(move || {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // Make slave PTY our controlling terminal (needed for job control & Ctrl+C).
                let _ = libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                Ok(())
            });
        }

        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => unsafe {
                libc::close(slave_fd);
                libc::close(master_fd);
                return Err(format!("Failed spawning shell '{}': {e}", profile.program));
            },
        };
        let child_pid = child.id() as i32;

        // Close parent's copy of slave fd so EOF fires cleanly when shell exits.
        unsafe {
            libc::close(slave_fd);
        }

        // Duplicate master fd for independent reader thread vs writer handle.
        let read_fd = unsafe { libc::dup(master_fd) };
        if read_fd < 0 {
            unsafe {
                libc::close(master_fd);
            }
            return Err("Failed duplicating PTY master fd".to_string());
        }
        unsafe {
            let _ = libc::fcntl(read_fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }

        let writer_file = unsafe { File::from_raw_fd(master_fd) };
        let mut reader_file = unsafe { File::from_raw_fd(read_fd) };

        let emulator = Arc::new(Mutex::new(TerminalEmulator::with_scrollback(
            cols as usize,
            rows as usize,
            options.max_scrollback,
        )));
        let revision = Arc::new(AtomicU64::new(1));
        let alive = Arc::new(AtomicBool::new(true));
        let writer = Arc::new(Mutex::new(writer_file));

        let emu_bg = Arc::clone(&emulator);
        let rev_bg = Arc::clone(&revision);
        let alive_bg = Arc::clone(&alive);
        let writer_bg = Arc::clone(&writer);

        std::thread::Builder::new()
            .name(format!("strata-pty-{}", profile.id))
            .spawn(move || {
                let mut child_guard = child;
                let mut buf = [0u8; 4096];
                loop {
                    match reader_file.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let replies = if let Ok(mut emu) = emu_bg.lock() {
                                emu.process_bytes(&buf[..n])
                            } else {
                                Vec::new()
                            };
                            if !replies.is_empty() {
                                if let Ok(mut w) = writer_bg.lock() {
                                    let _ = w.write_all(&replies);
                                    let _ = w.flush();
                                }
                            }
                            rev_bg.fetch_add(1, Ordering::Release);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                let _ = child_guard.wait();
                alive_bg.store(false, Ordering::Release);
                if let Ok(mut emu) = emu_bg.lock() {
                    let _ = emu.process_bytes(b"\r\n\x1b[90m[Process exited]\x1b[0m\r\n");
                }
                rev_bg.fetch_add(1, Ordering::Release);
            })
            .map_err(|e| format!("Failed spawning PTY reader thread: {e}"))?;

        Ok(Self {
            emulator,
            revision,
            alive,
            headless_echo: false,
            writer: Some(writer),
            master_fd: Some(master_fd),
            child_pid,
        })
    }

    /// Monotonically increasing revision bumped whenever PTY output, scrollback, or grid size changes.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Returns `true` while the underlying shell process (or headless session) is active.
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    /// Writes raw input bytes to the PTY child process (or echoes locally in headless echo mode).
    pub fn write_bytes(&self, data: &[u8]) {
        if data.is_empty() || !self.is_alive() {
            return;
        }
        if let Ok(mut emu) = self.emulator.lock() {
            emu.scroll_to_bottom();
        }
        #[cfg(unix)]
        if let Some(ref writer) = self.writer {
            if let Ok(mut w) = writer.lock() {
                let _ = w.write_all(data);
                let _ = w.flush();
            }
            return;
        }
        if self.headless_echo {
            let _ = self.feed_output(data);
        }
    }

    /// Pastes text cleanly into the shell, wrapping in bracketed paste markers when enabled.
    pub fn paste_text(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        let bracketed = self
            .emulator
            .lock()
            .map(|e| e.bracketed_paste())
            .unwrap_or(false);
        if bracketed {
            let mut payload = Vec::with_capacity(text.len() + 16);
            payload.extend_from_slice(b"\x1b[200~");
            payload.extend_from_slice(text.as_bytes());
            payload.extend_from_slice(b"\x1b[201~");
            self.write_bytes(&payload);
        } else {
            self.write_bytes(text.as_bytes());
        }
    }

    /// Resizes the terminal grid and signals `TIOCSWINSZ` to the live OS PTY child process.
    pub fn resize(&self, cols: u16, rows: u16) {
        let cols = cols.max(20);
        let rows = rows.max(4);
        if let Ok(mut emu) = self.emulator.lock() {
            if emu.cols == cols as usize && emu.rows == rows as usize {
                return;
            }
            emu.resize(cols as usize, rows as usize);
        }
        #[cfg(unix)]
        if let Some(master_fd) = self.master_fd {
            if self.is_alive() {
                let ws = libc::winsize {
                    ws_row: rows,
                    ws_col: cols,
                    ws_xpixel: 0,
                    ws_ypixel: 0,
                };
                unsafe {
                    let _ = libc::ioctl(master_fd, libc::TIOCSWINSZ, &ws);
                }
            }
        }
        self.revision.fetch_add(1, Ordering::Release);
    }

    /// Clears scrollback and visible screen, sending `Ctrl+L` so shells redraw their prompt.
    pub fn clear(&self) {
        if let Ok(mut emu) = self.emulator.lock() {
            emu.clear_scrollback_and_screen();
        }
        self.write_bytes(&[0x0c]);
        self.revision.fetch_add(1, Ordering::Release);
    }

    /// Scrolls the viewport by `delta` lines (positive scrolls up into scrollback history).
    pub fn scroll_lines(&self, delta: isize) {
        if let Ok(mut emu) = self.emulator.lock() {
            emu.scroll_lines(delta);
        }
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn scroll_to_bottom(&self) {
        if let Ok(mut emu) = self.emulator.lock() {
            emu.scroll_to_bottom();
        }
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn app_cursor_keys(&self) -> bool {
        self.emulator
            .lock()
            .map(|e| e.app_cursor_keys())
            .unwrap_or(false)
    }

    pub fn dynamic_title(&self) -> Option<String> {
        self.emulator
            .lock()
            .ok()
            .and_then(|e| e.title().map(str::to_string))
    }

    pub fn snapshot(&self) -> TerminalSnapshot {
        let alive = self.is_alive();
        self.emulator
            .lock()
            .map(|e| e.snapshot(alive))
            .unwrap_or(TerminalSnapshot {
                cols: 80,
                rows: 12,
                lines: Vec::new(),
                cursor_row: 0,
                cursor_col: 0,
                cursor_visible: false,
                title: None,
                scroll_offset: 0,
                max_scroll: 0,
                alive,
            })
    }

    pub fn visible_plain_text(&self) -> String {
        self.emulator
            .lock()
            .map(|e| e.visible_plain_text())
            .unwrap_or_default()
    }
}

#[cfg(unix)]
impl Drop for PtyTerminal {
    fn drop(&mut self) {
        if self.child_pid > 0 && self.is_alive() {
            unsafe {
                let _ = libc::kill(self.child_pid, libc::SIGHUP);
            }
        }
    }
}
