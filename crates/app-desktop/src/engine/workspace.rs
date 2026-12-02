//! Workspace-wide jobs: the dependency map, snapshots (take / restore / diff / at a
//! date), and multi-repository actions (change sets, release trains) run one repository
//! after another through the operations journal — a failure stops that repository, the
//! others go on, and every journal id is kept so the whole action can be undone.
use repo_store::{RepoState, WorkspaceSnapshot};

use super::*;
use crate::workspace::deps::{RepoFacts, edges, read_manifest};
use crate::workspace::snapshot::{capture, restore_ops};

/// A multi-repository action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MultiKind {
    Restore(WorkspaceSnapshot),
    /// Change set: create (or switch to) the branch.
    Branch(String),
    /// Change set: commit everything with this message.
    CommitAll(String),
    /// Change set: push the branch, setting its upstream.
    PushNew,
    /// Release train: annotated tag, one message per repository.
    Release(String, Vec<(ProjectId, String)>),
}

/// Per repository: the journal ids of what ran, or the error that stopped it.
pub type MultiResult = Vec<(ProjectId, Result<Vec<u64>, String>)>;

/// The workspace at a date: per repository, the commit it was at (id, oid, summary, time).
pub type AtDate = Vec<(ProjectId, Option<(String, String, i64)>)>;

/// Release plan: per repository (in dependency order), last tag and the notes since.
pub type ReleasePlan = Vec<(ProjectId, Option<String>, String)>;

fn ops_for(kind: &MultiKind, id: ProjectId, repo: &Repo, c: &CancelToken) -> Result<Vec<GitOp>, String> {
    Ok(match kind {
        MultiKind::Restore(s) => {
            let Some(target) = s.repos.iter().find(|r| r.project == id) else {
                return Ok(Vec::new());
            };
            let now = capture(id, repo, c)?;
            let tip = match &target.branch {
                Some(b) => repo.rev_parse(b, c).ok(),
                None => None,
            };
            restore_ops(&now, target, tip.as_deref(), &s.name)
        }
        MultiKind::Branch(b) => {
            let exists = repo
                .branches(c)
                .map_err(err)?
                .iter()
                .any(|x| !x.is_remote && &x.name == b);
            vec![if exists {
                GitOp::Checkout {
                    target: b.clone(),
                    auto_stash: false,
                }
            } else {
                GitOp::CreateBranch {
                    name: b.clone(),
                    start: None,
                    checkout: true,
                }
            }]
        }
        MultiKind::CommitAll(m) => {
            let st = repo.status(c).map_err(err)?;
            if !st.is_dirty() {
                return Ok(Vec::new());
            }
            // Same secret scan as a single commit: this repository stops, the others go on.
            let mut files = repo.diff_staged(None, false, c).map_err(err)?;
            files.extend(repo.diff_worktree(None, false, c).map_err(err)?);
            for e in st.entries.iter().filter(|e| e.is_untracked()).take(200) {
                files.extend(repo.diff_untracked(&e.path, c).map_err(err)?);
            }
            let found = crate::ops::secrets::scan(&files);
            if !found.is_empty() {
                let paths: Vec<&str> = found.iter().map(|f| f.path.as_str()).collect();
                return Err(format!(
                    "possible secrets in {}: commit it from its own tab to review",
                    paths.join(", ")
                ));
            }
            vec![GitOp::Commit {
                message: m.clone(),
                amend: false,
                signoff: false,
                no_verify: false,
                all: true,
            }]
        }
        MultiKind::PushNew => {
            // A new branch: push it to `origin` (or the first remote) and track it.
            let branch = repo.status(c).map_err(err)?.branch.ok_or("detached HEAD")?;
            let remotes = repo.remotes(c).map_err(err)?;
            let remote = remotes
                .iter()
                .find(|r| r.name == "origin")
                .or_else(|| remotes.first())
                .map(|r| r.name.clone())
                .ok_or("no remote")?;
            vec![GitOp::Push {
                remote: Some(remote),
                branch: Some(branch),
                set_upstream: true,
                force_with_lease: false,
                tags: false,
            }]
        }
        MultiKind::Release(tag, notes) => {
            let msg = notes
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, n)| n.clone())
                .unwrap_or_default();
            vec![GitOp::CreateTag {
                name: tag.clone(),
                rev: "HEAD".into(),
                message: Some(msg),
            }]
        }
    })
}

impl Engine {
    pub fn ws_deps(&self, repos: Vec<(ProjectId, PathBuf)>) {
        let engine_repos: Vec<(ProjectId, PathBuf, Option<Repo>)> = repos
            .into_iter()
            .map(|(id, p)| {
                let r = self.repo(&p);
                (id, p, r)
            })
            .collect();
        self.submit(
            None,
            Priority::P3,
            Some("ws-deps".into()),
            "dependency map".into(),
            move |c| {
                let facts: Vec<RepoFacts> = engine_repos
                    .into_iter()
                    .map(|(id, root, repo)| RepoFacts {
                        id,
                        remotes: repo
                            .and_then(|r| r.remotes(c).ok())
                            .map(|v| v.into_iter().map(|r| r.fetch_url).collect())
                            .unwrap_or_default(),
                        manifest: read_manifest(&root),
                        root,
                    })
                    .collect();
                Job::Deps(edges(&facts))
            },
        );
    }

    pub fn ws_snapshot(&self, name: String, repos: Vec<(ProjectId, PathBuf)>) {
        let rs: Vec<(ProjectId, Option<Repo>)> = repos.iter().map(|(id, p)| (*id, self.repo(p))).collect();
        self.submit(None, Priority::P1, None, format!("snapshot {name}"), move |c| {
            let states: Vec<RepoState> = rs
                .into_iter()
                .filter_map(|(id, r)| capture(id, &r?, c).ok())
                .collect();
            Job::Snapshot(WorkspaceSnapshot {
                name,
                time: crate::app::now_secs(),
                repos: states,
            })
        });
    }

    /// Commits ahead / behind between two heads of each repository that changed.
    pub fn ws_diff(&self, a: WorkspaceSnapshot, b: WorkspaceSnapshot, repos: Vec<(ProjectId, PathBuf)>) {
        let rs: Vec<(ProjectId, Option<Repo>)> = repos.iter().map(|(id, p)| (*id, self.repo(p))).collect();
        self.submit(
            None,
            Priority::P1,
            Some("ws-diff".into()),
            "snapshot diff".into(),
            move |c| {
                let count = |id: ProjectId, x: &str, y: &str| {
                    rs.iter()
                        .find(|(i, _)| *i == id)
                        .and_then(|(_, r)| r.as_ref())
                        .and_then(|r| r.ahead_behind(y, x, c).ok())
                        .unwrap_or((0, 0))
                };
                let d = crate::workspace::snapshot::diff(&a.repos, &b.repos, count);
                Job::SnapshotDiff(a.name, b.name, d)
            },
        );
    }

    pub fn ws_at(&self, date: i64, repos: Vec<(ProjectId, PathBuf)>) {
        let rs: Vec<(ProjectId, Option<Repo>)> = repos.iter().map(|(id, p)| (*id, self.repo(p))).collect();
        self.submit(
            None,
            Priority::P2,
            Some("ws-at".into()),
            "workspace at a date".into(),
            move |c| {
                let out: AtDate = rs
                    .into_iter()
                    .map(|(id, r)| {
                        let hit = r.and_then(|r| {
                            r.log(
                                &git_core::log::LogQuery {
                                    revisions: vec!["HEAD".into()],
                                    until: Some(date),
                                    ..git_core::log::LogQuery::page(0, 1)
                                },
                                c,
                            )
                            .ok()
                            .and_then(|v| v.into_iter().next())
                            .map(|cm| (cm.oid, cm.summary, cm.committer_time))
                        });
                        (id, hit)
                    })
                    .collect();
                Job::AtDate(date, out)
            },
        );
    }

    /// Release notes per repository: the commits since its last tag.
    pub fn ws_release_plan(&self, tag: String, ordered: Vec<(ProjectId, PathBuf)>) {
        let rs: Vec<(ProjectId, Option<Repo>)> = ordered.iter().map(|(id, p)| (*id, self.repo(p))).collect();
        self.submit(
            None,
            Priority::P1,
            Some("ws-release".into()),
            "release plan".into(),
            move |c| {
                let plan: ReleasePlan = rs
                    .into_iter()
                    .map(|(id, r)| {
                        let Some(r) = r else {
                            return (id, None, String::new());
                        };
                        let last = r.last_tag(c).ok().flatten();
                        let range = last.as_ref().map_or("HEAD".to_owned(), |t| format!("{t}..HEAD"));
                        let log = r
                            .log(
                                &git_core::log::LogQuery {
                                    revisions: vec![range],
                                    ..git_core::log::LogQuery::page(0, 200)
                                },
                                c,
                            )
                            .unwrap_or_default();
                        let notes = std::iter::once(format!("{tag}\n"))
                            .chain(log.iter().map(|c| format!("- {}", c.summary)))
                            .collect::<Vec<_>>()
                            .join("\n");
                        (id, last, notes)
                    })
                    .collect();
                Job::ReleasePlan(tag, plan)
            },
        );
    }

    /// Runs `kind` on each repository in order, through the operations journal.
    pub fn ws_run(&self, label: String, kind: MultiKind, repos: Vec<(ProjectId, PathBuf)>) {
        let rs: Vec<(ProjectId, Option<Repo>)> = repos.iter().map(|(id, p)| (*id, self.repo(p))).collect();
        let journal = self.journal.clone();
        self.submit(None, Priority::P0, None, label.clone(), move |c| {
            let mut out: MultiResult = Vec::new();
            for (id, r) in rs {
                let Some(repo) = r else { continue };
                let res = (|| {
                    let mut ids = Vec::new();
                    for op in ops_for(&kind, id, &repo, c)? {
                        let o = run_op(&repo, &op, &journal, c);
                        if !o.ok {
                            return Err(format!("{}: {}", o.label, o.message.lines().next().unwrap_or("")));
                        }
                        ids.extend(o.journal_id);
                    }
                    Ok(ids)
                })();
                out.push((id, res));
            }
            Job::Multi(label, out)
        });
    }
}
