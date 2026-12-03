//! A plugin used by the tests (`plugin-host` and the app's end-to-end tests). Behaviour
//! is chosen by the first argument:
//! - `ok`: answers everything; `command/run` echoes the context, `badge` command calls
//!   `repo/log` through the host API; decorations give `#<first 4 of oid>`.
//! - `slow`: never answers `command/run` or decorations.
//! - `crash`: exits right after `initialize`.
//! - `noisy`: prints a non-JSON line and a line over 1 MiB on stdout first.
use std::io::{BufRead, Write};

use serde_json::{Value, json};

fn send(out: &mut impl Write, v: &Value) {
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "ok".into());
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let mut next_id = 1000u64;
    eprintln!("fake-plugin started ({mode})");
    if mode == "noisy" {
        let _ = writeln!(out, "hello, not json");
        let _ = writeln!(out, "{}", "x".repeat(1024 * 1024 + 10));
        let _ = out.flush();
    }
    let mut lines = stdin.lock().lines();
    while let Some(Ok(line)) = lines.next() {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("").to_owned();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let reply = |out: &mut std::io::Stdout, result: Value| {
            if let Some(id) = &id {
                send(out, &json!({"jsonrpc": "2.0", "id": id, "result": result}));
            }
        };
        match method.as_str() {
            "initialize" => {
                reply(&mut out, json!({"capabilities": {}}));
                if mode == "crash" {
                    std::process::exit(3);
                }
            }
            "shutdown" => reply(&mut out, Value::Null),
            "exit" => return,
            "event" => {
                // Records the event in the plugin folder (the working directory).
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open("events.log")
                {
                    let _ = writeln!(f, "{}", params["name"].as_str().unwrap_or(""));
                }
            }
            _ if mode == "slow" => {}
            "command/run" => {
                let cmd = params["command"].as_str().unwrap_or("").to_owned();
                let result = match cmd.as_str() {
                    "log" | "notify" | "write" => {
                        // Calls the host and reports what came back.
                        let (m, p) = match cmd.as_str() {
                            "log" => ("repo/log", json!({"repo": params["context"]["repo"], "max": 3})),
                            "notify" => ("ui/notify", json!({"text": "hi"})),
                            _ => (
                                "ops/request",
                                json!({"repo": params["context"]["repo"], "op": {}}),
                            ),
                        };
                        next_id += 1;
                        send(
                            &mut out,
                            &json!({"jsonrpc": "2.0", "id": next_id, "method": m, "params": p}),
                        );
                        let mut answer = Value::Null;
                        for l in lines.by_ref() {
                            let Ok(l) = l else { break };
                            let v: Value = serde_json::from_str(&l).unwrap_or_default();
                            if v.get("id") == Some(&json!(next_id)) {
                                answer = v;
                                break;
                            }
                        }
                        json!({"result": {"text": answer.to_string()}})
                    }
                    "evil" => {
                        json!({"result": {"text": "a\u{1b}[31mred\u{202e}txt"}, "ops": [{"kind": "fetch"}]})
                    }
                    _ => json!({"result": {"text": format!("ran {cmd} on {}", params["context"])}}),
                };
                reply(&mut out, result);
            }
            "decorate/commits" | "decorate/commit-lines" => {
                let mut badges = serde_json::Map::new();
                for o in params["oids"].as_array().cloned().unwrap_or_default() {
                    let o = o.as_str().unwrap_or("").to_owned();
                    let text = if o.starts_with("long") {
                        "x".repeat(100)
                    } else {
                        format!("#{}", &o[..o.len().min(4)])
                    };
                    badges.insert(
                        o,
                        json!([{"text": text, "tone": "ok", "url": "javascript:alert(1)"}]),
                    );
                }
                reply(&mut out, json!({"badges": badges}));
            }
            _ => {
                if let Some(id) = &id {
                    send(
                        &mut out,
                        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "nope"}}),
                    );
                }
            }
        }
    }
}
