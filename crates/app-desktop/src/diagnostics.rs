//! Logging, crash reports and sanitized diagnostic export.
use std::path::{Path, PathBuf};

/// Initialise `tracing` with a daily-rotating file in the config dir (keeps 7 files).
pub fn init_logging(dir: &Path) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::prelude::*;
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs).ok()?;
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("git-herder")
        .filename_suffix("log")
        .max_log_files(7)
        .build(&logs)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter =
        tracing_subscriber::EnvFilter::try_from_env("GIT_HERDER_LOG").unwrap_or_else(|_| "info".into());
    tracing_subscriber::registry()
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(writer)
                .with_ansi(false),
        )
        .try_init()
        .ok()?;
    Some(guard)
}

/// Write a crash report on panic; the next launch offers to restore the session.
pub fn install_crash_handler(dir: PathBuf) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let report = format!(
            "Git Herder {} crashed\nthread: {}\n{}\n\nbacktrace:\n{}\n",
            env!("CARGO_PKG_VERSION"),
            std::thread::current().name().unwrap_or("?"),
            info,
            std::backtrace::Backtrace::force_capture()
        );
        let _ = std::fs::create_dir_all(dir.join("crashes"));
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = std::fs::write(
            dir.join("crashes").join(format!("crash-{stamp}.txt")),
            sanitize(&report),
        );
        tracing::error!("panic: {info}");
        default(info);
    }));
}

/// Newest crash report, if any (shown once after a crash).
pub fn latest_crash(dir: &Path) -> Option<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir.join("crashes"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    v.sort();
    v.pop()
}

/// Remove personal data from text before it leaves the machine: home directory,
/// user name, e-mail addresses, credentials in URLs and long hex tokens.
pub fn sanitize(text: &str) -> String {
    let mut s = text.to_owned();
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = home.to_string_lossy().into_owned();
        if home.len() > 1 {
            s = s.replace(&home, "~");
        }
    }
    if let Ok(user) = std::env::var("USER").or_else(|_| std::env::var("USERNAME"))
        && user.len() > 2
    {
        s = s.replace(&user, "<user>");
    }
    let mut out = String::with_capacity(s.len());
    for token in split_keep(&s) {
        out.push_str(&scrub(token));
    }
    out
}

fn split_keep(s: &str) -> Vec<&str> {
    let mut v = Vec::new();
    let mut start = 0;
    for (i, c) in s.char_indices() {
        if c.is_whitespace() || "\"'<>(),;".contains(c) {
            if start < i {
                v.push(&s[start..i]);
            }
            v.push(&s[i..i + c.len_utf8()]);
            start = i + c.len_utf8();
        }
    }
    if start < s.len() {
        v.push(&s[start..]);
    }
    v
}

/// Query parameters whose value is a secret whatever its length.
fn secret_param(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "passwd",
        "pwd",
        "key",
        "auth",
        "signature",
        "sig",
        "code",
    ]
    .iter()
    .any(|w| n.contains(w))
}

/// `?access_token=abc&x=1` → `?access_token=<secret>&x=1`.
fn scrub_query(t: &str) -> Option<String> {
    let (base, query) = t.split_once('?')?;
    let parts: Vec<String> = query
        .split('&')
        .map(|kv| match kv.split_once('=') {
            Some((k, v)) if !v.is_empty() && secret_param(k) => format!("{k}=<secret>"),
            _ => kv.to_owned(),
        })
        .collect();
    Some(format!("{base}?{}", parts.join("&")))
}

fn scrub(t: &str) -> String {
    if let Some(q) = scrub_query(t)
        && q != t
    {
        return scrub(&q);
    }
    if t.contains("://")
        && let Some((scheme, rest)) = t.split_once("://")
        && let Some((cred, host)) = rest.split_once('@')
        && !cred.contains('/')
    {
        return format!("{scheme}://<credentials>@{host}");
    }
    if let Some((local, domain)) = t.split_once('@')
        && !local.is_empty()
        && domain.contains('.')
        && !t.contains('/')
        && !t.contains(':')
    {
        return "<email>".into();
    }
    if !t.contains("://")
        && let Some((k, sep, v)) = t
            .split_once('=')
            .map(|(k, v)| (k, '=', v))
            .or_else(|| t.split_once(':').map(|(k, v)| (k, ':', v)))
    {
        if !v.is_empty() && secret_param(k) {
            return format!("{k}{sep}<secret>");
        }
        return format!("{k}{sep}{}", scrub(v));
    }
    let is_jwt = t.starts_with("eyJ") && t.len() >= 30 && t.matches('.').count() == 2;
    let known_prefix = [
        "sk-", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "AKIA",
    ]
    .iter()
    .any(|p| t.starts_with(p) && t.len() >= 16);
    if is_jwt || known_prefix {
        return "<token>".into();
    }
    let hexish = t.len() >= 32
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    let has_digit = t.chars().any(|c| c.is_ascii_digit());
    let is_oid = (t.len() == 40 || t.len() == 64) && t.chars().all(|c| c.is_ascii_hexdigit());
    if hexish && has_digit && !is_oid {
        return "<token>".into();
    }
    t.to_owned()
}

/// Bundle recent logs (sanitized) into one text file for a bug report.
pub fn export_diagnostics(dir: &Path, dest: &Path, extra: &str) -> std::io::Result<()> {
    let mut out = format!(
        "Git Herder {}\nOS: {} {}\n\n{}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        extra
    );
    let mut logs: Vec<PathBuf> = std::fs::read_dir(dir.join("logs"))
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    logs.sort();
    for p in logs.iter().rev().take(2) {
        if let Ok(t) = std::fs::read_to_string(p) {
            let tail: Vec<&str> = t.lines().rev().take(2_000).collect();
            out.push_str(&format!(
                "\n==== {} ====\n",
                p.file_name().unwrap_or_default().to_string_lossy()
            ));
            for l in tail.into_iter().rev() {
                out.push_str(l);
                out.push('\n');
            }
        }
    }
    if let Some(c) = latest_crash(dir)
        && let Ok(t) = std::fs::read_to_string(c)
    {
        out.push_str("\n==== last crash ====\n");
        out.push_str(&t);
    }
    std::fs::write(dest, sanitize(&out))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sanitizes() {
        let s = scrub("https://user:ghp_secret@github.com/x/y.git");
        assert_eq!(s, "https://<credentials>@github.com/x/y.git");
        assert_eq!(scrub("dev@example.com"), "<email>");
        assert_eq!(scrub("ghp_abcdefghijklmnopqrstuvwxyz0123456789"), "<token>");
        let oid = "a".repeat(40);
        assert_eq!(scrub(&oid), oid, "commit ids are kept");
        assert_eq!(scrub("git@github.com:x/y.git"), "git@github.com:x/y.git");
        let t = sanitize("failed for (dev@example.com) at https://a:b@h/x");
        assert!(!t.contains("dev@example.com") && !t.contains("a:b@"), "{t}");
    }
}

#[cfg(test)]
mod query_tests {
    #[test]
    fn short_secrets_in_query_strings_are_removed() {
        let s = super::sanitize("GET https://h/x?access_token=abc123&page=2 and ?password=hunter2");
        assert!(!s.contains("abc123") && !s.contains("hunter2"), "{s}");
        assert!(s.contains("page=2"), "{s}");
        let kv = super::sanitize("API_KEY=sk-1234567890abcdef1234567890abcdef");
        assert!(!kv.contains("1234567890abcdef"), "{kv}");
        let jwt = super::sanitize("Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjMifQ.abcdef123456");
        assert!(!jwt.contains("eyJhbGci"), "{jwt}");
    }
}
