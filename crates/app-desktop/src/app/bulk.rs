//! Bulk actions over many repositories (all of them, or one group): fetch, fetch with
//! prune, fast-forward pull, push, stash and checkout of a branch. Every repository gets
//! a row with its outcome (done / skipped / failed with the reason / cancelled); the
//! report stays available after the run and the failed ones can be retried. Tasks go
//! through the normal sequential queue, so `max_in_flight` is respected.
use super::*;
use crate::ops::{GitOp, OpOutcome};

#[derive(Clone, Debug, PartialEq)]
pub enum BulkOp {
    Fetch,
    FetchPrune,
    PullFf,
    Push,
    Stash,
    Checkout(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkScope {
    All,
    Group(GroupId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum BulkStatus {
    Pending,
    Ok(String),
    /// Nothing to do (e.g. nothing to push, already on the branch); the reason.
    Skipped(String),
    Failed(Option<FailureKind>, String),
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct BulkRow {
    pub id: ProjectId,
    pub name: String,
    pub task: Option<u64>,
    pub status: BulkStatus,
}

#[derive(Clone, Debug)]
pub struct BulkState {
    pub label: String,
    pub op: BulkOp,
    pub scope: BulkScope,
    pub rows: Vec<BulkRow>,
    /// Scheduler task of each repository still queued or running.
    pub tasks: Vec<(u64, ProjectId)>,
    /// Repositories with a task (rows not skipped up front).
    pub total: usize,
    pub done: usize,
}

/// A bulk push waiting for confirmation: it targets protected branches.
#[derive(Clone, Debug)]
pub struct PendingBulk {
    pub op: BulkOp,
    pub scope: BulkScope,
    pub only: Option<Vec<ProjectId>>,
    /// "repository (branch)" of each protected target.
    pub protected: Vec<String>,
}

impl BulkState {
    pub fn failed(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| matches!(r.status, BulkStatus::Failed(..) | BulkStatus::Cancelled))
            .count()
    }
    pub fn count(&self, f: impl Fn(&BulkStatus) -> bool) -> usize {
        self.rows.iter().filter(|r| f(&r.status)).count()
    }
    fn row(&mut self, id: ProjectId) -> Option<&mut BulkRow> {
        self.rows.iter_mut().find(|r| r.id == id)
    }
}

impl BulkOp {
    pub fn git_op(&self) -> GitOp {
        match self {
            BulkOp::Fetch => GitOp::Fetch {
                remote: None,
                prune: false,
            },
            BulkOp::FetchPrune => GitOp::Fetch {
                remote: None,
                prune: true,
            },
            BulkOp::PullFf => GitOp::Pull(PullStrategy::FastForwardOnly),
            BulkOp::Push => GitOp::Push {
                remote: None,
                branch: None,
                set_upstream: false,
                force_with_lease: false,
                tags: false,
            },
            BulkOp::Stash => GitOp::StashPush {
                message: Some("Git Herder bulk stash".into()),
                include_untracked: true,
                paths: Vec::new(),
            },
            BulkOp::Checkout(b) => GitOp::Checkout {
                target: b.clone(),
                auto_stash: false,
            },
        }
    }

    pub fn name(&self) -> String {
        match self {
            BulkOp::Fetch => t("bulk.op.fetch").to_owned(),
            BulkOp::FetchPrune => t("bulk.op.fetch_prune").to_owned(),
            BulkOp::PullFf => t("bulk.op.pull").to_owned(),
            BulkOp::Push => t("bulk.op.push").to_owned(),
            BulkOp::Stash => t("bulk.op.stash").to_owned(),
            BulkOp::Checkout(b) => tf("bulk.op.checkout", &[b]),
        }
    }

    /// Why this repository has nothing to do, from its last known status (unknown status:
    /// run it and let Git answer).
    pub fn skip_reason(&self, s: Option<&git_core::RepoStatus>) -> Option<String> {
        let s = s?;
        let detached = s.branch.is_none();
        match self {
            BulkOp::PullFf if detached => Some(t("bulk.skip.detached").to_owned()),
            BulkOp::PullFf if s.upstream.is_none() => Some(t("bulk.skip.no_upstream").to_owned()),
            BulkOp::Push if detached => Some(t("bulk.skip.detached").to_owned()),
            BulkOp::Push if s.upstream.is_some() && s.ahead == 0 => {
                Some(t("bulk.skip.nothing_to_push").to_owned())
            }
            BulkOp::Stash if !s.is_dirty() => Some(t("bulk.skip.clean").to_owned()),
            BulkOp::Checkout(b) if s.branch.as_deref() == Some(b.as_str()) => {
                Some(t("bulk.skip.already_on").to_owned())
            }
            _ => None,
        }
    }
}

impl App {
    /// Repositories of a scope, in sidebar order.
    pub fn bulk_scope_ids(&self, scope: BulkScope) -> Vec<ProjectId> {
        self.store
            .data
            .sorted_ids()
            .into_iter()
            .filter(|id| match scope {
                BulkScope::All => true,
                BulkScope::Group(g) => self.store.project(*id).is_some_and(|p| p.group == Some(g)),
            })
            .collect()
    }

    pub fn bulk_scope_name(&self, scope: BulkScope) -> String {
        match scope {
            BulkScope::All => t("bulk.scope.all").to_owned(),
            BulkScope::Group(g) => self
                .store
                .data
                .groups
                .iter()
                .find(|x| x.id == g)
                .map(|x| x.name.clone())
                .unwrap_or_default(),
        }
    }

    /// Starts a bulk action on `scope` (or only on `only`, for a retry). A push that
    /// reaches protected branches asks first, like a single push does.
    pub(crate) fn start_bulk(&mut self, op: BulkOp, scope: BulkScope, only: Option<Vec<ProjectId>>) {
        if op == BulkOp::Push {
            let ids = only.clone().unwrap_or_else(|| self.bulk_scope_ids(scope));
            let protected: Vec<String> = ids
                .iter()
                .filter_map(|id| {
                    let s = self.views.get(id)?.status.as_ref()?;
                    let b = s.branch.as_ref()?;
                    let name = &self.store.project(*id)?.name;
                    (op.skip_reason(Some(s)).is_none() && self.store.data.settings.is_protected(b))
                        .then(|| format!("{name} ({b})"))
                })
                .collect();
            if !protected.is_empty() {
                self.bulk_confirm = Some(PendingBulk {
                    op,
                    scope,
                    only,
                    protected,
                });
                return;
            }
        }
        self.run_bulk(op, scope, only);
    }

    /// The user confirmed a bulk push to protected branches.
    pub(crate) fn confirm_bulk(&mut self) {
        if let Some(p) = self.bulk_confirm.take() {
            self.run_bulk(p.op, p.scope, p.only);
        }
    }

    /// One bulk action runs at a time.
    fn run_bulk(&mut self, op: BulkOp, scope: BulkScope, only: Option<Vec<ProjectId>>) {
        if self.bulk.is_some() {
            self.toasts.info(t("bulk.busy"));
            return;
        }
        let ids = only.unwrap_or_else(|| self.bulk_scope_ids(scope));
        let mut b = BulkState {
            label: format!("{} · {}", op.name(), self.bulk_scope_name(scope)),
            op: op.clone(),
            scope,
            rows: Vec::new(),
            tasks: Vec::new(),
            total: 0,
            done: 0,
        };
        let git = op.git_op();
        for id in ids {
            let name = self.store.project(id).map(|p| p.name.clone()).unwrap_or_default();
            let mut task_id = None;
            let status = match self.path_of(id) {
                None => continue,
                Some(path) if !path.exists() => BulkStatus::Skipped(t("sidebar.missing").to_owned()),
                Some(path) => match op.skip_reason(self.views.get(&id).and_then(|v| v.status.as_ref())) {
                    Some(why) => BulkStatus::Skipped(why),
                    None => match self.engine.run_background(id, &path, git.clone()) {
                        Some(task) => {
                            task_id = Some(task);
                            b.tasks.push((task, id));
                            b.total += 1;
                            BulkStatus::Pending
                        }
                        // Already queued for this repository (deduplicated).
                        None => BulkStatus::Skipped(t("bulk.skip.queued").to_owned()),
                    },
                },
            };
            b.rows.push(BulkRow {
                id,
                name,
                task: task_id,
                status,
            });
        }
        self.bulk_report = None;
        self.bulk = Some(b);
        self.bulk_finish_check();
    }

    /// Retries the failed and cancelled repositories of the last report.
    pub(crate) fn retry_bulk(&mut self) {
        let Some(r) = self.bulk_report.clone() else { return };
        let ids: Vec<ProjectId> = r
            .rows
            .iter()
            .filter(|x| matches!(x.status, BulkStatus::Failed(..) | BulkStatus::Cancelled))
            .map(|x| x.id)
            .collect();
        if !ids.is_empty() {
            self.start_bulk(r.op, r.scope, Some(ids));
        }
    }

    /// A scheduler task finished (or was cancelled).
    pub(crate) fn bulk_task_done(&mut self, task: u64, cancelled: bool) {
        let Some(b) = &mut self.bulk else { return };
        let Some(pos) = b.tasks.iter().position(|(t, _)| *t == task) else {
            return;
        };
        let (_, id) = b.tasks.remove(pos);
        b.done += 1;
        if cancelled && let Some(r) = b.row(id) {
            r.status = BulkStatus::Cancelled;
        }
    }

    /// Records an operation outcome in the running bulk action; `true` when it belonged
    /// to it (the caller then shows no toast of its own).
    pub(crate) fn bulk_record(&mut self, task_id: u64, id: ProjectId, o: &OpOutcome) -> bool {
        let Some(b) = &mut self.bulk else { return false };
        let Some(r) = b
            .rows
            .iter_mut()
            .find(|r| r.id == id && r.task == Some(task_id) && r.status == BulkStatus::Pending)
        else {
            return false;
        };
        let first = o
            .message
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .to_owned();
        r.status = if o.ok {
            BulkStatus::Ok(first)
        } else {
            BulkStatus::Failed(o.kind, first)
        };
        true
    }

    /// When every task is back: keep the report, tell the user.
    pub(crate) fn bulk_finish_check(&mut self) {
        if !self.bulk.as_ref().is_some_and(|b| b.done >= b.total) {
            return;
        }
        let mut b = self.bulk.take().expect("checked");
        for r in &mut b.rows {
            if r.status == BulkStatus::Pending {
                r.status = BulkStatus::Cancelled;
            }
        }
        let failed = b.failed();
        if failed == 0 {
            let msg = tf("toast.bulk_done", &[&b.label, &b.rows.len()]);
            self.toasts.success(msg.clone());
            self.os_notify(&b.label, &msg);
        } else {
            let msg = tf("toast.bulk_failed", &[&b.label, &failed, &b.rows.len()]);
            self.toasts.error(msg.clone());
            self.os_notify(&b.label, &msg);
            // Failures need a look: open the report.
            self.bulk_report_open = true;
        }
        self.bulk_report = Some(b);
    }
}
