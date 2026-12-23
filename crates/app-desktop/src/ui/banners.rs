//! Per-repository banners: missing repo, dubious ownership, operations in progress,
//! authentication, risky config and live progress of long Git commands.
use crisol::egui::Ui;

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};
use crate::ops::GitOp;

/// Missing repo, dubious ownership, in-progress operations, auth required, untrusted config.
pub fn repo_banners(app: &mut App, ui: &mut Ui, id: u64) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    let warn = ui.visuals().warn_fg_color;
    let err = ui.visuals().error_fg_color;
    let trusted = app.store.project(id).is_some_and(|p| p.overrides.trusted);
    let path = app.store.project(id).map(|p| p.path.clone()).unwrap_or_default();
    // Long-running command with progress (fetch / pull / push / clone): show and allow cancel.
    let snap = app.engine.sched.snapshot();
    if let Some((task, _, label, elapsed)) = app.engine.sched.running_for(id)
        && let Some((_, line)) = snap.progress.iter().find(|(t, _)| *t == task)
    {
        let accent = ui.visuals().hyperlink_color;
        let text = tf("banner.progress", &[&label, line, &elapsed.as_secs()]);
        crisol::banner(ui, accent, &text, |ui| {
            if ui.button(t("action.cancel")).clicked() {
                cmds.push(Cmd::CancelTask(task));
            }
        });
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    let v = app.view(id);
    if v.missing {
        crisol::banner(ui, err, &tf("banner.missing", &[&path.display()]), |ui| {
            if ui.button(t("action.locate")).clicked() {
                cmds.push(Cmd::LocateProject(id));
            }
            if ui.button(t("action.remove")).clicked() {
                cmds.push(Cmd::RemoveProject(id));
            }
        });
        return cmds;
    }
    if v.failure == Some(git_core::FailureKind::DubiousOwnership) {
        let cmd = format!(
            "git config --global --add safe.directory {}",
            crate::ops::shell_quote(&path.display().to_string())
        );
        crisol::banner(ui, warn, t("banner.dubious"), |ui| {
            if ui.button(t("action.copy_fix")).clicked() {
                cmds.push(Cmd::CopyText(cmd.clone()));
            }
            if ui.button(t("action.run_in_terminal")).clicked() {
                cmds.push(Cmd::RunInTerminal(id, cmd.clone()));
            }
        });
    } else if let Some(e) = &v.status_error {
        crisol::banner(ui, err, e.lines().next().unwrap_or(""), |_| {});
    }
    if let Some(s) = &v.status
        && let Some(op) = s.operation
    {
        let conflicts = s.conflicted();
        let text = crate::i18n::tn(
            "banner.in_progress",
            conflicts,
            &[&crate::ops::progress_text(op), &conflicts],
        );
        crisol::banner(ui, warn, &text, |ui| {
            use git_core::repo::SequencerAction as A;
            if op == git_core::InProgressOp::Bisect {
                if crate::ui::read_only::git_button(ui, t("action.bisect_reset")).clicked() {
                    cmds.push(Cmd::Git(id, GitOp::BisectReset));
                }
                return;
            }
            if conflicts == 0 && crate::ui::read_only::git_button(ui, t("action.continue")).clicked() {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::Sequencer {
                        op,
                        action: A::Continue,
                    },
                ));
            }
            if op != git_core::InProgressOp::Merge
                && crate::ui::read_only::git_button(ui, t("action.skip")).clicked()
            {
                cmds.push(Cmd::Git(id, GitOp::Sequencer { op, action: A::Skip }));
            }
            if crate::ui::read_only::git_button(ui, t("action.abort")).clicked() {
                cmds.push(Cmd::Git(id, GitOp::Sequencer { op, action: A::Abort }));
            }
        });
    }
    if let Some(s) = &v.status
        && s.detached
        && let Some(oid) = s.head_oid.clone()
    {
        crisol::banner(ui, warn, t("attention.detached"), |ui| {
            if crate::ui::read_only::git_button(ui, t("graph.new_branch")).clicked() {
                cmds.push(Cmd::BranchPrompt(id, Some(oid.clone())));
            }
        });
    }
    if let Some(f) = &v.last_failure
        && f.kind == Some(git_core::FailureKind::AuthRequired)
    {
        let command = f.interactive_command.clone().unwrap_or_default();
        crisol::banner(
            ui,
            warn,
            &tf("banner.auth", &[&crate::ops::label_text(&f.label)]),
            |ui| {
                if ui.button(t("action.run_in_terminal")).clicked() {
                    cmds.push(Cmd::RunInTerminal(id, command.clone()));
                }
            },
        );
    }
    if !trusted
        && let Some(i) = &v.info
        && !i.risky_config.is_empty()
    {
        let keys: Vec<String> = i.risky_config.iter().map(|(k, v)| format!("{k} = {v}")).collect();
        crisol::banner(ui, warn, &tf("banner.risky", &[&keys.join(", ")]), |ui| {
            if ui.button(t("action.trust")).clicked() {
                cmds.push(Cmd::TrustRepo(id));
            }
        });
    }
    cmds
}
