//! Read-only mode (no system Git) in the widgets: what changes a repository is drawn
//! disabled, with the reason as tooltip. `App::handle` refuses those commands too, so a
//! control drawn without these helpers still cannot change anything.
use std::sync::atomic::{AtomicBool, Ordering};

use crisol::egui::{self, IntoAtoms, Response, Ui, Widget};

static READ_ONLY: AtomicBool = AtomicBool::new(false);

/// Set once at startup: Git is not available.
pub fn set(read_only: bool) {
    READ_ONLY.store(read_only, Ordering::Relaxed);
}

pub fn active() -> bool {
    READ_ONLY.load(Ordering::Relaxed)
}

fn reason(r: Response) -> Response {
    r.on_disabled_hover_text(crate::i18n::t("error.needs_git"))
}

/// A button for something that changes a repository.
pub fn git_button<'a>(ui: &mut Ui, atoms: impl IntoAtoms<'a>) -> Response {
    git_widget(ui, egui::Button::new(atoms))
}

/// A small button for something that changes a repository.
pub fn git_small_button<'a>(ui: &mut Ui, atoms: impl IntoAtoms<'a>) -> Response {
    git_widget(ui, crate::ui::style::SmallButton(egui::Button::new(atoms)))
}

/// Any widget that changes a repository.
pub fn git_widget(ui: &mut Ui, w: impl Widget) -> Response {
    if active() {
        reason(ui.add_enabled(false, w))
    } else {
        ui.add(w)
    }
}

/// A group of controls that change a repository (commit box, drop targets…).
pub fn git_scope<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !active() {
        return add(ui);
    }
    let r = ui.add_enabled_ui(false, add);
    reason(r.response);
    r.inner
}

/// A button that sends `cmd`: disabled in read-only mode when the command needs Git.
pub fn cmd_button<'a>(ui: &mut Ui, atoms: impl IntoAtoms<'a>, cmd: &crate::app::Cmd) -> Response {
    if cmd.needs_git() {
        git_button(ui, atoms)
    } else {
        ui.button(atoms)
    }
}
