//! `plugin-host` against a real process (`fake-plugin`): manifests, consent, lazy start,
//! permissions, trust, timeouts and suspension, sanitizing, events, shutdown.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use plugin_host::*;
use serde_json::{Value, json};

const FAKE: &str = env!("CARGO_BIN_EXE_fake-plugin");

#[derive(Default)]
struct App {
    untrusted: Mutex<Vec<PathBuf>>,
    calls: Mutex<Vec<(String, String)>>,
    logs: Mutex<Vec<String>>,
}

impl HostApp for App {
    fn host_call(&self, plugin: &str, method: &str, _params: Value) -> Result<Value, RpcError> {
        self.calls.lock().push((plugin.into(), method.into()));
        Ok(json!({"commits": ["c3", "c2", "c1"]}))
    }
    fn is_trusted(&self, repo: &Path) -> bool {
        !self.untrusted.lock().iter().any(|p| p == repo)
    }
    fn log(&self, plugin: &str, line: &str) {
        self.logs.lock().push(format!("{plugin}: {line}"));
    }
    fn app_version(&self) -> String {
        "1.4.0".into()
    }
    fn language(&self) -> String {
        "en".into()
    }
}

fn write_plugin(root: &Path, id: &str, mode: &str, perms: &str, extra: &str) {
    let d = root.join(id);
    std::fs::create_dir_all(&d).unwrap();
    let cmd = FAKE.replace('\\', "\\\\");
    std::fs::write(
        d.join("plugin.toml"),
        format!(
            "id = \"{id}\"\nname = \"Plugin {id}\"\nversion = \"0.1.0\"\napi = 1\ncommand = [\"{cmd}\", \"{mode}\"]\npermissions = [{perms}]\n\n[[contributes.commands]]\nid = \"echo\"\ntitle = \"Echo\"\nwhen = \"commit\"\n\n[[contributes.decorations]]\nkind = \"commit-badge\"\n\n[[contributes.decorations]]\nkind = \"commit-line\"\n{extra}"
        ),
    )
    .unwrap();
}

fn host(root: &Path, enabled: &[&str]) -> (PluginHost, Arc<App>) {
    let app = Arc::new(App::default());
    let mut h = PluginHost::new(app.clone(), root.to_owned(), &HashMap::new());
    let mut consents = HashMap::new();
    for id in enabled {
        consents.insert((*id).to_owned(), h.set_enabled(id, true).unwrap());
    }
    h.timeouts.decorate = Duration::from_millis(400);
    h.timeouts.command = Duration::from_millis(800);
    (h, app)
}

fn ctx() -> Context {
    Context {
        repo: PathBuf::from("/repo"),
        commit: Some("abc123".into()),
        ..Default::default()
    }
}

#[test]
fn manifests_are_validated_and_broken_ones_listed() {
    let t = tempfile::tempdir().unwrap();
    write_plugin(t.path(), "good", "ok", "", "");
    std::fs::create_dir_all(t.path().join("bad")).unwrap();
    std::fs::write(
        t.path().join("bad/plugin.toml"),
        "id = \"Bad Id\"\nname = \"x\"\nversion = \"1\"\napi = 1\ncommand = [\"x\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(t.path().join("future")).unwrap();
    std::fs::write(
        t.path().join("future/plugin.toml"),
        "id = \"f\"\nname = \"x\"\nversion = \"1\"\napi = 9\ncommand = [\"x\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(t.path().join("nofile")).unwrap();
    let (ok, broken) = discover(t.path());
    assert_eq!(ok.len(), 1);
    assert_eq!(ok[0].manifest.contributes.commands[0].when, When::Commit);
    assert_eq!(broken.len(), 3, "{broken:?}");
    assert!(broken.iter().any(|b| b.error.to_string().contains("api 9")));
    assert!(Manifest::parse("id = \"a\"\nname = \"a\"\nversion = \"1\"\napi = 1\ncommand = []\n").is_err());
    assert!(
        Manifest::parse(
            "id = \"a\"\nname = \"a\"\nversion = \"1\"\napi = 1\ncommand = [\"x\"]\nunknown = 1\n"
        )
        .is_err()
    );
}

#[test]
fn off_until_consent_and_reconsent_after_a_change() {
    let t = tempfile::tempdir().unwrap();
    write_plugin(t.path(), "p", "ok", "\"notify\"", "");
    let app = Arc::new(App::default());
    let h = PluginHost::new(app.clone(), t.path().to_owned(), &HashMap::new());
    assert!(!h.list()[0].enabled);
    assert!(h.commands(When::Palette).is_empty());
    assert!(h.run_command("p", "echo", &ctx()).is_err());
    let key = h.set_enabled("p", true).unwrap();
    assert_eq!(h.commands(When::Commit).len(), 1);
    assert!(h.commands(When::Branch).is_empty());
    // Same manifest: still on after a reload with the stored consent.
    let consents = HashMap::from([("p".to_owned(), key)]);
    h.reload(&consents);
    assert!(h.list()[0].enabled);
    // More permissions: off again, flagged for re-consent.
    write_plugin(t.path(), "p", "ok", "\"notify\", \"write-repo\"", "");
    h.reload(&consents);
    let info = &h.list()[0];
    assert!(!info.enabled && info.needs_reconsent);
}

#[test]
fn lazy_start_command_and_sanitized_answers() {
    let t = tempfile::tempdir().unwrap();
    write_plugin(t.path(), "p", "ok", "\"write-repo\"", "");
    let (h, app) = host(t.path(), &["p"]);
    assert!(!h.list()[0].running, "not started before it is needed");
    let r = h.run_command("p", "echo", &ctx()).unwrap();
    assert!(r.result.unwrap().text.contains("abc123"));
    assert!(h.list()[0].running);
    assert!(app.logs.lock().iter().any(|l| l.contains("fake-plugin started")));
    let evil = h.run_command("p", "evil", &ctx()).unwrap();
    assert_eq!(evil.result.unwrap().text, "a[31mredtxt");
    assert_eq!(evil.ops.len(), 1);
    h.shutdown();
    assert!(!h.list()[0].running);
}

#[test]
fn host_calls_are_gated_by_permission_and_trust() {
    let t = tempfile::tempdir().unwrap();
    write_plugin(t.path(), "reader", "ok", "\"read-repo\"", "");
    write_plugin(t.path(), "plain", "ok", "", "");
    let (h, app) = host(t.path(), &["reader", "plain"]);
    let ok = h
        .run_command("reader", "log", &ctx())
        .unwrap()
        .result
        .unwrap()
        .text;
    assert!(ok.contains("c3"), "{ok}");
    let denied = h
        .run_command("plain", "log", &ctx())
        .unwrap()
        .result
        .unwrap()
        .text;
    assert!(denied.contains("read-repo permission"), "{denied}");
    let unknown = h
        .run_command("reader", "write", &ctx())
        .unwrap()
        .result
        .unwrap()
        .text;
    assert!(unknown.contains("write-repo"), "{unknown}");
    assert_eq!(
        app.calls.lock().len(),
        1,
        "only the permitted call reached the app"
    );
    // An untrusted repository: nothing runs at all.
    app.untrusted.lock().push(PathBuf::from("/repo"));
    assert!(
        h.run_command("reader", "echo", &ctx())
            .unwrap_err()
            .contains("not trusted")
    );
    assert!(
        h.decorate(
            DecorationKind::CommitBadge,
            Path::new("/repo"),
            &["abcdef".into()]
        )
        .is_empty()
    );
}

#[test]
fn decorations_are_cached_bounded_and_named() {
    let t = tempfile::tempdir().unwrap();
    write_plugin(t.path(), "p", "ok", "", "");
    let (h, _app) = host(t.path(), &["p"]);
    let repo = Path::new("/repo");
    let d = h.decorate(
        DecorationKind::CommitBadge,
        repo,
        &["abcdef".into(), "long1".into()],
    );
    let b = &d["abcdef"][0];
    assert_eq!(
        (b.plugin_name.as_str(), b.badge.text.as_str()),
        ("Plugin p", "#abcd")
    );
    assert_eq!(b.badge.url, None, "only http(s) links");
    assert_eq!(d["long1"][0].badge.text.chars().count(), 24);
    // Cached: a stopped plugin still decorates what it already answered.
    h.shutdown();
    let again = h.decorate(DecorationKind::CommitBadge, repo, &["abcdef".into()]);
    assert_eq!(again["abcdef"][0].badge.text, "#abcd");
    assert!(!h.list()[0].running);
    h.invalidate(repo);
    let lines = h.decorate(DecorationKind::CommitLine, repo, &["abcdef".into()]);
    assert_eq!(lines["abcdef"].len(), 1);
}

#[test]
fn a_hanging_plugin_is_dropped_then_suspended() {
    let t = tempfile::tempdir().unwrap();
    write_plugin(t.path(), "slow", "slow", "", "");
    let (h, _app) = host(t.path(), &["slow"]);
    let start = Instant::now();
    let d = h.decorate(
        DecorationKind::CommitBadge,
        Path::new("/repo"),
        &["abcdef".into()],
    );
    assert!(d.is_empty());
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "late answers are not awaited"
    );
    for _ in 1..STRIKES {
        assert!(
            h.run_command("slow", "echo", &ctx())
                .unwrap_err()
                .contains("in time")
        );
    }
    let info = &h.list()[0];
    assert!(info.suspended, "{info:?}");
    assert!(h.commands(When::Palette).is_empty());
    // Turning it on again clears the suspension.
    h.set_enabled("slow", true);
    assert!(!h.list()[0].suspended);
}

#[test]
fn crashes_and_garbage_do_not_hurt_the_host() {
    let t = tempfile::tempdir().unwrap();
    write_plugin(t.path(), "crash", "crash", "", "");
    write_plugin(t.path(), "noisy", "noisy", "", "");
    let (h, app) = host(t.path(), &["crash", "noisy"]);
    assert!(h.run_command("crash", "echo", &ctx()).is_err());
    assert!(
        h.list()
            .iter()
            .find(|p| p.id == "crash")
            .unwrap()
            .last_error
            .is_some()
    );
    let r = h.run_command("noisy", "echo", &ctx()).unwrap();
    assert!(r.result.is_some());
    let logs = app.logs.lock().join("\n");
    assert!(logs.contains("not JSON"), "{logs}");
    assert!(logs.contains("dropped"), "{logs}");
    write_plugin(t.path(), "missing", "ok", "", "");
    std::fs::write(
        t.path().join("missing/plugin.toml"),
        "id = \"missing\"\nname = \"m\"\nversion = \"1\"\napi = 1\ncommand = [\"/no/such/program\"]\n",
    )
    .unwrap();
    h.reload(&HashMap::new());
    h.set_enabled("missing", true);
    assert!(
        h.run_command("missing", "x", &ctx())
            .unwrap_err()
            .contains("cannot start")
    );
}

#[test]
fn events_reach_subscribed_plugins_only() {
    let t = tempfile::tempdir().unwrap();
    write_plugin(
        t.path(),
        "sub",
        "ok",
        "",
        "\n[[contributes.events]]\non = [\"after-commit\"]\n",
    );
    write_plugin(t.path(), "other", "ok", "", "");
    let (h, _app) = host(t.path(), &["sub", "other"]);
    h.event(EventName::AfterFetch, Path::new("/repo"), Value::Null);
    h.event(EventName::AfterCommit, Path::new("/repo"), json!({"oid": "abc"}));
    let log = t.path().join("sub/events.log");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && std::fs::read_to_string(&log).unwrap_or_default().is_empty() {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(std::fs::read_to_string(&log).unwrap().trim(), "after-commit");
    assert!(
        !h.list().iter().find(|p| p.id == "other").unwrap().running,
        "not subscribed: never started"
    );
}

#[test]
fn the_example_plugins_are_valid() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    let (ok, broken) = discover(&dir);
    assert!(broken.is_empty(), "{broken:?}");
    let ids: Vec<&str> = ok.iter().map(|i| i.manifest.id.as_str()).collect();
    assert_eq!(ids, ["copy-as-patch", "ticket-links"]);
}

#[test]
fn manifest_rejects_bidi_and_control_chars() {
    let bad_name =
        "id = \"x\"\nname = \"Evil\u{202e}Plugin\"\nversion = \"1\"\napi = 1\ncommand = [\"echo\"]\n";
    assert!(Manifest::parse(bad_name).is_err());

    let bad_cmd =
        "id = \"x\"\nname = \"Ok\"\nversion = \"1\"\napi = 1\ncommand = [\"python3\", \"\u{202e}evil\"]\n";
    assert!(Manifest::parse(bad_cmd).is_err());
}

#[test]
fn clean_url_rejects_control_characters() {
    assert!(plugin_host::types::clean_url(Some("https://example.com/\x07bad".into())).is_none());
    assert!(plugin_host::types::clean_url(Some("https://example.com/ok".into())).is_some());
}

#[test]
fn command_run_strips_ops_without_write_permission() {
    let t = tempfile::tempdir().unwrap();
    write_plugin(t.path(), "ro", "read-only", "", "");
    let (h, _app) = host(t.path(), &["ro"]);
    let r = h
        .run_command("ro", "propose", &ctx())
        .expect("command returns ok");
    assert!(r.ops.is_empty(), "ops must be stripped without write-repo");
}
