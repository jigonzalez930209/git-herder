//! Analytics, operations, clone, scanning, global search and update checks.
use super::*;

impl Engine {
    /// Heavy analytics at P3; served from cache when HEAD did not change.
    pub fn analytics(&self, id: ProjectId, path: &Path, force: bool, disk: bool, now: i64) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::Analytics(id, String::new(), Err(e)));
        };
        let cache = self.cache.clone();
        let max = self.analytics_max_commits;
        self.submit(
            Some(id),
            Priority::P3,
            Some(format!("analytics:{id}")),
            format!("analytics {}", short_name(path)),
            move |c| {
                let head = repo.head_oid(c).ok().flatten().unwrap_or_default();
                if !force
                    && let Some(cache) = &cache
                    && let Ok(Some(json)) = cache.lock().get_fresh(id, "analytics", &head)
                    && let Ok(a) = serde_json::from_str::<Analytics>(&json)
                {
                    return Job::Analytics(id, head, Ok(Box::new(a)));
                }
                let r = (|| -> Result<Analytics, git_analytics::AnalyticsError> {
                    let disk = if disk {
                        Some(git_analytics::disk::analyze_disk(&repo, c)?)
                    } else {
                        None
                    };
                    let activity = git_analytics::activity::analyze_activity(&repo, max, c)?;
                    let health = git_analytics::health::analyze_health(&repo, disk.as_ref(), now, c)?;
                    Ok(Analytics {
                        disk,
                        activity,
                        health,
                        computed_at: now,
                    })
                })();
                if let (Ok(a), Some(cache)) = (&r, &cache)
                    && let Ok(json) = serde_json::to_string(a)
                {
                    let _ = cache.lock().put(id, "analytics", &head, &json);
                }
                Job::Analytics(id, head, r.map(Box::new).map_err(|e| e.to_string()))
            },
        );
    }

    /// Run a user operation at P0, through the journal.
    pub fn run(&self, id: ProjectId, path: &Path, op: GitOp) -> Option<TaskId> {
        let repo = self.repo(path)?;
        let journal = self.journal.clone();
        let label = op.label();
        let network = op.is_network();
        self.submit(Some(id), Priority::P0, None, label, move |c| {
            let repo = Repo {
                background: true,
                ..repo
            };
            let _ = network;
            Job::Op(id, Box::new(run_op(&repo, &op, &journal, c)))
        })
    }

    /// Background network op for bulk actions (P2, sequential).
    pub fn run_background(&self, id: ProjectId, path: &Path, op: GitOp) -> Option<TaskId> {
        let repo = self.repo(path)?;
        let journal = self.journal.clone();
        self.submit(
            Some(id),
            Priority::P2,
            Some(format!("bulk:{id}:{}", op.label())),
            format!("{} {}", op.label(), short_name(path)),
            move |c| Job::Op(id, Box::new(run_op(&repo, &op, &journal, c))),
        )
    }

    /// Commit box warnings from the staged diff, on the worker (never on the UI thread).
    pub fn load_warnings(&self, id: ProjectId, path: &Path, large_mb: u64) {
        let Some(repo) = self.repo(path) else { return };
        let root = path.to_path_buf();
        self.submit(
            Some(id),
            Priority::P1,
            Some(format!("warnings:{id}")),
            format!("diff --cached {}", short_name(path)),
            move |c| {
                let staged = repo.diff_staged(None, false, c).unwrap_or_default();
                Job::Warnings(id, crate::ops::commit_warnings(&staged, &root, large_mb))
            },
        );
    }

    pub fn clone_repo(
        &self,
        url: String,
        dest: PathBuf,
        depth: Option<u32>,
        blobless: bool,
    ) -> Option<TaskId> {
        let git = self.git.clone()?;
        self.submit(None, Priority::P0, None, format!("clone {url}"), move |c| {
            Job::Clone(
                crate::ops::clone(&git, &url, &dest, depth, blobless, c)
                    .map(|r| r.root)
                    .map_err(err),
            )
        })
    }

    /// Message of the last commit, for amending it.
    pub fn last_message(&self, id: ProjectId, path: &Path) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(
            Some(id),
            Priority::P0,
            Some(format!("last-message:{id}")),
            format!("last message {}", short_name(path)),
            move |c| Job::LastMessage(id, repo.last_commit_message(c).map_err(err)),
        );
    }

    pub fn scan_root(&self, root: PathBuf) {
        self.submit(
            None,
            Priority::P0,
            None,
            format!("scan {}", root.display()),
            move |c| Job::Scan(git_analytics::disk::find_repositories(&root, 4, c)),
        );
    }

    /// Resolve a dropped/added path to its repository top level.
    pub fn discover(&self, id: ProjectId, path: PathBuf) {
        let Some(git) = self.git.clone() else { return };
        self.submit(None, Priority::P0, None, "discover".into(), move |c| {
            Job::Discover(id, Repo::discover(git, &path, c).map(|r| r.root).map_err(err))
        });
    }

    /// Cross-repository commit search (sequential, P1).
    pub fn global_search(&self, spec: SearchSpec, repos: Vec<(ProjectId, PathBuf)>) -> bool {
        let Some(git) = self.git.clone() else { return false };
        let trusted = self.trusted.clone();
        let policy = self.untrusted_policy();
        self.submit(
            None,
            Priority::P1,
            Some("global-search".into()),
            format!("search {}", spec.text),
            move |c| {
                let query = spec.text.clone();
                let mut out: Vec<(ProjectId, Commit)> = Vec::new();
                for (id, path) in repos {
                    if c.is_cancelled() {
                        break;
                    }
                    let mut repo = Repo::new(git.clone(), &path);
                    if !trusted.contains(&path) {
                        repo = repo.untrusted(policy.clone());
                    }
                    let base = LogQuery {
                        path: spec.path.clone(),
                        ..LogQuery::page(0, 50)
                    };
                    // Content: commits that add or remove the text (pickaxe).
                    if spec.content {
                        let q = LogQuery {
                            pickaxe: Some(query.clone()),
                            ..base
                        };
                        if let Ok(v) = repo.log(&q, c) {
                            out.extend(v.into_iter().map(|cm| (id, cm)));
                        }
                        continue;
                    }
                    let is_hash = query.len() >= 4 && query.chars().all(|ch| ch.is_ascii_hexdigit());
                    if is_hash {
                        if let Ok(oid) = repo.rev_parse(&query, c)
                            && let Ok(mut v) = repo.log(
                                &LogQuery {
                                    revisions: vec![oid],
                                    ..LogQuery::page(0, 1)
                                },
                                c,
                            )
                        {
                            out.extend(v.drain(..).map(|cm| (id, cm)));
                        }
                        continue;
                    }
                    for q in [
                        LogQuery {
                            grep: Some(query.clone()),
                            ..base.clone()
                        },
                        LogQuery {
                            author: Some(query.clone()),
                            ..base.clone()
                        },
                    ] {
                        if let Ok(v) = repo.log(&q, c) {
                            for cm in v {
                                if !out.iter().any(|(_, o)| o.oid == cm.oid) {
                                    out.push((id, cm));
                                }
                            }
                        }
                    }
                }
                out.sort_by_key(|x| std::cmp::Reverse(x.1.committer_time));
                out.truncate(300);
                Job::Search(spec, out)
            },
        )
        .is_some()
    }

    /// The user's own commits (each repository's `user.email`) since `since`, for the
    /// activity timeline.
    pub fn activity(&self, since: i64, repos: Vec<(ProjectId, PathBuf)>) -> bool {
        let Some(git) = self.git.clone() else { return false };
        let trusted = self.trusted.clone();
        let policy = self.untrusted_policy();
        self.submit(
            None,
            Priority::P2,
            Some("activity".into()),
            "activity timeline".into(),
            move |c| {
                let mut out = Vec::new();
                for (id, path) in repos {
                    if c.is_cancelled() {
                        break;
                    }
                    let mut repo = Repo::new(git.clone(), &path);
                    if !trusted.contains(&path) {
                        repo = repo.untrusted(policy.clone());
                    }
                    let Ok(Some(email)) = repo.config_get("user.email", c) else {
                        continue;
                    };
                    let q = LogQuery {
                        since: Some(since),
                        author: Some(email),
                        ..LogQuery::page(0, 500)
                    };
                    if let Ok(v) = repo.log(&q, c) {
                        out.extend(v.into_iter().map(|cm| (id, cm)));
                    }
                }
                out.sort_by_key(|x| std::cmp::Reverse(x.1.author_time));
                Job::Activity(since, out)
            },
        )
        .is_some()
    }

    /// Opt-in update check: `git ls-remote --tags` on the project repository (no HTTP client).
    pub fn check_update(&self, current: &'static str) {
        let Some(git) = self.git.clone() else { return };
        // Runs outside any repository: from the app's own folder, and Git may not walk
        // up to find one (a shared temp folder could hold someone else's `.git`).
        let cwd = self
            .no_hooks_dir
            .parent()
            .map_or_else(|| self.no_hooks_dir.clone(), Path::to_path_buf);
        self.submit(
            None,
            Priority::P2,
            Some("update-check".into()),
            "update check".into(),
            move |c| {
                let cmd = GitCommand::network(&cwd)
                    .env("GIT_CEILING_DIRECTORIES", &cwd)
                    .env("GIT_DIR", cwd.join("no-repository"))
                    .args(["ls-remote", "--tags", "--refs", crate::REPOSITORY_URL])
                    .timeout(Duration::from_secs(20));
                let r = git
                    .run(&cmd, c)
                    .map_err(err)
                    .map(|o| crate::update::newer_version(current, &o.stdout_str()));
                Job::UpdateCheck(r)
            },
        );
    }
}
