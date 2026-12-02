//! Workspace time machine and change sets: commands and results.
use std::collections::BTreeSet;

use repo_store::{ChangeSet, WorkspaceSnapshot};

use super::*;
use crate::engine::workspace::{AtDate, MultiKind, MultiResult, ReleasePlan};
use crate::workspace::deps::{Edge, dependency_order};
use crate::workspace::snapshot::RepoDiff;

/// Name of the throw-away snapshot taken to compare a saved one with "now".
const NOW: &str = "\u{1}now";

/// A change-set step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsStep {
    Branch,
    Commit,
    Push,
    PullRequests,
}

#[derive(Default)]
pub struct WorkspaceState {
    pub edges: Vec<Edge>,
    pub deps_loaded: bool,
    pub diff: Option<(String, String, Vec<RepoDiff>)>,
    pending_diff: Option<WorkspaceSnapshot>,
    pub days_ago: i64,
    pub at: Option<(i64, AtDate)>,
    pub release_tag: String,
    pub release_pick: BTreeSet<ProjectId>,
    pub release_plan: Option<(String, ReleasePlan)>,
    /// The last multi-repository action and its result (for "Undo as one step").
    pub last: Option<(String, MultiResult)>,
    pub running: bool,
    /// The change set being written in its window.
    pub draft: Option<ChangeSet>,
}

impl App {
    fn ws_paths(&self, ids: &[ProjectId]) -> Vec<(ProjectId, PathBuf)> {
        ids.iter()
            .filter_map(|id| self.path_of(*id).filter(|p| p.exists()).map(|p| (*id, p)))
            .collect()
    }

    pub(crate) fn workspace_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::WsDeps => {
                let repos = self.all_repo_paths();
                self.engine.ws_deps(repos);
            }
            Cmd::WsSnapshot(name) => {
                let repos = self.all_repo_paths();
                self.engine.ws_snapshot(name, repos);
            }
            Cmd::WsDeleteSnapshot(i) => {
                if i < self.store.data.snapshots.len() {
                    self.store.data.snapshots.remove(i);
                    self.store.mark_dirty();
                }
            }
            Cmd::WsRestore(i) => {
                let Some(s) = self.store.data.snapshots.get(i).cloned() else {
                    return;
                };
                let ids: Vec<ProjectId> = s.repos.iter().map(|r| r.project).collect();
                let repos = self.ws_paths(&ids);
                self.ws.running = true;
                self.engine
                    .ws_run(tf("ws.restore_label", &[&s.name]), MultiKind::Restore(s), repos);
            }
            Cmd::WsDiff(a, b) => {
                let Some(sa) = self.store.data.snapshots.get(a).cloned() else {
                    return;
                };
                match b.and_then(|b| self.store.data.snapshots.get(b).cloned()) {
                    Some(sb) => {
                        let repos = self.all_repo_paths();
                        self.engine.ws_diff(sa, sb, repos);
                    }
                    None => {
                        // Against now: take a throw-away snapshot first.
                        self.ws.pending_diff = Some(sa);
                        let repos = self.all_repo_paths();
                        self.engine.ws_snapshot(NOW.into(), repos);
                    }
                }
            }
            Cmd::WsAt(days) => {
                self.ws.days_ago = days;
                let repos = self.all_repo_paths();
                self.engine.ws_at(crate::app::now_secs() - days * 86_400, repos);
            }
            Cmd::WsReleasePlan => {
                let ids: Vec<ProjectId> = self.ws.release_pick.iter().copied().collect();
                let ordered = dependency_order(&ids, &self.ws.edges);
                let repos = self.ws_paths(&ordered);
                let tag = self.ws.release_tag.trim().to_owned();
                if tag.is_empty() || git_core::validate_ref_name(&tag).is_err() {
                    self.toasts.error(t("ws.bad_tag"));
                    return;
                }
                self.engine.ws_release_plan(tag, repos);
            }
            Cmd::WsRelease => {
                let Some((tag, plan)) = self.ws.release_plan.clone() else {
                    return;
                };
                let ids: Vec<ProjectId> = plan.iter().map(|(id, _, _)| *id).collect();
                let notes = plan.into_iter().map(|(id, _, n)| (id, n)).collect();
                let repos = self.ws_paths(&ids);
                self.ws.running = true;
                self.engine.ws_run(
                    tf("ws.release_label", &[&tag]),
                    MultiKind::Release(tag, notes),
                    repos,
                );
            }
            Cmd::WsSaveChangeSet => {
                if let Some(cs) = self.ws.draft.take() {
                    if cs.name.trim().is_empty()
                        || git_core::validate_branch_name(&cs.branch).is_err()
                        || cs.repos.is_empty()
                    {
                        self.toasts.error(t("ws.cs_invalid"));
                        self.ws.draft = Some(cs);
                        return;
                    }
                    self.store.data.change_sets.retain(|c| c.name != cs.name);
                    self.store.data.change_sets.push(cs);
                    self.store.mark_dirty();
                }
            }
            Cmd::WsDeleteChangeSet(i) => {
                if i < self.store.data.change_sets.len() {
                    self.store.data.change_sets.remove(i);
                    self.store.mark_dirty();
                }
            }
            Cmd::WsChangeSet(i, step) => {
                let Some(cs) = self.store.data.change_sets.get(i).cloned() else {
                    return;
                };
                let repos = self.ws_paths(&cs.repos);
                let label = format!(
                    "{} · {}",
                    cs.name,
                    t(match step {
                        CsStep::Branch => "ws.cs_branch",
                        CsStep::Commit => "ws.cs_commit",
                        CsStep::Push => "ws.cs_push",
                        CsStep::PullRequests => "ws.cs_prs",
                    })
                );
                let kind = match step {
                    CsStep::Branch => MultiKind::Branch(cs.branch.clone()),
                    CsStep::Commit => {
                        MultiKind::CommitAll(format!("{}\n\nChange-Set: {}", cs.message.trim(), cs.name))
                    }
                    CsStep::Push => MultiKind::PushNew,
                    CsStep::PullRequests => {
                        let title = cs.message.lines().next().unwrap_or(&cs.name).to_owned();
                        for (id, path) in repos {
                            if let Some(f) = self
                                .views
                                .get(&id)
                                .and_then(|v| v.forge.as_ref())
                                .and_then(|f| f.forge)
                            {
                                self.engine
                                    .forge_create(id, &path, f, cs.branch.clone(), title.clone());
                            }
                        }
                        return;
                    }
                };
                self.ws.running = true;
                self.engine.ws_run(label, kind, repos);
            }
            Cmd::WsUndoLast => {
                let Some((label, res)) = self.ws.last.take() else {
                    return;
                };
                for (id, r) in res {
                    // Latest first in each repository.
                    for j in r.unwrap_or_default().into_iter().rev() {
                        self.request_op(id, GitOp::Undo(j));
                    }
                }
                self.toasts.info(tf("ws.undone", &[&label]));
            }
            _ => {}
        }
    }

    pub(crate) fn workspace_job(&mut self, job: Job) {
        match job {
            Job::Deps(e) => {
                self.ws.edges = e;
                self.ws.deps_loaded = true;
            }
            Job::Snapshot(s) if s.name == NOW => {
                if let Some(a) = self.ws.pending_diff.take() {
                    let repos = self.all_repo_paths();
                    let mut now = s;
                    now.name = t("ws.now").to_owned();
                    self.engine.ws_diff(a, now, repos);
                }
            }
            Job::Snapshot(s) => {
                self.toasts
                    .success(tf("ws.snapshot_saved", &[&s.name, &s.repos.len()]));
                self.store.data.snapshots.retain(|x| x.name != s.name);
                self.store.data.snapshots.push(s);
                self.store.mark_dirty();
            }
            Job::SnapshotDiff(a, b, d) => self.ws.diff = Some((a, b, d)),
            Job::AtDate(date, v) => self.ws.at = Some((date, v)),
            Job::ReleasePlan(tag, plan) => self.ws.release_plan = Some((tag, plan)),
            Job::Multi(label, res) => {
                self.ws.running = false;
                let failed = res.iter().filter(|(_, r)| r.is_err()).count();
                if failed == 0 {
                    self.toasts.success(tf("ws.multi_done", &[&label, &res.len()]));
                } else {
                    self.toasts
                        .error(tf("ws.multi_failed", &[&label, &failed, &res.len()]));
                }
                for (id, _) in &res {
                    self.refresh(*id, Priority::P1, true);
                    if self.views.get(id).is_some_and(|v| !v.commits.is_empty()) {
                        self.reload_graph(*id);
                    }
                }
                self.ws.release_plan = None;
                self.ws.last = Some((label, res));
            }
            _ => {}
        }
    }
}
