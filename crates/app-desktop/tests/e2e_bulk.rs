//! End-to-end: bulk actions on a group of real repositories with real (bare) remotes.
//! Checks the per-repository outcome table (done / skipped / failed with the reason),
//! the scope (only the group), the report window, retry of the failed ones and that the
//! Git queue never runs two commands at once.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, BulkOp, BulkScope, BulkStatus, Cmd, Options};
use repo_store::ProjectId;
use test_fixtures::{TestRepo, hermetic_env};

fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn harness() -> Harness<'static, App> {
    let dir = tempfile::tempdir().expect("tempdir").keep();
    Harness::builder()
        .with_size([1200.0, 800.0])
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

/// Runs frames until the queue is idle, checking on every frame that Git never runs
/// more than one command at a time.
fn settle(h: &mut Harness<'_, App>) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(90) {
        h.run_steps(2);
        let running = h.state().engine.sched.snapshot().running.len();
        assert!(running <= 1, "{running} Git commands ran at once");
        if h.state().engine.sched.is_idle() && h.state().bulk.is_none() && !h.state().watcher.has_pending() {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("bulk action did not finish within 90 s");
}

struct Fixture {
    _remotes: Vec<tempfile::TempDir>,
    repos: Vec<TestRepo>,
}

/// `ahead`: one commit to push. `synced`: nothing to push. `broken`: its remote is gone.
/// `dirty`: uncommitted changes. `outside`: not in the group.
fn fixture() -> Fixture {
    let mut remotes = Vec::new();
    let mut repos = Vec::new();
    for name in ["ahead", "synced", "broken", "dirty", "outside"] {
        let mut r = TestRepo::new();
        r.commit_file("a.txt", "a\n", &format!("init {name}"));
        let bare = r.add_bare_remote();
        match name {
            "ahead" | "outside" => {
                r.commit_file("b.txt", "b\n", "to push");
            }
            "broken" => {
                r.commit_file("b.txt", "b\n", "to push");
                std::fs::remove_dir_all(bare.path()).expect("remove remote");
            }
            "dirty" => {
                r.write("a.txt", "changed\n");
            }
            _ => {}
        }
        remotes.push(bare);
        repos.push(r);
    }
    Fixture {
        _remotes: remotes,
        repos,
    }
}

fn open(f: &Fixture) -> (Harness<'static, App>, Vec<ProjectId>, repo_store::GroupId) {
    let mut h = harness();
    for r in &f.repos {
        send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    }
    settle(&mut h);
    let ids: Vec<ProjectId> = h.state().store.data.sorted_ids();
    assert_eq!(ids.len(), 5);
    let g = h.state_mut().store.create_group("Work");
    for id in &ids[..4] {
        h.state_mut().store.move_to_group(*id, Some(g)).expect("move");
    }
    (h, ids, g)
}

fn status_of(h: &Harness<'_, App>, id: ProjectId) -> BulkStatus {
    let r = h.state().bulk_report.as_ref().expect("report");
    r.rows.iter().find(|r| r.id == id).expect("row").status.clone()
}

#[test]
fn push_on_a_group_reports_each_repository_and_retries_failures() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let f = fixture();
    let (mut h, ids, g) = open(&f);
    send(&mut h, Cmd::Bulk(BulkOp::Push, BulkScope::Group(g)));
    h.run_steps(2);
    // `main` is protected: one confirmation for the whole bulk push, naming the targets
    // (`ahead` and `broken`; `synced` has nothing to push). Nothing ran yet.
    let pending = h
        .state()
        .bulk_confirm
        .clone()
        .expect("asks before pushing to main");
    assert_eq!(pending.protected.len(), 2, "{:?}", pending.protected);
    assert!(h.state().bulk.is_none() && h.state().bulk_report.is_none());
    h.get_by_label("Push to protected branches");
    h.get_by_label("Confirm").click();
    h.run_steps(2);
    settle(&mut h);

    let report = h.state().bulk_report.clone().expect("report kept after the run");
    assert_eq!(report.rows.len(), 4, "only the group's repositories");
    assert!(
        report.rows.iter().all(|r| r.id != ids[4]),
        "outside the group: untouched"
    );
    assert!(
        matches!(status_of(&h, ids[0]), BulkStatus::Ok(_)),
        "ahead: pushed"
    );
    assert!(
        matches!(status_of(&h, ids[1]), BulkStatus::Skipped(_)),
        "synced: nothing to push"
    );
    assert!(
        matches!(status_of(&h, ids[2]), BulkStatus::Failed(..)),
        "broken remote: failed"
    );
    // The pushed commit is really on the remote.
    assert_eq!(
        f.repos[0]
            .git(&["status", "-sb"])
            .lines()
            .next()
            .map(|l| l.contains("ahead")),
        Some(false)
    );
    // A failure opens the report window, readable by its title.
    assert!(h.state().bulk_report_open);
    h.run_steps(2);
    h.get_by_label("Bulk action results");

    // Fix the remote, retry: only the failed repository runs again.
    let bare = f.repos[2].path().with_extension("remote");
    test_fixtures::git(
        std::path::Path::new("/"),
        &["init", "-q", "--bare", bare.to_str().expect("utf8")],
    );
    f.repos[2].git(&["remote", "set-url", "origin", bare.to_str().expect("utf8")]);
    send(&mut h, Cmd::BulkRetry);
    h.run_steps(2);
    send(&mut h, Cmd::BulkConfirm(true));
    settle(&mut h);
    let retry = h.state().bulk_report.clone().expect("retry report");
    assert_eq!(retry.rows.len(), 1, "retry runs only the failed repository");
    assert_eq!(retry.rows[0].id, ids[2]);
    assert!(
        matches!(retry.rows[0].status, BulkStatus::Ok(_)),
        "retry pushed to the fixed remote: {:?}",
        retry.rows[0].status
    );
    h.state_mut().shutdown();
}

#[test]
fn stash_skips_clean_repositories_and_fetch_covers_all() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let f = fixture();
    let (mut h, ids, g) = open(&f);
    send(&mut h, Cmd::Bulk(BulkOp::Stash, BulkScope::Group(g)));
    settle(&mut h);
    assert!(
        matches!(status_of(&h, ids[3]), BulkStatus::Ok(_)),
        "dirty: stashed"
    );
    assert!(
        matches!(status_of(&h, ids[0]), BulkStatus::Skipped(_)),
        "clean: skipped"
    );
    assert_eq!(f.repos[3].git(&["stash", "list"]).lines().count(), 1);
    assert_eq!(f.repos[3].git(&["status", "--porcelain"]).trim(), "");
    assert!(!h.state().bulk_report_open, "no failure: the report stays closed");

    send(&mut h, Cmd::Bulk(BulkOp::Fetch, BulkScope::All));
    settle(&mut h);
    let r = h.state().bulk_report.clone().unwrap();
    assert_eq!(r.rows.len(), 5, "all repositories");
    assert!(
        matches!(status_of(&h, ids[2]), BulkStatus::Failed(..)),
        "broken remote fails"
    );
    assert_eq!(r.count(|s| matches!(s, BulkStatus::Ok(_))), 4);
    h.state_mut().shutdown();
}

#[test]
fn checkout_switches_where_the_branch_exists() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let f = fixture();
    f.repos[0].git(&["branch", "release"]);
    f.repos[1].git(&["branch", "release"]);
    let (mut h, ids, g) = open(&f);
    send(
        &mut h,
        Cmd::Bulk(BulkOp::Checkout("release".into()), BulkScope::Group(g)),
    );
    settle(&mut h);
    assert!(matches!(status_of(&h, ids[0]), BulkStatus::Ok(_)));
    assert!(matches!(status_of(&h, ids[1]), BulkStatus::Ok(_)));
    assert!(
        matches!(status_of(&h, ids[2]), BulkStatus::Failed(..)),
        "no such branch"
    );
    assert_eq!(f.repos[0].git(&["branch", "--show-current"]).trim(), "release");
    // Again: already on it.
    send(&mut h, Cmd::Refresh(ids[0]));
    settle(&mut h);
    send(
        &mut h,
        Cmd::Bulk(BulkOp::Checkout("release".into()), BulkScope::Group(g)),
    );
    settle(&mut h);
    assert!(
        matches!(status_of(&h, ids[0]), BulkStatus::Skipped(_)),
        "already on the branch"
    );
    h.state_mut().shutdown();
}
