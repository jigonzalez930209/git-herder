//! AI assistant tasks on the scheduler: gather the material (staged diff, commits to
//! push, a commit, a conflict), keep private files out, ask the model.
use super::*;
use crate::ai::{AiTask, diff_text, prompt, transport};

impl Engine {
    /// Runs `task` for repository `id` (`upstream` for a pull-request title).
    pub fn ai_run(
        &self,
        id: ProjectId,
        path: &Path,
        settings: repo_store::AiSettings,
        task: AiTask,
        upstream: Option<String>,
    ) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::Ai(id, task, Err(e)));
        };
        let t = task.clone();
        self.submit(
            Some(id),
            Priority::P1,
            Some(format!("ai:{id}")),
            "AI assistant".into(),
            move |c| {
                let r: Result<(String, Option<String>), String> = (|| {
                    let (material, note) = match &t {
                        AiTask::CommitMessage => diff_text(&repo.diff_staged(None, false, c).map_err(err)?),
                        AiTask::PrTitle => {
                            let u = upstream
                                .clone()
                                .ok_or("the branch has no upstream yet: push it first")?;
                            let log = repo
                                .log(
                                    &git_core::log::LogQuery {
                                        revisions: vec![format!("{u}..HEAD")],
                                        ..git_core::log::LogQuery::page(0, 50)
                                    },
                                    c,
                                )
                                .map_err(err)?;
                            let (diff, note) = diff_text(&repo.diff_range(&u, Some("HEAD"), c).map_err(err)?);
                            let titles: Vec<String> =
                                log.iter().map(|c| format!("- {}", c.summary)).collect();
                            (format!("Commits:\n{}\n\nDiff:\n{diff}", titles.join("\n")), note)
                        }
                        AiTask::ExplainCommit(oid) => {
                            let d = repo.commit_details(oid, c).map_err(err)?;
                            let (diff, note) = diff_text(&repo.diff_commit(oid, c).map_err(err)?);
                            (format!("Message:\n{}\n\nDiff:\n{diff}", d.message), note)
                        }
                        AiTask::ExplainConflict(file) => {
                            let [base, ours, theirs] = repo.conflict_versions(file, c).map_err(err)?;
                            let v = |x: Option<String>| x.unwrap_or_else(|| "(absent)".into());
                            (
                                format!(
                                    "Base version:\n{}\n\nOur version:\n{}\n\nTheir version:\n{}",
                                    v(base),
                                    v(ours),
                                    v(theirs)
                                ),
                                None,
                            )
                        }
                        AiTask::AskHistory(q) => (q.clone(), None),
                    };
                    let (system, text) = prompt(&t, &material);
                    Ok((transport::ask(&settings, &system, &text, c)?, note))
                })();
                Job::Ai(id, t, r)
            },
        );
    }
}

impl Engine {
    /// A question about the history: no repository content is sent, only the question.
    pub fn ai_ask(&self, settings: repo_store::AiSettings, question: String) {
        self.submit(
            None,
            Priority::P1,
            Some("ai:ask".into()),
            "AI assistant".into(),
            move |c| {
                let task = AiTask::AskHistory(question.clone());
                let (system, text) = prompt(&task, &question);
                Job::Ai(
                    crate::app::DASHBOARD,
                    task,
                    transport::ask(&settings, &system, &text, c).map(|a| (a, None)),
                )
            },
        );
    }
}
