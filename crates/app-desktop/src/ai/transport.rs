//! Talking to the model: one request per task, through `curl` (shipped with Linux,
//! macOS and Windows 10+), so the app carries no TLS stack of its own. The URL, headers
//! (API key) and body go in a private temporary config file read with `curl -K`, never
//! on the command line where other processes could see them. Every request is counted
//! in [`REQUESTS`] (tests assert none happens while the assistant is off).
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use git_core::CancelToken;
use repo_store::{AiProvider, AiSettings};
use serde_json::{Value, json};

/// Requests sent to a model since start (all providers but `Fake`).
pub static REQUESTS: AtomicUsize = AtomicUsize::new(0);

const TIMEOUT: Duration = Duration::from_secs(180);
/// The Claude model used when none is configured.
pub const CLAUDE_MODEL: &str = "claude-opus-5-5";
const ANTHROPIC_VERSION: &str = "2026-10-21";

/// Defaults per provider: (base URL, model).
pub fn defaults(p: AiProvider) -> (&'static str, &'static str) {
    match p {
        AiProvider::Ollama => ("http://localhost:11434", "llama3.2"),
        AiProvider::OpenAiCompatible => ("http://localhost:8080", "local-model"),
        AiProvider::Claude => ("https://api.anthropic.com", CLAUDE_MODEL),
        AiProvider::Fake => ("", "fake"),
    }
}

fn or<'a>(s: &'a str, d: &'a str) -> &'a str {
    if s.trim().is_empty() { d } else { s.trim() }
}

/// The request for `prompt`: (url, headers, body).
pub fn request(s: &AiSettings, system: &str, prompt: &str) -> Result<(String, Vec<String>, Value), String> {
    let (url, model) = defaults(s.provider);
    let base = or(&s.base_url, url).trim_end_matches('/').to_owned();
    let model = or(&s.model, model).to_owned();
    let key = || {
        let var = or(&s.api_key_env, "ANTHROPIC_API_KEY");
        std::env::var(var).map_err(|_| format!("set the {var} environment variable to your API key"))
    };
    Ok(match s.provider {
        AiProvider::Ollama => (
            format!("{base}/api/chat"),
            vec!["Content-Type: application/json".into()],
            json!({
                "model": model,
                "stream": false,
                "messages": [{"role": "system", "content": system}, {"role": "user", "content": prompt}],
            }),
        ),
        AiProvider::OpenAiCompatible => {
            let mut h = vec!["Content-Type: application/json".to_owned()];
            if let Ok(k) = key() {
                h.push(format!("Authorization: Bearer {k}"));
            }
            (
                format!("{base}/v1/chat/completions"),
                h,
                json!({
                    "model": model,
                    "messages": [{"role": "system", "content": system}, {"role": "user", "content": prompt}],
                }),
            )
        }
        AiProvider::Claude => (
            format!("{base}/v1/messages"),
            vec![
                "Content-Type: application/json".into(),
                format!("x-api-key: {}", key()?),
                format!("anthropic-version: {ANTHROPIC_VERSION}"),
                // Refusals fall back to another model server-side instead of failing.
                "anthropic-beta: server-side-fallback-2026-07-01".into(),
            ],
            json!({
                "model": model,
                "max_tokens": 16000,
                "output_config": {"effort": "medium"},
                "fallbacks": "default",
                "system": system,
                "messages": [{"role": "user", "content": prompt}],
            }),
        ),
        AiProvider::Fake => (String::new(), Vec::new(), json!({"prompt": prompt})),
    })
}

/// The answer text of a response body.
pub fn parse(p: AiProvider, body: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| {
        format!(
            "unexpected answer: {}",
            body.chars().take(200).collect::<String>()
        )
    })?;
    if let Some(e) = v.get("error") {
        let msg = e
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_else(|| e.as_str().unwrap_or("error"));
        return Err(msg.to_owned());
    }
    let text = match p {
        AiProvider::Ollama => v
            .pointer("/message/content")
            .and_then(Value::as_str)
            .map(str::to_owned),
        AiProvider::OpenAiCompatible => v
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(str::to_owned),
        AiProvider::Claude => {
            if v.get("stop_reason").and_then(Value::as_str) == Some("refusal") {
                return Err("the model declined this request".into());
            }
            let t: Vec<&str> = v
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect();
            (!t.is_empty()).then(|| t.join(""))
        }
        AiProvider::Fake => None,
    };
    text.map(|t| t.trim().to_owned())
        .ok_or_else(|| "empty answer".into())
}

/// Deterministic stand-in: answers from the prompt itself.
fn fake(system: &str, prompt: &str) -> String {
    if system.contains("JSON") {
        let word = prompt
            .split_whitespace()
            .rev()
            .find(|w| w.len() > 3)
            .unwrap_or("fix");
        return format!(
            r#"{{"text": "{}", "content": false, "path": null}}"#,
            word.trim_matches(|c: char| !c.is_alphanumeric())
        );
    }
    let files = prompt.lines().filter(|l| l.starts_with("+++ b/")).count();
    format!("feat: update {files} files\n\nDrafted by the fake provider.")
}

const MAX_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;

fn check_curl_value(label: &str, value: &str) -> Result<(), String> {
    if value.chars().any(|c| matches!(c, '\r' | '\n' | '\0')) {
        return Err(format!("{label} contains invalid control characters"));
    }
    Ok(())
}

fn is_loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host_port = rest.split('/').next().unwrap_or("");
    if let Some(after) = host_port.strip_prefix("[::1]") {
        after.is_empty() || after.starts_with(':')
    } else {
        let host = host_port.split(':').next().unwrap_or("");
        host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1"
    }
}

/// Sends one request and returns the answer text.
pub fn ask(s: &AiSettings, system: &str, prompt: &str, cancel: &CancelToken) -> Result<String, String> {
    if s.provider == AiProvider::Fake {
        return Ok(fake(system, prompt));
    }
    let (url, headers, body) = request(s, system, prompt)?;
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("AI base URL must start with http:// or https://".into());
    }
    let has_key = headers.iter().any(|h| {
        let lower = h.to_ascii_lowercase();
        lower.starts_with("x-api-key:") || lower.starts_with("authorization:")
    });
    if has_key && url.starts_with("http://") && !is_loopback_http(&url) {
        return Err("API keys require https:// (http:// is only allowed for localhost)".into());
    }
    check_curl_value("url", &url)?;
    for h in &headers {
        check_curl_value("header", h)?;
    }
    let dir = tempfile::Builder::new()
        .prefix("gh-ai-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let body_path = dir.path().join("body.json");
    std::fs::write(&body_path, body.to_string()).map_err(|e| e.to_string())?;
    // curl config: one option per line, values quoted (backslashes and quotes escaped).
    let q = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    let mut cfg = format!(
        "url = {}\nrequest = \"POST\"\nsilent\nshow-error\nmax-time = {}\n",
        q(&url),
        TIMEOUT.as_secs()
    );
    for h in &headers {
        cfg.push_str(&format!("header = {}\n", q(h)));
    }
    cfg.push_str(&format!(
        "data-binary = {}\n",
        q(&format!("@{}", body_path.display()))
    ));
    let cfg_path = dir.path().join("curl.cfg");
    {
        let mut f = std::fs::OpenOptions::new();
        f.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            f.mode(0o600);
        }
        f.open(&cfg_path)
            .and_then(|mut f| f.write_all(cfg.as_bytes()))
            .map_err(|e| e.to_string())?;
    }
    REQUESTS.fetch_add(1, Ordering::SeqCst);
    let mut cmd = Command::new("curl");
    cmd.arg("-K")
        .arg(&cfg_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("curl: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("curl: missing stdout")?;
    let mut stderr = child.stderr.take().ok_or("curl: missing stderr")?;
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.by_ref().take(MAX_RESPONSE_BYTES).read_to_end(&mut buf);
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.by_ref().take(MAX_RESPONSE_BYTES).read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if cancel.is_cancelled() || start.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            let _ = (out_thread.join(), err_thread.join());
            return Err("cancelled".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let out = out_thread.join().unwrap_or_default();
    let err = err_thread.join().unwrap_or_default();
    if !status.success() {
        return Err(String::from_utf8_lossy(&err).trim().to_owned());
    }
    parse(s.provider, &String::from_utf8_lossy(&out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(p: AiProvider) -> AiSettings {
        AiSettings {
            enabled: true,
            provider: p,
            api_key_env: "GH_TEST_NO_SUCH_KEY".into(),
            ..Default::default()
        }
    }

    #[test]
    fn requests_per_provider() {
        let (url, h, b) = request(&settings(AiProvider::Ollama), "sys", "hi").unwrap();
        assert_eq!(url, "http://localhost:11434/api/chat");
        assert!(h.iter().all(|h| !h.contains("Authorization")));
        assert_eq!(b["messages"][1]["content"], "hi");
        // Claude needs the key: a clear error, nothing sent.
        let e = request(&settings(AiProvider::Claude), "sys", "hi").unwrap_err();
        assert!(e.contains("GH_TEST_NO_SUCH_KEY"));
    }

    #[test]
    fn answers_per_provider() {
        assert_eq!(
            parse(AiProvider::Ollama, r#"{"message":{"content":" hi "}}"#).unwrap(),
            "hi"
        );
        assert_eq!(
            parse(
                AiProvider::OpenAiCompatible,
                r#"{"choices":[{"message":{"content":"ok"}}]}"#
            )
            .unwrap(),
            "ok"
        );
        let claude = r#"{"stop_reason":"end_turn","content":[{"type":"thinking","thinking":""},{"type":"text","text":"feat: x"}]}"#;
        assert_eq!(parse(AiProvider::Claude, claude).unwrap(), "feat: x");
        assert!(parse(AiProvider::Claude, r#"{"stop_reason":"refusal","content":[]}"#).is_err());
        assert_eq!(
            parse(
                AiProvider::Claude,
                r#"{"type":"error","error":{"type":"x","message":"bad key"}}"#
            )
            .unwrap_err(),
            "bad key"
        );
    }

    #[test]
    fn rejects_bad_url_and_newline_injection() {
        let mut s = settings(AiProvider::Ollama);
        s.base_url = "file:///etc/passwd".into();
        let err = ask(&s, "sys", "hi", &CancelToken::new()).unwrap_err();
        assert!(err.contains("http://"));

        s.base_url = "http://localhost:11434\noutput = /tmp/pwn".into();
        let err = ask(&s, "sys", "hi", &CancelToken::new()).unwrap_err();
        assert!(err.contains("control characters"));
    }
}
