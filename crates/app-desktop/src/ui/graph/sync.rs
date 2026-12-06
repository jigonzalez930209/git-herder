//! Fetch / pull / push icon buttons of the graph toolbar, with count badges: solid for
//! the current branch, outlined grey for other local branches (the tooltip says which).
use crisol::egui::{self, Color32, FontId, Stroke, Ui};
use git_core::PullStrategy;
use repo_store::ProjectId;

use crate::app::Cmd;
use crate::i18n::{t, tf};
use crate::ops::GitOp;
use crate::state::RepoView;

const PULL: Color32 = Color32::from_rgb(9, 105, 218);
const PUSH: Color32 = Color32::from_rgb(46, 160, 67);
const OTHER: Color32 = Color32::from_rgb(110, 119, 129);

/// Count pill over the top-right corner of a button.
fn count_badge(ui: &Ui, button: egui::Rect, n: u32, color: Color32, solid: bool) {
    let text = if n > 99 { "99+".to_owned() } else { n.to_string() };
    let fg = if solid { Color32::WHITE } else { color };
    let galley = ui.painter().layout_no_wrap(text, FontId::proportional(9.5), fg);
    let size = egui::vec2((galley.size().x + 6.0).max(13.0), 13.0);
    let rect = egui::Rect::from_center_size(button.right_top() + egui::vec2(-2.0, 3.0), size);
    let (bg, stroke) = if solid {
        (color, Stroke::new(1.0, ui.visuals().panel_fill))
    } else {
        (ui.visuals().panel_fill, Stroke::new(1.0, color))
    };
    // Drawn on a layer above the toolbar so the neighbouring button does not cover it.
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        ui.scope_id().with("sync-badges"),
    ));
    let painter = painter.with_clip_rect(ui.clip_rect());
    painter.rect(rect, 6.5, bg, stroke, egui::StrokeKind::Outside);
    let pos = crate::ui::style::optical_text_pos(&painter, rect, &galley);
    painter.galley(pos, galley, fg);
}

/// Icon button with a badge; returns true when clicked.
fn button(ui: &mut Ui, icon: &str, tip: &str, current: u32, other: u32, color: Color32) -> bool {
    let (clicked, rect) = crate::ui::style::icon_button_at(ui, icon, tip);
    if current > 0 {
        count_badge(ui, rect, current, color, true);
    } else if other > 0 {
        count_badge(ui, rect, other, OTHER, false);
    }
    clicked
}

/// Tooltip lines for the other local branches that are ahead (`up`) or behind.
fn others(v: &RepoView, up: bool) -> (u32, Vec<String>) {
    let mut total = 0;
    let mut lines = Vec::new();
    for b in v.info.iter().flat_map(|i| &i.branches) {
        let n = if up { b.ahead } else { b.behind };
        if b.is_remote || b.is_head || n == 0 {
            continue;
        }
        total += n;
        lines.push(format!("  {}: {n}", b.name));
    }
    (total, lines)
}

fn tooltip(head: String, others_title: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        head
    } else {
        format!("{head}\n{others_title}\n{}", lines.join("\n"))
    }
}

pub(super) fn sync_buttons(
    ui: &mut Ui,
    v: &RepoView,
    id: ProjectId,
    pull: PullStrategy,
    cmds: &mut Vec<Cmd>,
) {
    let Some(s) = &v.status else { return };
    let branch = s.branch.clone().unwrap_or_else(|| "HEAD".into());
    if crate::ui::style::icon_button(ui, "cloud-download", t("sync.tip_fetch")) {
        cmds.push(Cmd::Git(
            id,
            GitOp::Fetch {
                remote: None,
                prune: true,
            },
        ));
    }
    if crate::ui::style::icon_button(ui, "folder-sync", t("sync.tip_fetch_all_branches")) {
        cmds.push(Cmd::Git(id, GitOp::FetchAllBranches));
    }
    let (other_behind, lines) = others(v, false);
    let head = if s.behind > 0 {
        tf("sync.tip_pull", &[&s.behind, &branch])
    } else {
        tf("sync.tip_up_to_date", &[&branch])
    };
    let tip = tooltip(head, t("sync.tip_other_pull"), &lines);
    if button(ui, "arrow-down-to-line", &tip, s.behind, other_behind, PULL) {
        cmds.push(Cmd::Git(id, GitOp::Pull(pull)));
    }
    let publish = s.upstream.is_none() && s.branch.is_some();
    let (other_ahead, lines) = others(v, true);
    let head = if publish {
        tf("sync.tip_publish", &[&branch])
    } else if s.ahead > 0 {
        tf("sync.tip_push", &[&s.ahead, &branch])
    } else {
        tf("sync.tip_up_to_date", &[&branch])
    };
    let tip = tooltip(head, t("sync.tip_other_push"), &lines);
    let icon = if publish {
        "cloud-upload"
    } else {
        "arrow-up-from-line"
    };
    if button(ui, icon, &tip, s.ahead, other_ahead, PUSH) {
        cmds.push(Cmd::Git(
            id,
            GitOp::Push {
                remote: None,
                branch: s.branch.clone(),
                set_upstream: publish,
                force_with_lease: false,
                tags: false,
            },
        ));
    }
    crate::ui::style::icon_menu(ui, "ellipsis", t("sync.more"), |ui| {
        if crate::ui::read_only::git_button(ui, t("sync.force_with_lease")).clicked() {
            cmds.push(Cmd::Git(
                id,
                GitOp::Push {
                    remote: None,
                    branch: s.branch.clone(),
                    set_upstream: false,
                    force_with_lease: true,
                    tags: false,
                },
            ));
            ui.close();
        }
        if crate::ui::read_only::git_button(ui, t("sync.push_tags")).clicked() {
            cmds.push(Cmd::Git(
                id,
                GitOp::Push {
                    remote: None,
                    branch: None,
                    set_upstream: false,
                    force_with_lease: false,
                    tags: true,
                },
            ));
            ui.close();
        }
        for (k, st) in [
            ("pull.ff_only", PullStrategy::FastForwardOnly),
            ("pull.merge", PullStrategy::Merge),
            ("pull.rebase", PullStrategy::Rebase),
        ] {
            if crate::ui::read_only::git_button(ui, format!("{} ({})", t("cmd.pull"), t(k))).clicked() {
                cmds.push(Cmd::Git(id, GitOp::Pull(st)));
                ui.close();
            }
        }
        if crate::ui::read_only::git_button(ui, t("cmd.stash")).clicked() {
            cmds.push(Cmd::Git(
                id,
                GitOp::StashPush {
                    message: None,
                    include_untracked: true,
                    paths: Vec::new(),
                },
            ));
            ui.close();
        }
        if crate::ui::read_only::git_button(ui, t("cmd.undo")).clicked() {
            cmds.push(Cmd::UndoLast(id));
            ui.close();
        }
    });
}
