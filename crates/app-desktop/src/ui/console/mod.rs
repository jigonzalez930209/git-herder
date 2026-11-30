//! Bottom panel: per-project PTY terminals (lazy, switch with the active tab), the
//! live "Git Output" monitor fed by the scheduler's command log, and the
//! "Operations / Undo" journal.
mod term_view;
use std::collections::HashMap;
use std::path::Path;
#[allow(unused_imports)]
pub use term_view::*;

use crisol::egui::{self, Color32, FontId, Key, RichText, Ui, text::LayoutJob};
use git_scheduler::Priority;
use repo_store::ProjectId;
use term_pty::{Color as TColor, Terminal, TerminalConfig};

use crate::app::{App, BottomTab, Cmd, DASHBOARD};
use crate::i18n::{t, tf};

/// Terminals of one project (several, optionally split side by side).
#[derive(Default)]
struct ProjectTerms {
    terms: Vec<Terminal>,
    current: usize,
    split: bool,
    scroll: usize,
}

#[derive(Default)]
pub struct ConsoleState {
    projects: HashMap<ProjectId, ProjectTerms>,
    active: Option<ProjectId>,
    search: String,
}

fn spawn(path: &Path, shell: Option<&str>, scrollback: usize) -> Result<Terminal, String> {
    let mut cfg = TerminalConfig::shell(path);
    if let Some(s) = shell.filter(|s| !s.trim().is_empty()) {
        cfg.program = s.to_owned();
    }
    cfg.scrollback = scrollback;
    Terminal::spawn(cfg).map_err(|e| e.to_string())
}

impl ConsoleState {
    /// The active tab changed: the panel follows it (terminals start lazily).
    pub fn on_activate(&mut self, id: ProjectId) {
        self.active = Some(id);
    }

    pub fn close_project(&mut self, id: ProjectId) {
        if let Some(p) = self.projects.remove(&id) {
            for term in p.terms {
                term.kill();
            }
        }
        if self.active == Some(id) {
            self.active = None;
        }
    }

    fn ensure(
        &mut self,
        id: ProjectId,
        path: &Path,
        shell: Option<&str>,
        scrollback: usize,
    ) -> Result<(), String> {
        let p = self.projects.entry(id).or_default();
        if p.terms.is_empty() {
            p.terms.push(spawn(path, shell, scrollback)?);
            p.current = 0;
        }
        Ok(())
    }

    /// Type `command` + Enter into the project's current terminal (spawning it if needed).
    pub fn run_command(
        &mut self,
        id: ProjectId,
        path: &Path,
        shell: Option<&str>,
        scrollback: usize,
        command: &str,
    ) -> Result<(), String> {
        self.ensure(id, path, shell, scrollback)?;
        self.active = Some(id);
        let p = self.projects.get_mut(&id).expect("ensured");
        if !p.terms[p.current].is_alive() {
            p.terms[p.current] = spawn(path, shell, scrollback)?;
        }
        p.terms[p.current]
            .write(format!("{command}\r").as_bytes())
            .map_err(|e| e.to_string())
    }

    pub fn new_terminal(
        &mut self,
        id: ProjectId,
        path: &Path,
        shell: Option<&str>,
        scrollback: usize,
    ) -> Result<(), String> {
        let term = spawn(path, shell, scrollback)?;
        let p = self.projects.entry(id).or_default();
        p.terms.push(term);
        p.current = p.terms.len() - 1;
        self.active = Some(id);
        Ok(())
    }

    pub fn split(
        &mut self,
        id: ProjectId,
        path: &Path,
        shell: Option<&str>,
        scrollback: usize,
    ) -> Result<(), String> {
        self.ensure(id, path, shell, scrollback)?;
        let p = self.projects.get_mut(&id).expect("ensured");
        if p.terms.len() < 2 {
            p.terms.push(spawn(path, shell, scrollback)?);
        }
        p.split = !p.split;
        Ok(())
    }

    pub fn restart(
        &mut self,
        id: ProjectId,
        path: &Path,
        shell: Option<&str>,
        scrollback: usize,
    ) -> Result<(), String> {
        let term = spawn(path, shell, scrollback)?;
        let p = self.projects.entry(id).or_default();
        if p.terms.is_empty() {
            p.terms.push(term);
        } else {
            p.terms[p.current].kill();
            p.terms[p.current] = term;
        }
        Ok(())
    }

    /// Something is producing output right now (keep repainting).
    pub fn is_active(&self) -> bool {
        self.active
            .and_then(|id| self.projects.get(&id))
            .is_some_and(|p| p.terms.iter().any(|t| t.is_alive()))
    }

    /// Any terminal still running a process (close guard).
    pub fn has_running_processes(&self) -> bool {
        self.projects
            .values()
            .flat_map(|p| &p.terms)
            .any(|t| t.is_alive())
    }

    pub fn shutdown(&mut self) {
        for (_, p) in self.projects.drain() {
            for term in p.terms {
                term.kill();
            }
        }
    }
}

/// Filters of the Git Output monitor.
#[derive(Default)]
pub struct OutputFilter {
    pub text: String,
    pub failures_only: bool,
    pub active_repo_only: bool,
}

fn terminal_tab(app: &mut App, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    let Some(id) = app.active().filter(|i| *i != DASHBOARD) else {
        ui.centered_and_justified(|ui| ui.label(crate::ui::muted(ui, t("console.no_project"))));
        return;
    };
    let Some(project) = app.store.project(id) else {
        return;
    };
    let (name, color, path) = (project.name.clone(), project.color, project.path.clone());
    let shell = app.store.data.settings.shell.clone();
    let scrollback = app.store.data.settings.scrollback_lines;
    let c = &mut app.console;
    c.active = Some(id);
    if let Err(e) = c.ensure(id, &path, shell.as_deref(), scrollback) {
        ui.colored_label(ui.visuals().error_fg_color, tf("console.spawn_failed", &[&e]));
        return;
    }
    let p = c.projects.get_mut(&id).expect("ensured");
    ui.horizontal(|ui| {
        crate::ui::pill(ui, &name, crate::ui::rgb(color)).on_hover_text(path.display().to_string());
        for i in 0..p.terms.len() {
            let alive = p.terms[i].is_alive();
            let label = format!(
                "{} {}{}",
                t("console.shell"),
                i + 1,
                if alive { "" } else { " ✖" }
            );
            if ui.selectable_label(p.current == i, label).clicked() {
                p.current = i;
            }
        }
        if crate::ui::style::icon_button(ui, "plus", t("console.new")) {
            cmds.push(Cmd::NewTerminal(id));
        }
        if crate::ui::style::icon_button(ui, "columns-2", t("console.split")) {
            cmds.push(Cmd::SplitTerminal(id));
        }
        if crate::ui::style::icon_button(ui, "refresh-cw", t("console.restart")) {
            cmds.push(Cmd::RestartTerminal(id));
        }
        ui.add(
            egui::TextEdit::singleline(&mut c.search)
                .hint_text(t("console.search"))
                .desired_width(140.0),
        );
    });
    let search = c.search.clone();
    let cur = p.current.min(p.terms.len() - 1);
    if p.split && p.terms.len() > 1 {
        let other = if cur == 0 { 1 } else { 0 };
        let rect = ui.available_rect_before_wrap();
        let half = rect.width() / 2.0;
        let left = egui::Rect::from_min_size(rect.min, egui::vec2(half - 2.0, rect.height()));
        let right = egui::Rect::from_min_max(rect.min + egui::vec2(half + 2.0, 0.0), rect.max);
        let mut s2 = 0;
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            draw_terminal(ui, &p.terms[cur], &mut p.scroll, &search, (id, cur))
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
            draw_terminal(ui, &p.terms[other], &mut s2, &search, (id, other))
        });
        ui.allocate_rect(rect, egui::Sense::hover());
    } else {
        draw_terminal(ui, &p.terms[cur], &mut p.scroll, &search, (id, cur));
    }
}

fn output_tab(app: &mut App, ui: &mut Ui) {
    let active_path = app
        .active()
        .and_then(|id| app.store.project(id))
        .map(|p| p.path.clone());
    let f = &mut app.output_filter;
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut f.text)
                .hint_text(t("output.filter"))
                .desired_width(200.0),
        );
        ui.checkbox(&mut f.failures_only, t("output.failures_only"));
        ui.checkbox(&mut f.active_repo_only, t("output.active_only"));
        if ui.button(t("output.clear")).clicked() {
            app.engine.log.clear();
        }
        ui.label(crate::ui::muted(
            ui,
            tf(
                "output.totals",
                &[&app.engine.log.total(), &app.engine.log.failures()],
            ),
        ));
    });
    let q = f.text.to_lowercase();
    let entries: Vec<_> = app
        .engine
        .log
        .entries()
        .into_iter()
        .rev()
        .filter(|e| !f.failures_only || e.record.exit_code.is_some_and(|c| c != 0))
        .filter(|e| !f.active_repo_only || active_path.as_ref().is_some_and(|p| e.record.cwd.starts_with(p)))
        .filter(|e| q.is_empty() || e.record.command_line.to_lowercase().contains(&q))
        .collect();
    let row_h = 18.0;
    egui::ScrollArea::vertical()
        .id_salt("git-output")
        .auto_shrink(false)
        .show_rows(ui, row_h, entries.len(), |ui, range| {
            for e in &entries[range] {
                let r = &e.record;
                let ok = r.exit_code.is_none_or(|c| c == 0);
                ui.horizontal(|ui| {
                    let status = if e.running {
                        RichText::new("…")
                    } else if ok {
                        RichText::new("✔").color(Color32::from_rgb(80, 180, 100))
                    } else {
                        RichText::new(format!("✖ {}", r.exit_code.unwrap_or(-1)))
                            .color(ui.visuals().error_fg_color)
                    };
                    ui.label(status);
                    if let Some(p) = e.priority {
                        ui.label(crate::ui::muted(ui, p.label()));
                    }
                    let dur = r
                        .duration
                        .map(|d| format!("{} ms", d.as_millis()))
                        .unwrap_or_default();
                    ui.label(crate::ui::muted(ui, dur));
                    let repo = r
                        .cwd
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    ui.label(RichText::new(repo).strong());
                    let resp = ui.add(
                        egui::Label::new(RichText::new(&r.command_line).monospace())
                            .truncate()
                            .sense(egui::Sense::click()),
                    );
                    let resp = if r.summary.is_empty() {
                        resp
                    } else {
                        resp.on_hover_text(&r.summary)
                    };
                    resp.context_menu(|ui| {
                        if ui.button(t("output.copy_command")).clicked() {
                            ui.ctx().copy_text(r.command_line.clone());
                            ui.close();
                        }
                    });
                });
            }
        });
    let _ = Priority::P0;
}

fn operations_tab(app: &mut App, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    let Some(id) = app.active().filter(|i| *i != DASHBOARD) else {
        ui.label(crate::ui::muted(ui, t("console.no_project")));
        return;
    };
    let Some(path) = app.store.project(id).map(|p| p.path.clone()) else {
        return;
    };
    let journal = app.engine.journal.lock();
    let entries: Vec<_> = journal.for_repo(&path).cloned().collect();
    drop(journal);
    if entries.is_empty() {
        ui.label(crate::ui::muted(ui, t("ops.empty")));
        return;
    }
    let now = crate::app::now_secs();
    egui::ScrollArea::vertical()
        .id_salt("ops")
        .auto_shrink(false)
        .show(ui, |ui| {
            egui::Grid::new("ops-grid")
                .striped(true)
                .num_columns(4)
                .show(ui, |ui| {
                    for e in entries.iter().rev() {
                        ui.label(crate::ui::relative_time(e.time as i64, now));
                        let mut text = RichText::new(&e.label);
                        if !e.succeeded {
                            text = text.color(ui.visuals().error_fg_color);
                        }
                        if e.undone {
                            text = text.strikethrough();
                        }
                        ui.label(text)
                            .on_hover_text(e.message.clone().unwrap_or_default());
                        ui.label(crate::ui::muted(ui, e.kind.label()));
                        if e.undoable() && e.succeeded {
                            if ui.button(t("ops.undo")).clicked() {
                                cmds.push(Cmd::Git(id, crate::ops::GitOp::Undo(e.id)));
                            }
                        } else {
                            ui.label("");
                        }
                        ui.end_row();
                    }
                });
        });
}

/// The whole bottom panel.
pub fn show(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    crate::ui::style::panel(ui, |ui| show_inner(app, ui))
}

fn show_inner(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    ui.horizontal(|ui| {
        for (tab, key) in [
            (BottomTab::Terminal, "console.terminal"),
            (BottomTab::Output, "console.output"),
            (BottomTab::Operations, "console.operations"),
        ] {
            if ui.selectable_label(app.bottom_tab == tab, t(key)).clicked() {
                app.bottom_tab = tab;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::ui::style::icon_button(ui, "x", t("console.hide")) {
                cmds.push(Cmd::ToggleConsole);
            }
        });
    });
    ui.separator();
    match app.bottom_tab {
        BottomTab::Terminal => terminal_tab(app, ui, &mut cmds),
        BottomTab::Output => output_tab(app, ui),
        BottomTab::Operations => operations_tab(app, ui, &mut cmds),
    }
    cmds
}
