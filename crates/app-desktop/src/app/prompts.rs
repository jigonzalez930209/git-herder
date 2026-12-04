//! Name prompts (branches, tags, groups, remotes, worktrees) submission.
use super::*;

impl App {
    pub(crate) fn handle_prompt_submit(&mut self, ctx: &egui::Context) {
        let Some(p) = self.prompt.take() else { return };
        let value = p.value.trim().to_owned();
        let invalid = |e: String| NamePromptState {
            error: Some(e),
            ..p.clone_state()
        };
        match &p.kind {
            PromptKind::NewBranch(id, start) => match git_core::validate_branch_name(&value) {
                Ok(()) => self.handle(
                    ctx,
                    Cmd::Git(
                        *id,
                        GitOp::CreateBranch {
                            name: value,
                            start: start.clone(),
                            checkout: true,
                        },
                    ),
                ),
                Err(e) => self.prompt = Some(invalid(e)),
            },
            PromptKind::RenameBranch(id, old) => match git_core::validate_branch_name(&value) {
                Ok(()) => self.handle(
                    ctx,
                    Cmd::Git(
                        *id,
                        GitOp::RenameBranch {
                            old: old.clone(),
                            new: value,
                        },
                    ),
                ),
                Err(e) => self.prompt = Some(invalid(e)),
            },
            PromptKind::NewTag(id, rev) => match git_core::validate_ref_name(&value) {
                Ok(()) => {
                    let msg = (!p.second.trim().is_empty()).then(|| p.second.trim().to_owned());
                    self.handle(
                        ctx,
                        Cmd::Git(
                            *id,
                            GitOp::CreateTag {
                                name: value,
                                rev: rev.clone(),
                                message: msg,
                            },
                        ),
                    )
                }
                Err(e) => self.prompt = Some(invalid(e)),
            },
            PromptKind::NewGroup => {
                if value.is_empty() {
                    self.prompt = Some(invalid(t("error.empty_name").to_owned()));
                } else {
                    self.store.create_group(&value);
                }
            }
            PromptKind::CreatePr(id, branch) => {
                if value.is_empty() {
                    self.prompt = Some(invalid(t("forge.need_title").to_owned()));
                } else if let (Some(path), Some(forge)) = (
                    self.path_of(*id),
                    self.view(*id).forge.as_ref().and_then(|f| f.forge),
                ) {
                    self.engine.forge_create(*id, &path, forge, branch.clone(), value);
                }
            }
            PromptKind::LfsLock(id) => {
                if !value.is_empty() {
                    self.handle(ctx, Cmd::Git(*id, GitOp::LfsLock(value)));
                }
            }
            PromptKind::Snapshot => {
                if value.is_empty() {
                    self.prompt = Some(invalid(t("views.need_name").to_owned()));
                } else {
                    self.handle(ctx, Cmd::WsSnapshot(value));
                }
            }
            PromptKind::SaveView => {
                if value.is_empty() {
                    self.prompt = Some(invalid(t("views.need_name").to_owned()));
                } else {
                    let f = &self.sidebar;
                    let view = repo_store::SavedView {
                        name: value.clone(),
                        filter: f.filter.clone(),
                        dirty_only: f.dirty_only,
                        ahead_only: f.ahead_only,
                        behind_only: f.behind_only,
                        group: f.group_filter,
                    };
                    // Same name: replaced.
                    let views = &mut self.store.data.saved_views;
                    views.retain(|v| v.name != value);
                    views.push(view);
                    self.sidebar.active_view = Some(value);
                    self.store.mark_dirty();
                }
            }
            PromptKind::BulkCheckout(scope) => match git_core::validate_branch_name(&value) {
                Ok(()) => self.start_bulk(BulkOp::Checkout(value), *scope, None),
                Err(e) => self.prompt = Some(invalid(e)),
            },
            PromptKind::RenameGroup(g) => {
                let _ = self.store.rename_group(*g, &value);
            }
            PromptKind::RenameFile(id, from) => {
                let to = value.trim().replace('\\', "/");
                if !to.is_empty() && to != *from {
                    self.handle(
                        ctx,
                        Cmd::Git(
                            *id,
                            GitOp::Rename {
                                from: from.clone(),
                                to,
                            },
                        ),
                    );
                }
            }
            PromptKind::RenameProject(id) => {
                if !value.is_empty()
                    && let Some(pr) = self.store.project_mut(*id)
                {
                    pr.name = value;
                }
            }
            PromptKind::AddRemote(id) => match git_core::validate_ref_name(&value) {
                Ok(()) if !p.second.trim().is_empty() => self.handle(
                    ctx,
                    Cmd::Git(
                        *id,
                        GitOp::RemoteAdd {
                            name: value,
                            url: p.second.trim().to_owned(),
                        },
                    ),
                ),
                Ok(()) => self.prompt = Some(invalid(t("error.url_required").to_owned())),
                Err(e) => self.prompt = Some(invalid(e)),
            },
            PromptKind::Worktree(id, branch) => {
                if value.is_empty() {
                    self.prompt = Some(invalid(t("error.empty_name").to_owned()));
                } else {
                    let new_branch = (!p.second.trim().is_empty()).then(|| p.second.trim().to_owned());
                    if let Some(nb) = &new_branch
                        && let Err(e) = git_core::validate_branch_name(nb)
                    {
                        self.prompt = Some(invalid(e));
                        return;
                    }
                    self.handle(
                        ctx,
                        Cmd::Git(
                            *id,
                            GitOp::WorktreeAdd {
                                path: PathBuf::from(value),
                                branch: branch.clone(),
                                new_branch,
                            },
                        ),
                    );
                }
            }
        }
    }
}
