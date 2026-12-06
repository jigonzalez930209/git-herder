//! Drag & drop in the graph: drag a commit (or the branch on it) onto another row and
//! choose merge, rebase or cherry-pick, with a preview of what each would do. The chosen
//! operation goes through the usual confirmations and the undo journal.
use super::navigate::reachable_from;
use super::*;

/// A drop waiting for the user's choice.
#[derive(Clone, Debug, PartialEq)]
pub struct DropPlan {
    pub src: String,
    pub dst: String,
    /// Where the menu opens.
    pub pos: Pos2,
}

/// The name to use for a commit: its first local branch, else remote branch, else the
/// short hash.
fn ref_name(c: &Commit) -> String {
    c.refs
        .iter()
        .find_map(|r| match r {
            RefLabel::HeadBranch(n) | RefLabel::Local(n) => Some(n.clone()),
            _ => None,
        })
        .or_else(|| {
            c.refs.iter().find_map(|r| match r {
                RefLabel::Remote(n) => Some(n.clone()),
                _ => None,
            })
        })
        .unwrap_or_else(|| c.short().to_owned())
}

/// What each choice would do, for the preview.
pub struct Preview {
    pub src: String,
    pub dst: String,
    pub current: String,
    /// Commits of the source that the current branch does not have (merge brings them).
    pub merge_brings: usize,
    /// Commits of the current branch that a rebase onto the target replays.
    pub rebase_replays: usize,
}

pub fn preview(v: &RepoView, plan: &DropPlan) -> Option<Preview> {
    let find = |oid: &str| v.commits.iter().find(|c| c.oid == oid);
    let (s, d) = (find(&plan.src)?, find(&plan.dst)?);
    let head = v.status.as_ref().and_then(|s| s.head_oid.clone())?;
    let current = v
        .status
        .as_ref()
        .and_then(|s| s.branch.clone())
        .unwrap_or_else(|| t("status.detached").to_owned());
    let from_head = reachable_from(&v.commits, &[head.as_str()]);
    let from_src = reachable_from(&v.commits, &[s.oid.as_str()]);
    let from_dst = reachable_from(&v.commits, &[d.oid.as_str()]);
    Some(Preview {
        src: ref_name(s),
        dst: ref_name(d),
        current,
        merge_brings: from_src.difference(&from_head).count(),
        rebase_replays: from_head.difference(&from_dst).count(),
    })
}

/// The menu shown after a drop.
pub fn menu(ctx: &egui::Context, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let Some(plan) = v.drop.clone() else { return };
    let Some(p) = preview(v, &plan) else {
        v.drop = None;
        return;
    };
    let mut close = false;
    egui::Area::new(egui::Id::unique("graph-drop-menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(plan.pos)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label(RichText::new(tf("dnd.title", &[&p.src, &p.dst])).strong());
                ui.separator();
                let mut choice = |ui: &mut Ui, label: String, detail: String, cmd: Cmd| {
                    if crate::ui::read_only::git_button(ui, label)
                        .on_hover_text(&detail)
                        .clicked()
                    {
                        cmds.push(cmd);
                        close = true;
                    }
                    ui.label(crate::ui::muted(ui, detail));
                };
                choice(
                    ui,
                    tf("dnd.merge", &[&p.src, &p.current]),
                    tf("dnd.merge_preview", &[&p.merge_brings, &p.src]),
                    Cmd::Git(
                        id,
                        GitOp::Merge {
                            rev: p.src.clone(),
                            mode: MergeMode::Default,
                        },
                    ),
                );
                choice(
                    ui,
                    tf("dnd.rebase", &[&p.current, &p.dst]),
                    tf("dnd.rebase_preview", &[&p.rebase_replays, &p.dst]),
                    Cmd::Git(id, GitOp::Rebase { onto: p.dst.clone() }),
                );
                choice(
                    ui,
                    tf(
                        "dnd.cherry_pick",
                        &[&&plan.src[..plan.src.len().min(7)], &p.current],
                    ),
                    format!("git cherry-pick {}", &plan.src[..plan.src.len().min(7)]),
                    Cmd::Git(id, GitOp::CherryPick(plan.src.clone())),
                );
                ui.separator();
                if ui.button(t("common.cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
            });
        });
    if close {
        v.drop = None;
    }
}

/// While dragging: a label following the pointer.
pub fn ghost(ui: &Ui, v: &RepoView) {
    let (Some(src), Some(pos)) = (v.drag.as_deref(), ui.ctx().pointer_latest_pos()) else {
        return;
    };
    let Some(c) = v.commits.iter().find(|c| c.oid == src) else {
        return;
    };
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique("graph-drag-ghost"),
    ));
    let text = ref_name(c);
    let galley = painter.layout_no_wrap(
        text,
        egui::FontId::proportional(12.0),
        ui.visuals().strong_text_color(),
    );
    let r = egui::Rect::from_min_size(pos + egui::vec2(12.0, 8.0), galley.size() + egui::vec2(10.0, 6.0));
    painter.rect_filled(r, 4.0, ui.visuals().window_fill);
    painter.rect_stroke(r, 4.0, ui.visuals().window_stroke, egui::StrokeKind::Inside);
    let pos = crate::ui::style::optical_text_pos(&painter, r, &galley);
    painter.galley(pos, galley, ui.visuals().strong_text_color());
}
