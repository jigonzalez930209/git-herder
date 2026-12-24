//! Bottom-right panel: the contextual inspector. Working tree staging (file, hunk and
//! line level), commit composition, diff viewer, commit inspection and repository
//! resources (branches, stashes, tags, remotes, worktrees, file history / blame, tools).
mod diff;
mod diff_rows;
pub(crate) use diff_rows::*;
mod images;
#[allow(unused_imports)]
pub use diff::*;
#[allow(unused_imports)]
pub use images::*;
mod file;
pub(crate) use file::*;
mod files;
#[allow(unused_imports)]
pub use files::*;
mod changes;
#[allow(unused_imports)]
pub use changes::*;
mod commit;
#[allow(unused_imports)]
pub use commit::*;
mod resources;
#[allow(unused_imports)]
pub use resources::*;
mod hooks;
pub(crate) use hooks::*;
mod lfs;
pub(crate) use lfs::*;
mod pulls;
mod radar;
pub mod semantic;
pub(crate) use radar::*;
pub(crate) use semantic::{conflict_assist, semantic_summary, symbols_panel};
mod notes;
pub(crate) use notes::*;
mod reflog;
pub(crate) use reflog::*;
mod tree;
pub(crate) use pulls::*;
pub(crate) use tree::*;
mod tools;
use std::collections::BTreeSet;
#[allow(unused_imports)]
pub use tools::*;

use crisol::egui::{self, Color32, RichText, Sense, Ui, text::LayoutJob};
use git_core::diff::{FileDiff, LineKind};
use git_core::repo::SignatureStatus;
use git_core::{BisectMark, FileEntry, RebaseAction};
use repo_store::ProjectId;

use crate::app::{App, Cmd};
use crate::engine::DiffKey;
use crate::i18n::{t, tf};
use crate::ops::GitOp;
use crate::state::{InspectorTab, RepoView, ToolsSubTab, WORKTREE_ROW};

pub(crate) const ADD: Color32 = Color32::from_rgb(60, 170, 90);
pub(crate) const DEL: Color32 = Color32::from_rgb(220, 80, 70);

// ------------------------------------------------------------------ entry point

pub fn show(app: &mut App, ui: &mut Ui, id: ProjectId) -> Vec<Cmd> {
    crate::ui::style::panel(ui, |ui| show_inner(app, ui, id))
}

fn show_inner(app: &mut App, ui: &mut Ui, id: ProjectId) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    if app.views.get(&id).is_some_and(|v| v.conflict.is_some()) {
        return super::conflict::show(app, ui, id);
    }
    let v = app.view(id);
    if v.tab.group() == InspectorTab::Branches {
        ui.horizontal_wrapped(|ui| {
            for sub in [
                InspectorTab::Branches,
                InspectorTab::Tags,
                InspectorTab::Stashes,
                InspectorTab::Remotes,
            ] {
                if ui.selectable_label(v.tab == sub, t(sub.key())).clicked() {
                    v.tab = sub;
                    v.tab_chosen = true;
                }
            }
        });
        ui.separator();
    } else if v.tab.group() == InspectorTab::Tools {
        ui.horizontal_wrapped(|ui| {
            for (sub, label) in [
                (ToolsSubTab::Reflog, t("reflog.title")),
                (ToolsSubTab::RebaseBisect, t("tools.rebase_bisect")),
                (ToolsSubTab::RangeDiff, t("rangediff.title")),
                (ToolsSubTab::Hooks, t("hooks.title")),
            ] {
                let on = v.tab == InspectorTab::Tools && v.tools_sub == sub;
                if ui.selectable_label(on, label).clicked() {
                    v.tab = InspectorTab::Tools;
                    v.tools_sub = sub;
                    v.tab_chosen = true;
                }
            }
            for tab in [InspectorTab::Worktrees, InspectorTab::File] {
                if ui.selectable_label(v.tab == tab, t(tab.key())).clicked() {
                    v.tab = tab;
                    v.tab_chosen = true;
                }
            }
        });
        ui.separator();
    }
    match v.tab {
        InspectorTab::General => {}
        InspectorTab::Changes => changes_tab(app, ui, id, &mut cmds),
        InspectorTab::Commit => commit_tab(app, ui, id, &mut cmds),
        InspectorTab::Branches => branches_tab(ui, app.view(id), id, &mut cmds),
        InspectorTab::Stashes => stashes_tab(ui, app.view(id), id, &mut cmds),
        InspectorTab::Tags => tags_tab(ui, app.view(id), id, &mut cmds),
        InspectorTab::Remotes => remotes_tab(ui, app.view(id), id, &mut cmds),
        InspectorTab::Worktrees => worktrees_tab(ui, app.view(id), id, &mut cmds),
        InspectorTab::File => file_tab(ui, app.view(id), id, &mut cmds),
        InspectorTab::Tools => match v.tools_sub {
            ToolsSubTab::Reflog => reflog_section(ui, app.view(id), id, &mut cmds),
            ToolsSubTab::RebaseBisect => tools_tab(ui, app.view(id), id, &mut cmds),
            ToolsSubTab::RangeDiff => range_diff_section(ui, app.view(id), id, &mut cmds),
            ToolsSubTab::Hooks => {
                let trusted = app.store.project(id).is_some_and(|p| p.overrides.trusted);
                hooks_section(ui, app.view(id), id, trusted, &mut cmds);
            }
        },
        InspectorTab::Radar => radar_tab(ui, app.view(id), id, &mut cmds),
        InspectorTab::PullRequests => {
            let ai = app.store.data.settings.ai.enabled;
            pulls_tab(ui, app.view(id), id, ai, &mut cmds)
        }
    }
    cmds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_spans() {
        let (a, b) = changed_span("let x = 1;", "let x = 22;");
        assert_eq!(&"let x = 1;"[a.0..a.1], "1");
        assert_eq!(&"let x = 22;"[b.0..b.1], "22");
        // Unicode boundaries stay valid.
        let (a, b) = changed_span("año ñ", "año é");
        assert_eq!(&"año ñ"[a.0..a.1], "ñ");
        assert_eq!(&"año é"[b.0..b.1], "é");
        assert_eq!(changed_span("same", "same"), ((4, 4), (4, 4)));
    }

    #[test]
    fn coauthor_trailers() {
        assert_eq!(with_coauthors("feat: x\n", ""), "feat: x");
        assert_eq!(
            with_coauthors("feat: x", "A <a@x>, B <b@x>"),
            "feat: x\n\nCo-authored-by: A <a@x>\nCo-authored-by: B <b@x>"
        );
    }

    #[test]
    fn fifty_seventy_two() {
        assert_eq!(message_metrics("short\n\nbody line"), (5, 9));
        assert_eq!(message_metrics(""), (0, 0));
    }
}
