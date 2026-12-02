//! Native file dialogs off the UI thread.
//!
//! `rfd`'s blocking dialogs stall the event loop while they are open; on GNOME that makes
//! the compositor flag the window as "not responding" (the Force Quit prompt). Each dialog
//! therefore runs on its own thread and its result comes back through a channel polled
//! every frame.
use std::path::PathBuf;

use crisol::egui;
use crossbeam_channel::{Receiver, Sender, unbounded};
use repo_store::ProjectId;

/// What a picked path is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickFor {
    AddRepository,
    ScanFolder,
    Locate(ProjectId),
    CloneDest,
    ExportDiagnostics,
    ExportSettings,
    ImportSettings,
    /// Save a file as it was at a commit (see `App::pending_save`).
    SaveFileAt,
}

pub struct Picker {
    tx: Sender<(PickFor, PathBuf)>,
    rx: Receiver<(PickFor, PathBuf)>,
    /// A dialog is open; further requests are ignored until it closes.
    open: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Default for Picker {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Self {
            tx,
            rx,
            open: Default::default(),
        }
    }
}

impl Picker {
    /// Opens the dialog for `purpose` on a background thread.
    pub fn request(&self, ctx: &egui::Context, purpose: PickFor) {
        use std::sync::atomic::Ordering;
        if self.open.swap(true, Ordering::SeqCst) {
            return;
        }
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let open = self.open.clone();
        let spawned = std::thread::Builder::new()
            .name("file-dialog".into())
            .spawn(move || {
                if let Some(p) = run(purpose) {
                    let _ = tx.send((purpose, p));
                }
                open.store(false, Ordering::SeqCst);
                ctx.request_repaint();
            });
        if spawned.is_err() {
            self.open.store(false, Ordering::SeqCst);
        }
    }

    pub fn poll(&self) -> Vec<(PickFor, PathBuf)> {
        self.rx.try_iter().collect()
    }
}

fn run(purpose: PickFor) -> Option<PathBuf> {
    use crate::i18n::t;
    let d = rfd::FileDialog::new();
    match purpose {
        PickFor::AddRepository => d.set_title(t("dialog.pick_repo")).pick_folder(),
        PickFor::ScanFolder => d.set_title(t("dialog.pick_root")).pick_folder(),
        PickFor::Locate(_) => d.set_title(t("dialog.locate")).pick_folder(),
        PickFor::CloneDest => d.pick_folder(),
        PickFor::ExportDiagnostics => d.set_file_name("git-herder-diagnostics.txt").save_file(),
        PickFor::ExportSettings => d.set_file_name("git-herder-settings.json").save_file(),
        PickFor::ImportSettings => d.add_filter("JSON", &["json"]).pick_file(),
        PickFor::SaveFileAt => d.save_file(),
    }
}
