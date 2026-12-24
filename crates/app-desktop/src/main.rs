//! `git-herder [path]` — opens the workbench, or forwards `path` to the running instance.
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crisol::eframe;
use git_herder::{App, NativeApp, Options, diagnostics, instance, update};

fn usage() -> ! {
    println!(
        "Git Herder {}\n\nUsage: git-herder [--smoke-test] [PATH]\n\n  PATH          repository to add / focus\n  --smoke-test  open the window, render {SMOKE_FRAMES} frames with a throwaway config, then exit\n",
        env!("CARGO_PKG_VERSION")
    );
    std::process::exit(0)
}

/// Frames the `--smoke-test` run must render before it closes the window.
const SMOKE_FRAMES: u32 = 60;

/// Release smoke test: drives the real window and renderer, then closes it. With
/// `GIT_HERDER_SMOKE_SHOT=<file.png>` it also saves a screenshot of the native window.
struct Smoke {
    app: App,
    frames: u32,
    shot: Option<PathBuf>,
    /// Set by the screenshot callback once the PNG is written (or failed).
    shot_done: Arc<AtomicBool>,
    shot_ok: Arc<AtomicBool>,
    shot_requested: bool,
    /// A repository was given: Git must load its history and status (a functional
    /// check of the installed app with the system's Git, not just a window).
    needs_repo: bool,
}

impl Smoke {
    /// Commits of the opened repository, once its history and status are loaded.
    fn repo_loaded(&self) -> Option<usize> {
        self.app
            .views
            .values()
            .find(|v| !v.commits.is_empty() && v.status.is_some())
            .map(|v| v.commits.len())
    }
}

impl eframe::App for Smoke {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
        self.frames += 1;
        let ready = self.frames >= SMOKE_FRAMES && (!self.needs_repo || self.repo_loaded().is_some());
        if ready
            && !self.shot_requested
            && let Some(path) = self.shot.clone()
        {
            self.shot_requested = true;
            let (done, ok) = (self.shot_done.clone(), self.shot_ok.clone());
            let cb = egui::ScreenshotCallback::new(move |img: Arc<egui::ColorImage>| {
                let [w, h] = img.size;
                let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                let saved = image::RgbaImage::from_raw(w as u32, h as u32, rgba)
                    .map(|i| i.save(&path).is_ok())
                    .unwrap_or(false);
                ok.store(saved, Ordering::SeqCst);
                done.store(true, Ordering::SeqCst);
            });
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(cb));
        }
        let finished = match self.shot {
            None => ready,
            Some(_) => ready && self.shot_done.load(Ordering::SeqCst),
        } || self.frames >= SMOKE_FRAMES * 20; // give up: reported as a failure on exit
        if finished {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
    }
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.app.clear_color(visuals)
    }
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.app.on_exit(gl);
        println!("smoke-test: rendered {} frames", self.frames);
        if self.needs_repo {
            match self.repo_loaded() {
                Some(n) => println!("smoke-test: repository loaded ({n} commits)"),
                None => {
                    eprintln!("smoke-test: repository FAILED to load");
                    std::process::exit(3);
                }
            }
        }
        if let Some(path) = &self.shot {
            if self.shot_ok.load(Ordering::SeqCst) {
                println!("smoke-test: screenshot {}", path.display());
            } else {
                eprintln!("smoke-test: screenshot FAILED ({})", path.display());
                std::process::exit(2);
            }
        }
    }
}

fn main() -> eframe::Result {
    let mut open: Option<PathBuf> = None;
    let mut smoke = false;
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("-h" | "--help") => usage(),
            Some("-V" | "--version") => {
                println!("git-herder {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--smoke-test") => smoke = true,
            Some(instance::RESTARTED) => instance::wait_until_free(),
            _ => open = Some(std::fs::canonicalize(&arg).unwrap_or_else(|_| PathBuf::from(&arg))),
        }
    }
    if smoke {
        return smoke_test(open);
    }
    // Single instance: hand the request to the running window and exit.
    if instance::forward(open.as_ref()) {
        return Ok(());
    }
    let config_dir = repo_store::config_dir();
    let _ = std::fs::create_dir_all(&config_dir);
    let _log_guard = diagnostics::init_logging(&config_dir);
    let target = update::Target::current();
    if update::safety::on_start(&config_dir, &target.path) {
        // The last update did not start twice: the previous version is back.
        match update::restart(&update::Next::Restart(target.clone())) {
            Ok(()) => return Ok(()),
            Err(e) => tracing::error!("update: {e}"),
        }
    }
    diagnostics::install_crash_handler(config_dir.clone());
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting");

    let remote_rx = instance::serve();
    let mut options = crisol::native_options_sized("Git Herder", [1400.0, 900.0], [640.0, 420.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(git_herder::ICON_PNG) {
        options.viewport = options.viewport.with_icon(icon).with_app_id("git-herder");
    }
    let result = eframe::run_native(
        "Git Herder",
        options,
        Box::new(move |cc| {
            // Undecorated window without black bands on Windows (no-op elsewhere).
            crisol::start_window_frame(cc);
            let opts = Options {
                config_dir,
                open,
                remote_rx,
                ephemeral: false,
            };
            Ok(Box::new(NativeApp::new(App::new(&cc.egui_ctx, opts))))
        }),
    );
    if let Some(next) = update::ui::take_next()
        && let Err(e) = update::restart(&next)
    {
        tracing::error!("update: {e}");
    }
    result
}

/// `--smoke-test`: real window + renderer, in-memory store, no single-instance socket.
fn smoke_test(open: Option<PathBuf>) -> eframe::Result {
    let needs_repo = open.is_some();
    let config_dir = std::env::temp_dir().join(format!("git-herder-smoke-{}", std::process::id()));
    let options = crisol::native_options_sized("Git Herder", [1400.0, 900.0], [640.0, 420.0]);
    let result = eframe::run_native(
        "Git Herder",
        options,
        Box::new(move |cc| {
            // Undecorated window without black bands on Windows (no-op elsewhere).
            crisol::start_window_frame(cc);
            let opts = Options {
                config_dir,
                open,
                remote_rx: None,
                ephemeral: true,
            };
            Ok(Box::new(Smoke {
                app: App::new(&cc.egui_ctx, opts),
                frames: 0,
                shot: std::env::var_os("GIT_HERDER_SMOKE_SHOT").map(PathBuf::from),
                shot_done: Arc::default(),
                shot_ok: Arc::default(),
                shot_requested: false,
                needs_repo,
            }))
        }),
    );
    if let Err(e) = &result {
        eprintln!("smoke-test: failed: {e}");
    }
    result
}
