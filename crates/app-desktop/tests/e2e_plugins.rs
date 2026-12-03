//! Plugins in the app, with a real plugin process (`fake-plugin` of `plugin-host`): off
//! until turned on (consent stored), never for untrusted repositories, commands from the
//! commit menu, graph badges and Commit-view lines, a proposed operation that waits for
//! the user, events after operations, and the Plugins window.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
use git_herder::ops::GitOp;
use plugin_host::{Context, When};
use test_fixtures::{TestRepo, hermetic_env};

/// The test plugin binary, built when this test runs alone.
fn fake_plugin() -> PathBuf {
    let exe = std::env::current_exe().expect("test exe");
    // target/<profile>/deps/e2e_plugins-… → target/<profile>/fake-plugin
    let dir = exe.parent().and_then(Path::parent).expect("target dir");
    let bin = dir.join(format!("fake-plugin{}", std::env::consts::EXE_SUFFIX));
    if !bin.exists() {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let mut cmd = std::process::Command::new(cargo);
        cmd.args(["build", "-p", "plugin-host", "--bin", "fake-plugin"]);
        if dir.file_name().is_some_and(|n| n == "release") {
            cmd.arg("--release");
        }
        assert!(cmd.status().expect("cargo build").success());
    }
    bin
}

fn install(config: &Path) -> PathBuf {
    let d = config.join("plugins/demo");
    std::fs::create_dir_all(&d).unwrap();
    let cmd = fake_plugin().display().to_string().replace('\\', "\\\\");
    std::fs::write(
        d.join("plugin.toml"),
        format!(
            r#"id = "demo"
name = "Demo"
version = "0.1.0"
api = 1
command = ["{cmd}", "ok"]
permissions = ["read-repo", "write-repo"]

[[contributes.commands]]
id = "echo"
title = "Echo"
when = "commit"

[[contributes.commands]]
id = "evil"
title = "Propose"
when = "repo"

[[contributes.decorations]]
kind = "commit-badge"

[[contributes.decorations]]
kind = "commit-line"

[[contributes.events]]
on = ["after-commit"]
"#
        ),
    )
    .unwrap();
    d
}

fn send(h: &mut Harness<'_, App>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, cmd);
}

/// Runs frames until `f` holds (plugin calls run on their own threads).
fn wait_until(h: &mut Harness<'_, App>, what: &str, f: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        h.run_steps(2);
        if f(h.state()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn plugins_are_opt_in_trusted_only_and_drive_the_ui() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let config = tempfile::tempdir().expect("tempdir").keep();
    let plugin_dir = install(&config);
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "one\n", "first");
    r.commit_file("b.txt", "two\n", "second");
    let head = r.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let cfg = config.clone();
    let mut h = Harness::builder()
        .with_size([1600.0, 1000.0])
        .build_eframe(move |cc| {
            App::new(
                &cc.egui_ctx,
                Options {
                    config_dir: cfg,
                    open: None,
                    remote_rx: None,
                    ephemeral: true,
                },
            )
        });
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    h.run_steps(5);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    wait_until(&mut h, "the graph", |a| {
        a.views.get(&id).is_some_and(|v| !v.rows.is_empty())
    });

    // Off until turned on: no commands, nothing started.
    let list = h.state().plugins.host.list();
    assert_eq!(list.len(), 1);
    assert!(!list[0].enabled && !list[0].running);
    assert!(h.state().plugins.host.commands(When::Palette).is_empty());
    send(&mut h, Cmd::PluginToggle("demo".into(), true));
    assert_eq!(
        h.state().store.data.settings.plugin_consents.len(),
        1,
        "consent stored"
    );

    // Untrusted repository: the command is refused and no process starts.
    let commit_ctx = Context {
        commit: Some(head.clone()),
        ..Default::default()
    };
    send(
        &mut h,
        Cmd::PluginRun(id, "demo".into(), "echo".into(), commit_ctx.clone()),
    );
    h.run_steps(10);
    assert!(h.state().plugins.running.is_empty());
    assert!(!h.state().plugins.host.list()[0].running);
    assert!(
        h.state()
            .plugins
            .badges
            .get(&id)
            .is_none_or(|m| m.values().all(Vec::is_empty))
    );

    send(&mut h, Cmd::TrustRepo(id));
    h.run_steps(3);

    // Graph badges for the visible commits and lines in the Commit view.
    wait_until(&mut h, "plugin badges", |a| {
        a.plugins
            .badges
            .get(&id)
            .and_then(|m| m.get(&head))
            .is_some_and(|d| !d.is_empty())
    });
    let badge = h.state().plugins.badges[&id][&head][0].clone();
    assert_eq!(badge.plugin_name, "Demo");
    assert_eq!(badge.badge.text, format!("#{}", &head[..4]));
    h.run_steps(3);
    let _ = h.get_by_label_contains(&format!("#{}", &head[..4]));
    send(&mut h, Cmd::SelectCommit(id, head.clone()));
    wait_until(&mut h, "commit lines", |a| {
        a.plugins.lines.get(&id).is_some_and(|m| m.contains_key(&head))
    });
    // The Commit view shows the line once the commit's details are loaded.
    let start = Instant::now();
    while h.query_by_label("Demo:").is_none() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "no plugin line in the Commit view"
        );
        h.run_steps(2);
        std::thread::sleep(Duration::from_millis(15));
    }

    // A command: runs with the commit's context, its answer becomes a toast.
    send(
        &mut h,
        Cmd::PluginRun(id, "demo".into(), "echo".into(), commit_ctx),
    );
    assert_eq!(h.state().plugins.running.len(), 1);
    wait_until(&mut h, "the command", |a| a.plugins.running.is_empty());
    assert!(h.state().plugins.host.list()[0].running, "started on first use");

    // A proposed operation waits for the user; cancelling runs nothing.
    send(
        &mut h,
        Cmd::PluginRun(id, "demo".into(), "evil".into(), Context::default()),
    );
    wait_until(&mut h, "the proposal", |a| a.plugins.proposed.is_some());
    let (_, by, op) = h.state().plugins.proposed.clone().unwrap();
    assert_eq!(by, "Demo");
    assert!(matches!(op, GitOp::Fetch { .. }), "{op:?}");
    h.run_steps(3);
    let _ = h.get_by_label("Operation proposed by a plugin");
    send(&mut h, Cmd::PluginOp(false));
    assert!(h.state().plugins.proposed.is_none());

    // Events: a commit reaches the subscribed plugin.
    std::fs::write(r.path().join("c.txt"), "three\n").unwrap();
    send(&mut h, Cmd::Git(id, GitOp::StageAll));
    wait_until(&mut h, "staging", |a| a.engine.sched.is_idle());
    send(
        &mut h,
        Cmd::Git(
            id,
            GitOp::Commit {
                message: "third".into(),
                amend: false,
                signoff: false,
                no_verify: false,
                all: false,
            },
        ),
    );
    let events = plugin_dir.join("events.log");
    wait_until(&mut h, "the after-commit event", |_| {
        std::fs::read_to_string(&events)
            .unwrap_or_default()
            .contains("after-commit")
    });

    // The Plugins window lists the plugin with its command and permissions.
    send(&mut h, Cmd::OpenPlugins);
    h.run_steps(3);
    let _ = h.get_by_label("Demo");
    let _ = h.get_by_label("Permissions: read-repo, write-repo");

    // Turned off: the process stops and commands disappear.
    send(&mut h, Cmd::PluginToggle("demo".into(), false));
    assert!(h.state().plugins.host.commands(When::Palette).is_empty());
    assert!(h.state().store.data.settings.plugin_consents.is_empty());
}
