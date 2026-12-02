//! AI assistant requests and answers. Every request checks: the assistant is on, the
//! repository is trusted and consented (asked once per repository).
use super::*;
use crate::ai::AiTask;

/// The assistant's state in the app.
#[derive(Default)]
pub struct AiState {
    pub running: bool,
    /// A request waiting for the user to allow this repository.
    pub pending_consent: Option<(ProjectId, AiTask)>,
    /// An explanation to show: (title, text).
    pub explanation: Option<(String, String)>,
    /// The question typed in the dashboard's "Ask the history" field.
    pub question: String,
}

impl App {
    pub(crate) fn ai_request(&mut self, id: ProjectId, task: AiTask) {
        let s = self.store.data.settings.ai.clone();
        if !s.enabled {
            self.toasts.info(t("ai.disabled"));
            return;
        }
        if let AiTask::AskHistory(q) = task {
            self.ai.running = true;
            self.engine.ai_ask(s, q);
            return;
        }
        let Some(p) = self.store.project(id) else { return };
        if !p.overrides.trusted {
            self.toasts.error(t("ai.untrusted"));
            return;
        }
        if !p.overrides.ai_consent {
            self.ai.pending_consent = Some((id, task));
            return;
        }
        let Some(path) = self.path_of(id) else { return };
        let upstream = self
            .views
            .get(&id)
            .and_then(|v| v.status.as_ref())
            .and_then(|s| s.upstream.clone());
        self.ai.running = true;
        self.engine.ai_run(id, &path, s, task, upstream);
    }

    /// The user answered the consent question for the pending request.
    pub(crate) fn ai_consent(&mut self, allow: bool) {
        let Some((id, task)) = self.ai.pending_consent.take() else {
            return;
        };
        if allow {
            if let Some(p) = self.store.project_mut(id) {
                p.overrides.ai_consent = true;
                self.store.mark_dirty();
            }
            self.ai_request(id, task);
        }
    }

    pub(crate) fn ai_answer(
        &mut self,
        id: ProjectId,
        task: AiTask,
        r: Result<(String, Option<String>), String>,
    ) {
        self.ai.running = false;
        let (text, note) = match r {
            Ok(x) => x,
            Err(e) => {
                self.toast_err(tf("ai.failed", &[&e]));
                return;
            }
        };
        if let Some(n) = note {
            self.toasts.info(n);
        }
        match task {
            AiTask::CommitMessage => self.view(id).commit_box.message = text,
            AiTask::PrTitle => {
                let branch = self
                    .views
                    .get(&id)
                    .and_then(|v| v.status.as_ref())
                    .and_then(|s| s.branch.clone());
                if let Some(b) = branch {
                    self.prompt = Some(NamePromptState {
                        kind: PromptKind::CreatePr(id, b),
                        value: text.lines().next().unwrap_or("").trim().to_owned(),
                        second: String::new(),
                        error: None,
                    });
                }
            }
            AiTask::ExplainCommit(oid) => {
                self.ai.explanation =
                    Some((tf("ai.explain_commit_title", &[&&oid[..oid.len().min(7)]]), text));
            }
            AiTask::ExplainConflict(path) => {
                self.ai.explanation = Some((tf("ai.explain_conflict_title", &[&path]), text));
            }
            AiTask::AskHistory(_) => match crate::ai::parse_search(&text) {
                // Shown in the search fields: the user sees and can edit it before running it.
                Some(spec) => {
                    let g = &mut self.global_search;
                    g.query = spec.text;
                    g.content = spec.content;
                    g.path = spec.path.unwrap_or_default();
                    self.toasts.info(t("ai.search_ready"));
                }
                None => self.toast_err(t("ai.search_unclear")),
            },
        }
    }
}
