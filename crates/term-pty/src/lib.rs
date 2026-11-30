//! `term-pty`: a pseudo-terminal running the user's shell plus a VT100 screen model.
//!
//! A [`Terminal`] owns the child process. Dropping it terminates the child and reaps
//! it, so closing a tab or quitting never leaves zombie processes. Output is parsed on
//! a reader thread into a `vt100` screen that the UI paints with
//! [`Terminal::snapshot`] (TrueColor, bold/italic/underline/inverse, cursor).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

#[derive(Debug, thiserror::Error)]
pub enum PtyError {
    #[error("pty: {0}")]
    Pty(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

fn pty_err(e: impl std::fmt::Display) -> PtyError {
    PtyError::Pty(e.to_string())
}

/// The user's default shell.
pub fn default_shell() -> String {
    if cfg!(windows) {
        std::env::var("COMSPEC").unwrap_or_else(|_| "powershell.exe".into())
    } else {
        std::env::var("SHELL").ok().filter(|s| Path::new(s).exists()).unwrap_or_else(|| "/bin/sh".into())
    }
}

#[derive(Clone, Debug)]
pub struct TerminalConfig {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub rows: u16,
    pub cols: u16,
    pub scrollback: usize,
    pub env: Vec<(String, String)>,
}

impl TerminalConfig {
    pub fn shell(cwd: impl Into<PathBuf>) -> Self {
        Self { program: default_shell(), args: Vec::new(), cwd: cwd.into(), rows: 24, cols: 80, scrollback: 10_000, env: Vec::new() }
    }
    pub fn command(program: impl Into<String>, args: &[&str], cwd: impl Into<PathBuf>) -> Self {
        Self { program: program.into(), args: args.iter().map(|a| (*a).to_owned()).collect(), ..Self::shell(cwd) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

impl From<vt100::Color> for Color {
    fn from(c: vt100::Color) -> Self {
        match c {
            vt100::Color::Default => Color::Default,
            vt100::Color::Idx(i) => Color::Indexed(i),
            vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
        }
    }
}

/// xterm 256-color palette lookup (0-15 use a neutral scheme).
pub fn indexed_rgb(i: u8) -> (u8, u8, u8) {
    const BASE: [(u8, u8, u8); 16] = [
        (0x1e, 0x1e, 0x1e), (0xcd, 0x31, 0x31), (0x0d, 0xbc, 0x79), (0xe5, 0xe5, 0x10),
        (0x24, 0x72, 0xc8), (0xbc, 0x3f, 0xbc), (0x11, 0xa8, 0xcd), (0xe5, 0xe5, 0xe5),
        (0x66, 0x66, 0x66), (0xf1, 0x4c, 0x4c), (0x23, 0xd1, 0x8b), (0xf5, 0xf5, 0x43),
        (0x3b, 0x8e, 0xea), (0xd6, 0x70, 0xd6), (0x29, 0xb8, 0xdb), (0xff, 0xff, 0xff),
    ];
    match i {
        0..=15 => BASE[i as usize],
        16..=231 => {
            let i = i - 16;
            let step = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            (step(i / 36), step((i / 6) % 6), step(i % 6))
        }
        _ => {
            let v = 8 + (i - 232) * 10;
            (v, v, v)
        }
    }
}

/// A run of cells sharing the same attributes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ScreenSnapshot {
    pub rows: Vec<Vec<Span>>,
    pub cursor: (u16, u16),
    pub cursor_visible: bool,
    pub title: String,
    pub scrollback_offset: usize,
}

impl ScreenSnapshot {
    pub fn text(&self) -> String {
        self.rows
            .iter()
            .map(|r| r.iter().map(|s| s.text.as_str()).collect::<String>().trim_end().to_owned())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// A running terminal session.
pub struct Terminal {
    parser: Arc<Mutex<vt100::Parser>>,
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    child: Mutex<Box<dyn Child + Send + Sync>>,
    reader: Option<JoinHandle<()>>,
    alive: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    pid: Option<u32>,
    pub cwd: PathBuf,
    size: Mutex<(u16, u16)>,
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminal").field("pid", &self.pid).field("cwd", &self.cwd).finish()
    }
}

impl Terminal {
    pub fn spawn(cfg: TerminalConfig) -> Result<Self, PtyError> {
        let system = native_pty_system();
        let pair = system
            .openpty(PtySize { rows: cfg.rows, cols: cfg.cols, pixel_width: 0, pixel_height: 0 })
            .map_err(pty_err)?;
        let mut cmd = CommandBuilder::new(&cfg.program);
        cmd.args(&cfg.args);
        cmd.cwd(&cfg.cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("GIT_HERDER_TERMINAL", "1");
        for (k, v) in &cfg.env {
            cmd.env(k, v);
        }
        let child = pair.slave.spawn_command(cmd).map_err(pty_err)?;
        drop(pair.slave);
        let pid = child.process_id();
        let mut reader = pair.master.try_clone_reader().map_err(pty_err)?;
        let writer = pair.master.take_writer().map_err(pty_err)?;
        let parser = Arc::new(Mutex::new(vt100::Parser::new(cfg.rows, cfg.cols, cfg.scrollback)));
        let alive = Arc::new(AtomicBool::new(true));
        let generation = Arc::new(AtomicU64::new(0));
        let reader_thread = {
            let parser = parser.clone();
            let alive = alive.clone();
            let generation = generation.clone();
            std::thread::Builder::new()
                .name("pty-reader".into())
                .spawn(move || {
                    let mut buf = [0u8; 16 * 1024];
                    loop {
                        match reader.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                parser.lock().process(&buf[..n]);
                                generation.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                    alive.store(false, Ordering::SeqCst);
                    generation.fetch_add(1, Ordering::Relaxed);
                })?
        };
        Ok(Self {
            parser,
            writer: Mutex::new(writer),
            master: Mutex::new(pair.master),
            child: Mutex::new(child),
            reader: Some(reader_thread),
            alive,
            generation,
            pid,
            cwd: cfg.cwd,
            size: Mutex::new((cfg.rows, cfg.cols)),
        })
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// Increments whenever the screen changes (cheap repaint check).
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    pub fn is_alive(&self) -> bool {
        if !self.alive.load(Ordering::SeqCst) {
            return false;
        }
        matches!(self.child.lock().try_wait(), Ok(None))
    }

    pub fn write(&self, bytes: &[u8]) -> Result<(), PtyError> {
        let mut w = self.writer.lock();
        w.write_all(bytes)?;
        w.flush()?;
        Ok(())
    }

    /// Paste text, honouring bracketed paste when the application enabled it.
    pub fn paste(&self, text: &str) -> Result<(), PtyError> {
        let bracketed = self.parser.lock().screen().bracketed_paste();
        if bracketed {
            self.write(format!("\x1b[200~{text}\x1b[201~").as_bytes())
        } else {
            self.write(text.replace("\r\n", "\r").replace('\n', "\r").as_bytes())
        }
    }

    pub fn resize(&self, rows: u16, cols: u16) -> Result<(), PtyError> {
        let rows = rows.max(2);
        let cols = cols.max(10);
        let mut size = self.size.lock();
        if *size == (rows, cols) {
            return Ok(());
        }
        *size = (rows, cols);
        self.master.lock().resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(pty_err)?;
        self.parser.lock().screen_mut().set_size(rows, cols);
        Ok(())
    }

    pub fn size(&self) -> (u16, u16) {
        *self.size.lock()
    }

    /// Scroll back `lines` into history (0 = live view).
    pub fn set_scrollback(&self, lines: usize) {
        self.parser.lock().screen_mut().set_scrollback(lines);
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> ScreenSnapshot {
        let p = self.parser.lock();
        let s = p.screen();
        let (rows, cols) = s.size();
        let mut out = Vec::with_capacity(rows as usize);
        for r in 0..rows {
            let mut row: Vec<Span> = Vec::new();
            for c in 0..cols {
                let Some(cell) = s.cell(r, c) else { continue };
                if cell.is_wide_continuation() {
                    continue;
                }
                let text = if cell.has_contents() { cell.contents().to_owned() } else { " ".to_owned() };
                let span = Span {
                    text,
                    fg: cell.fgcolor().into(),
                    bg: cell.bgcolor().into(),
                    bold: cell.bold(),
                    italic: cell.italic(),
                    underline: cell.underline(),
                    inverse: cell.inverse(),
                };
                match row.last_mut() {
                    Some(last) if last.fg == span.fg && last.bg == span.bg && last.bold == span.bold && last.italic == span.italic && last.underline == span.underline && last.inverse == span.inverse => {
                        last.text.push_str(&span.text)
                    }
                    _ => row.push(span),
                }
            }
            out.push(row);
        }
        ScreenSnapshot {
            rows: out,
            cursor: s.cursor_position(),
            cursor_visible: !s.hide_cursor(),
            title: String::new(),
            scrollback_offset: s.scrollback(),
        }
    }

    pub fn contents(&self) -> String {
        self.parser.lock().screen().contents()
    }

    /// Text between two cell positions (inclusive start, exclusive end), for copy.
    pub fn selection_text(&self, start: (u16, u16), end: (u16, u16)) -> String {
        let p = self.parser.lock();
        let (rows, cols) = p.screen().size();
        let (a, b) = if start <= end { (start, end) } else { (end, start) };
        let _ = rows;
        p.screen().contents_between(a.0, a.1, b.0, b.1.min(cols))
    }

    /// Wait until the screen contains `needle` (tests and "run in terminal").
    pub fn wait_for(&self, needle: &str, timeout: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if self.contents().contains(needle) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// Terminate the child (SIGHUP-like via kill) and reap it.
    pub fn kill(&self) {
        let mut child = self.child.lock();
        if matches!(child.try_wait(), Ok(None)) {
            let _ = child.kill();
        }
        // Reap to avoid zombies.
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            if !matches!(child.try_wait(), Ok(None)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = child.wait();
    }

    pub fn exit_code(&self) -> Option<u32> {
        self.child.lock().try_wait().ok().flatten().map(|s| s.exit_code())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.kill();
        // Closing the master makes the reader thread hit EOF.
        if let Some(h) = self.reader.take() {
            let start = Instant::now();
            while !h.is_finished() && start.elapsed() < Duration::from_secs(1) {
                std::thread::sleep(Duration::from_millis(5));
            }
            if h.is_finished() {
                let _ = h.join();
            }
        }
    }
}

/// A clickable link or path found in terminal text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub start: usize,
    pub end: usize,
    pub target: String,
    pub is_url: bool,
}

/// Find URLs and `path/to/file.ext[:line[:col]]` references in a line.
pub fn find_links(line: &str) -> Vec<Link> {
    let mut v = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < line.len() {
        if !line.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let rest = &line[i..];
        let is_url = rest.starts_with("https://") || rest.starts_with("http://");
        let word_start = i == 0 || bytes[i - 1].is_ascii_whitespace() || b"('\"".contains(&bytes[i - 1]);
        if is_url || word_start {
            let end = rest.find(|c: char| c.is_whitespace() || "'\"<>()".contains(c)).map_or(line.len(), |e| i + e);
            let token = line[i..end].trim_end_matches(['.', ',', ';']);
            let looks_path = !is_url
                && token.contains('.')
                && (token.contains('/') || token.contains('\\'))
                && token.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '.' || c == '/' || c == '~')
                && !token.contains("://");
            if is_url || looks_path {
                v.push(Link { start: i, end: i + token.len(), target: token.to_owned(), is_url });
                i = end.max(i + 1);
                continue;
            }
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    v
}

/// Case-insensitive search in screen text: `(row, column)` of each match.
pub fn search(text: &str, needle: &str) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    let n = needle.to_lowercase();
    text.lines()
        .enumerate()
        .flat_map(|(r, l)| {
            let lower = l.to_lowercase();
            lower.match_indices(&n).map(|(c, _)| (r, c)).collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_search() {
        let l = find_links("see https://example.com/x, and src/main.rs:12:3 or ./a.txt.");
        assert_eq!(l.len(), 3, "{l:?}");
        assert!(l[0].is_url && l[0].target == "https://example.com/x");
        assert_eq!(l[1].target, "src/main.rs:12:3");
        assert_eq!(l[2].target, "./a.txt");
        assert_eq!(search("Foo bar\nfoo", "FOO"), vec![(0, 0), (1, 0)]);
        assert_eq!(indexed_rgb(196), (255, 0, 0));
        assert_eq!(indexed_rgb(232), (8, 8, 8));
    }
}
