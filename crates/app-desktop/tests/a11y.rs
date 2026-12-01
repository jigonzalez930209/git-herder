//! Screen-reader audit: on every main screen and dialog, each interactive control in the
//! accessibility tree (what AccessKit hands to NVDA, VoiceOver, Orca) has a name. An
//! icon-only button without one is announced as just "button".
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::NodeT;
use git_herder::app::{App, BottomTab, Cmd, Options};
use test_fixtures::{TestRepo, hermetic_env};

fn harness() -> Harness<'static, App> {
    let dir = tempfile::tempdir().expect("tempdir").keep();
    Harness::builder()
        .with_size([1440.0, 900.0])
        .build_eframe(move |cc| {
            App::new(
                &cc.egui_ctx,
                Options {
                    config_dir: dir,
                    open: None,
                    remote_rx: None,
                    ephemeral: true,
                },
            )
        })
}

fn send(h: &mut Harness<'_, App>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, cmd);
}

fn settle(h: &mut Harness<'_, App>) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        h.run_steps(3);
        if h.state().engine.sched.is_idle() && !h.state().watcher.has_pending() {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("did not settle");
}

fn interactive(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::RadioButton
            | Role::Switch
            | Role::TextInput
            | Role::MultilineTextInput
            | Role::SearchInput
            | Role::ComboBox
            | Role::Slider
            | Role::SpinButton
            | Role::Link
            | Role::Tab
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::ListBoxOption
            | Role::TreeItem
    )
}

/// Interactive nodes without an accessible name, as "Role at (x, y)".
fn unnamed(h: &Harness<'_, App>) -> Vec<String> {
    let mut out = Vec::new();
    for n in h.root().children_recursive() {
        let a = n.accesskit_node();
        if !interactive(a.role()) || a.is_hidden() {
            continue;
        }
        let named = a.label().is_some_and(|l| !l.trim().is_empty())
            || a.placeholder().is_some_and(|p| !p.trim().is_empty());
        if !named {
            let at = a
                .bounding_box()
                .map(|r| format!("({:.0}, {:.0})", r.x0, r.y0))
                .unwrap_or_default();
            out.push(format!("{:?} at {at}", a.role()));
        }
    }
    out
}

#[test]
fn every_control_has_a_name() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    r.commit_file("lib.rs", "pub fn x() {}\n", "feat: lib");
    r.write("a.txt", "changed\n");
    let mut h = harness();
    let mut problems = Vec::new();
    let mut check = |h: &mut Harness<'_, App>, scene: &str| {
        settle(h);
        for u in unnamed(h) {
            problems.push(format!("{scene}: {u}"));
        }
    };
    check(&mut h, "welcome");
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    settle(&mut h);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    send(&mut h, Cmd::Analytics(id, true));
    check(&mut h, "repository");
    for tab in [BottomTab::Terminal, BottomTab::Output, BottomTab::Operations] {
        h.state_mut().bottom_tab = tab;
        h.state_mut().store.data.session.bottom_panel_open = true;
        check(&mut h, &format!("console {tab:?}"));
    }
    h.state_mut().store.data.session.bottom_panel_open = false;
    let head = h.state().views[&id].commits[0].oid.clone();
    let dialogs: Vec<(&str, Cmd)> = vec![
        ("settings", Cmd::OpenSettings),
        ("command palette", Cmd::OpenPalette),
        ("quick open", Cmd::QuickOpen),
        ("shortcuts", Cmd::ShowShortcuts),
        ("about", Cmd::About),
        ("clone", Cmd::CloneDialog),
        ("new group", Cmd::NewGroup),
        ("new branch", Cmd::BranchPrompt(id, Some(head.clone()))),
        ("new tag", Cmd::TagPrompt(id, head.clone())),
        ("add remote", Cmd::RemotePrompt(id)),
        ("worktree", Cmd::WorktreePrompt(id, None)),
        ("rename file", Cmd::RenameFilePrompt(id, "lib.rs".into())),
    ];
    for (name, cmd) in dialogs {
        send(&mut h, cmd);
        check(&mut h, name);
        let s = h.state_mut();
        s.palette.open = false;
        s.quick_open = false;
        s.settings_open = false;
        s.shortcuts_open = false;
        s.about_open = false;
        s.prompt = None;
        s.clone = None;
    }
    send(&mut h, Cmd::OpenDashboard);
    check(&mut h, "dashboard");
    h.state_mut().shutdown();
    problems.sort();
    problems.dedup();
    assert!(
        problems.is_empty(),
        "{} controls without an accessible name:\n{}",
        problems.len(),
        problems.join("\n")
    );
}
