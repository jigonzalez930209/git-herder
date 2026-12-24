//! The update window, and the check made at the start.
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crisol::egui::{self, RichText};

use super::{Asset, Kind, Manifest, Next, Progress, Target, Waker, safety, spawn};
use crate::app::{App, Cmd};
use crate::i18n::{t, tf};

type Job<T> = Receiver<Result<T, String>>;

#[derive(Default)]
pub enum State {
    #[default]
    Idle,
    Checking(Job<Option<Manifest>>),
    UpToDate,
    /// `None`: no package of that release fits this computer.
    Available(String, Option<Asset>),
    Downloading(String, Asset, Arc<Progress>, Job<PathBuf>),
    Ready(String, Asset, PathBuf),
    Installing(String, Job<Next>),
    Installed(String, Next),
    Failed(String),
}

#[derive(Default)]
pub struct Updates {
    pub state: State,
    /// Whether the window is shown; the work goes on without it.
    pub open: bool,
    /// Started by itself: failures are only logged, and the window waits for a result.
    quiet: bool,
    /// What starts when the application closes.
    pub next: Option<Next>,
    /// Off in tests and in the smoke test: nothing touches the network on its own.
    live: bool,
    confirmed: bool,
}

/// Left by the application as it closes, for `main` to start.
static NEXT: Mutex<Option<Next>> = Mutex::new(None);

/// What has to start now that the window has closed.
pub fn take_next() -> Option<Next> {
    NEXT.lock().ok()?.take()
}

impl Updates {
    pub fn new(live: bool) -> Self {
        Self {
            live,
            ..Self::default()
        }
    }

    /// The newer version that was found, if any.
    pub fn version(&self) -> Option<&str> {
        match &self.state {
            State::Available(v, _)
            | State::Downloading(v, ..)
            | State::Ready(v, ..)
            | State::Installing(v, _)
            | State::Installed(v, _) => Some(v),
            _ => None,
        }
    }
}

fn manifest_url() -> String {
    std::env::var("GIT_HERDER_UPDATE_MANIFEST")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| super::DEFAULT_MANIFEST_URL.to_owned())
}

fn cache() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(repo_store::config_dir)
        .join("git-herder")
        .join("updates")
}

fn waker(ctx: &egui::Context) -> Waker {
    let ctx = ctx.clone();
    Arc::new(move || ctx.request_repaint())
}

impl App {
    /// *Help → Check for updates*: shows what is going on, or checks now.
    pub(crate) fn check_updates(&mut self, ctx: &egui::Context) {
        self.updates.open = true;
        self.updates.quiet = false;
        if matches!(
            self.updates.state,
            State::Idle | State::UpToDate | State::Failed(_) | State::Available(..)
        ) {
            self.start_check(ctx);
        }
    }

    fn start_check(&mut self, ctx: &egui::Context) {
        let rx = spawn(waker(ctx), || {
            super::check(&manifest_url(), env!("CARGO_PKG_VERSION"))
        });
        self.updates.state = State::Checking(rx);
    }

    /// At the start, if the settings allow it. Never in development builds: an update
    /// would replace what was just compiled.
    pub(crate) fn auto_update(&mut self, ctx: &egui::Context) {
        if self.updates.live && self.store.data.settings.updates.enabled && !cfg!(debug_assertions) {
            self.updates.quiet = true;
            self.start_check(ctx);
        }
    }

    fn start_download(&mut self, ctx: &egui::Context, version: String, asset: Asset) {
        let progress = Arc::new(Progress::default());
        let (shared, wanted, wake) = (progress.clone(), asset.clone(), waker(ctx));
        let rx = spawn(waker(ctx), move || {
            super::download(&manifest_url(), &wanted, &cache(), &shared, &wake)
        });
        self.updates.state = State::Downloading(version, asset, progress, rx);
    }

    fn start_install(&mut self, ctx: &egui::Context, version: String, asset: Asset, package: PathBuf) {
        let config = self.config_dir.clone();
        let rx = spawn(waker(ctx), move || {
            let target = Target::current();
            let next = super::install(&package, &asset, target, &safety::probe)?;
            // Only what can be undone: a system package keeps no previous version.
            if matches!(next, Next::Restart(_)) && safety::backup_of(&target.path).exists() {
                safety::note_installed(&config);
            }
            Ok(next)
        });
        self.updates.state = State::Installing(version, rx);
    }

    /// Every frame: takes the results of the workers.
    pub(crate) fn poll_updates(&mut self, ctx: &egui::Context) {
        if self.updates.live && !self.updates.confirmed && self.uptime() > Duration::from_secs(5) {
            self.updates.confirmed = true;
            safety::started_well(&self.config_dir);
        }
        let quiet = self.updates.quiet;
        match std::mem::take(&mut self.updates.state) {
            State::Checking(rx) => match rx.try_recv() {
                Err(TryRecvError::Empty) => self.updates.state = State::Checking(rx),
                Ok(Ok(Some(m))) => {
                    let asset = super::select_asset(&m, Target::current());
                    match asset {
                        Some(a) if quiet && self.store.data.settings.updates.auto => {
                            self.start_download(ctx, m.version, a);
                        }
                        Some(a) => {
                            self.updates.state = match super::cached(&cache(), &a) {
                                Some(path) => State::Ready(m.version, a, path),
                                None => State::Available(m.version, Some(a)),
                            }
                        }
                        None => self.updates.state = State::Available(m.version, None),
                    }
                }
                Ok(Ok(None)) => self.updates.state = State::UpToDate,
                Ok(Err(e)) => self.update_failed(e),
                Err(TryRecvError::Disconnected) => {}
            },
            State::Downloading(version, asset, progress, rx) => match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    self.updates.state = State::Downloading(version, asset, progress, rx);
                }
                Ok(Ok(path)) => {
                    self.updates.state = State::Ready(version, asset, path);
                    self.updates.open = true;
                }
                Ok(Err(_)) if progress.cancelled.load(Ordering::Relaxed) => {
                    self.updates.state = State::Available(version, Some(asset));
                }
                Ok(Err(e)) => self.update_failed(e),
                Err(TryRecvError::Disconnected) => {}
            },
            State::Installing(version, rx) => match rx.try_recv() {
                Err(TryRecvError::Empty) => self.updates.state = State::Installing(version, rx),
                Ok(Ok(next)) => {
                    self.updates.state = State::Installed(version, next);
                    self.updates.open = true;
                }
                Ok(Err(e)) => self.update_failed(e),
                Err(TryRecvError::Disconnected) => {}
            },
            other => self.updates.state = other,
        }
    }

    fn update_failed(&mut self, error: String) {
        tracing::info!("update: {error}");
        if !self.updates.quiet {
            self.updates.state = State::Failed(error);
            self.updates.open = true;
        }
    }

    /// The application closes: an update that was asked for starts now.
    pub(crate) fn leave_update(&mut self) {
        // Closing well means this version works, unless it is a newer one that starts next.
        if self.updates.live && !matches!(self.updates.state, State::Installed(..)) {
            safety::started_well(&self.config_dir);
        }
        if let (Some(next), Ok(mut slot)) = (self.updates.next.take(), NEXT.lock()) {
            *slot = Some(next);
        }
    }
}

enum Action {
    Check,
    Download,
    Cancel,
    Install,
    Finish,
    Notes,
}

/// The window. Drawn from [`crate::ui::dialogs::overlays`].
pub(crate) fn window(app: &mut App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    if !app.updates.open {
        return;
    }
    let mut open = true;
    let mut action = None;
    crate::ui::dialogs::centered(ctx, t("update.title").to_owned())
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(crate::ui::muted(
                ui,
                tf("update.current", &[&crate::app::app_version_label()]),
            ));
            ui.add_space(4.0);
            action = body(ui, &app.updates.state);
        });
    app.updates.open = open;
    match action {
        Some(Action::Check) => app.check_updates(ctx),
        Some(Action::Notes) => {
            if let Some(v) = app.updates.version() {
                let url = format!(
                    "{}/releases/tag/v{}",
                    crate::REPOSITORY_URL,
                    v.trim_start_matches('v')
                );
                if let Err(e) = ::open::that_detached(url) {
                    app.toast_err(e.to_string());
                }
            }
        }
        Some(Action::Download) => {
            app.updates.quiet = false;
            if let State::Available(version, Some(asset)) = std::mem::take(&mut app.updates.state) {
                app.start_download(ctx, version, asset);
            }
        }
        Some(Action::Cancel) => {
            if let State::Downloading(_, _, progress, _) = &app.updates.state {
                progress.cancelled.store(true, Ordering::Relaxed);
            }
        }
        Some(Action::Install) => {
            app.updates.quiet = false;
            if let State::Ready(version, asset, path) = std::mem::take(&mut app.updates.state) {
                app.start_install(ctx, version, asset, path);
            }
        }
        Some(Action::Finish) => {
            if let State::Installed(_, next) = &app.updates.state {
                app.updates.next = Some(next.clone());
                cmds.push(Cmd::Quit);
            }
        }
        None => {}
    }
}

fn body(ui: &mut egui::Ui, state: &State) -> Option<Action> {
    let mut action = None;
    let waiting = |ui: &mut egui::Ui, text: &str| {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(text);
        });
    };
    let heading = |ui: &mut egui::Ui, version: &str| {
        ui.label(RichText::new(tf("update.found", &[&version])).strong());
    };
    // The main button first, then what is new.
    let mut buttons = |ui: &mut egui::Ui, label: &str, main: Action| {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if crisol::primary_button(ui, label, false).clicked() {
                action = Some(main);
            }
            if ui.button(t("update.notes")).clicked() {
                action = Some(Action::Notes);
            }
        });
    };
    match state {
        State::Idle | State::Checking(_) => waiting(ui, t("update.checking")),
        State::UpToDate => {
            ui.label(t("update.up_to_date"));
        }
        State::Available(version, None) => {
            heading(ui, version);
            ui.label(t("update.no_package"));
            ui.add_space(8.0);
            if ui.button(t("update.notes")).clicked() {
                action = Some(Action::Notes);
            }
        }
        State::Available(version, Some(asset)) => {
            heading(ui, version);
            let size = asset.size as f64 / 1_000_000.0;
            ui.label(crate::ui::muted(ui, format!("{} · {size:.1} MB", asset.name)));
            buttons(ui, t("update.download"), Action::Download);
        }
        State::Downloading(version, _, progress, _) => {
            heading(ui, version);
            let (done, total) = progress.get();
            let mb = |n: u64| format!("{:.1} MB", n as f64 / 1_000_000.0);
            let bar = egui::ProgressBar::new(done as f32 / total.max(1) as f32);
            ui.add(bar.text(tf("update.downloading", &[&mb(done), &mb(total)])));
            ui.add_space(8.0);
            if ui.button(t("common.cancel")).clicked() {
                action = Some(Action::Cancel);
            }
        }
        State::Ready(version, ..) => {
            heading(ui, version);
            ui.label(t("update.ready"));
            buttons(ui, t("update.install"), Action::Install);
        }
        State::Installing(version, _) => {
            heading(ui, version);
            waiting(ui, t("update.installing"));
        }
        State::Installed(version, next) => {
            heading(ui, version);
            let (text, button) = match next {
                Next::Restart(_) => ("update.installed", "update.restart"),
                Next::Installer(_) => ("update.installer", "update.open_installer"),
            };
            ui.label(t(text));
            buttons(ui, t(button), Action::Finish);
        }
        State::Failed(error) => {
            ui.colored_label(ui.visuals().error_fg_color, error);
            ui.add_space(8.0);
            if ui.button(t("update.retry")).clicked() {
                action = Some(Action::Check);
            }
        }
    }
    action
}

/// *Settings → Privacy*: the way back to the version this one replaced.
pub(crate) fn rollback_button(ui: &mut egui::Ui) -> Option<Result<(), String>> {
    let target = Target::current();
    if target.kind == Kind::Unknown || !has_backup(&target.path) {
        return None;
    }
    ui.button(t("update.rollback"))
        .on_hover_text(t("update.rollback_hint"))
        .clicked()
        .then(|| safety::rollback(&target.path))
}

fn has_backup(path: &Path) -> bool {
    !path.as_os_str().is_empty() && safety::backup_of(path).exists()
}
