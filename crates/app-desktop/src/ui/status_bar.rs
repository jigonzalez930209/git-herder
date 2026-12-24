//! Interactive bottom status bar: clickable branch, dirty changes, LFS, queue and
//! read-only indicators alongside repository and Git status.
use crisol::egui::{self, RichText, Sense, Ui};

use crate::app::{App, BottomTab, Cmd, DASHBOARD};
use crate::i18n::{t, tf};
use crate::state::InspectorTab;

struct Segment {
    text: String,
    tooltip: Option<String>,
    warn: bool,
    action: Option<Cmd>,
}

impl Segment {
    fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tooltip: None,
            warn: false,
            action: None,
        }
    }
    fn tooltip(mut self, tip: impl Into<String>) -> Self {
        self.tooltip = Some(tip.into());
        self
    }
    fn warning(mut self) -> Self {
        self.warn = true;
        self
    }
    fn on_click(mut self, cmd: Cmd) -> Self {
        self.action = Some(cmd);
        self
    }
    fn show(self, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
        let color = if self.warn {
            ui.visuals().warn_fg_color
        } else {
            ui.visuals().text_color()
        };
        let label = RichText::new(self.text).small().color(color);
        let resp = if self.action.is_some() {
            ui.add(egui::Button::new(label).frame(false).sense(Sense::click()))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            ui.add(egui::Button::new(label).frame(false).sense(Sense::hover()))
        };
        let clicked = match self.tooltip {
            Some(tip) => resp.on_hover_text(tip).clicked(),
            None => resp.clicked(),
        };
        if clicked && let Some(cmd) = self.action {
            cmds.push(cmd);
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    let snap = app.engine.sched.snapshot();
    let mut left = Vec::new();
    let mut right = Vec::new();
    if let Some(id) = app.active().filter(|a| *a != DASHBOARD)
        && let Some(p) = app.store.project(id)
    {
        left.push(Segment::plain(format!("■ {}", p.name)).tooltip(p.path.display().to_string()));
        if let Some(s) = app.views.get(&id).and_then(|v| v.status.as_ref()) {
            let branch = s
                .branch
                .clone()
                .unwrap_or_else(|| format!("({})", t("status.detached")));
            left.push(
                Segment::plain(format!("{branch}  ⬆{} ⬇{}", s.ahead, s.behind))
                    .tooltip(t("tab.refs"))
                    .on_click(Cmd::ShowView(id, InspectorTab::Branches)),
            );
            if s.is_dirty() {
                let n = s.entries.len();
                let key = if n == 1 { "status.change" } else { "status.changes" };
                left.push(
                    Segment::plain(tf(key, &[&n]))
                        .tooltip(t("tab.changes"))
                        .on_click(Cmd::ShowView(id, InspectorTab::Changes)),
                );
            }
        }
        if let Some(i) = app.views.get(&id).and_then(|v| v.info.as_ref()) {
            if ui.available_width() >= 760.0 {
                let (sign, tip) = if i.signing.enabled {
                    (
                        format!("{} {}", t("status.signing"), i.signing.format),
                        t("status.signing_tip"),
                    )
                } else {
                    (t("status.unsigned").to_owned(), t("status.unsigned_tip"))
                };
                right.push(Segment::plain(sign).tooltip(tip));
            }
            if i.shallow {
                right.push(Segment::plain(t("status.shallow")).warning());
            }
            if i.lfs {
                right.push(
                    Segment::plain("LFS")
                        .tooltip(t("tab.worktrees"))
                        .on_click(Cmd::ShowView(id, InspectorTab::Worktrees)),
                );
            }
        }
    }
    let long = snap
        .running
        .iter()
        .find(|r| r.3 >= std::time::Duration::from_millis(400));
    let queue = match long {
        None if snap.paused => tf("status.queue_paused", &[&snap.total_pending()]),
        None => t("status.queue_idle").to_owned(),
        Some((task, p, label, _)) => {
            let busy = tf("status.queue_busy", &[&p.label(), label, &snap.total_pending()]);
            match snap.progress.iter().find(|(t, _)| t == task) {
                Some((_, line)) => format!("{busy} · {line}"),
                None => busy,
            }
        }
    };
    let mut q = Segment::plain(queue)
        .tooltip(tf(
            "status.queue_tip",
            &[&app.engine.log.total(), &app.engine.log.max_concurrent()],
        ))
        .on_click(Cmd::OpenBottomTab(BottomTab::Output));
    if app.engine.log.concurrent() > 1 {
        q = q.warning();
    }
    right.push(q);
    if let Some(v) = app.updates.version() {
        right.push(Segment::plain(tf("status.update", &[&v])).on_click(Cmd::CheckUpdates));
    }
    if ui.available_width() >= 760.0
        && let Some(g) = &app.engine.git
    {
        right.push(Segment::plain(format!(
            "git {}",
            crate::app::git_version_label(g)
        )));
    }
    if app.engine.read_only() {
        right.push(
            Segment::plain(t("status.read_only"))
                .tooltip(t("status.read_only_tip"))
                .warning()
                .on_click(Cmd::OpenSettingsTab(1)),
        );
    }
    let mut cmds = Vec::new();
    ui.horizontal_centered(|ui| {
        for (i, item) in left.into_iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            item.show(ui, &mut cmds);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (i, item) in right.into_iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                item.show(ui, &mut cmds);
            }
        });
    });
    cmds
}
