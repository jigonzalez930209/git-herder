//! `git-herder [path]` — opens the workbench, or forwards `path` to the running instance.
use std::path::PathBuf;

use crisol::eframe;
use git_herder::{App, Options, diagnostics, instance};

fn usage() -> ! {
    println!(
        "Git Herder {}\n\nUsage: git-herder [--smoke-test] [PATH]\n\n  PATH          repository to add / focus\n  --smoke-test  open the window, render {SMOKE_FRAMES} frames with a throwaway config, then exit\n",
        env!("CARGO_PKG_VERSION")
    );
    std::process::exit(0)
}

/// Frames the `--smoke-test` run must render before it closes the window.
const SMOKE_FRAMES: u32 = 60;

/// Release smoke test: drives the real window and renderer, then closes it.
struct Smoke {
    app: App,
    frames: u32,
}

impl eframe::App for Smoke {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
        self.frames += 1;
        if self.frames >= SMOKE_FRAMES {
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
    diagnostics::install_crash_handler(config_dir.clone());
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting");

    let remote_rx = instance::serve();
    let mut options = crisol::native_options_sized("Git Herder", [1400.0, 900.0], [640.0, 420.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(git_herder::ICON_PNG) {
        options.viewport = options.viewport.with_icon(icon).with_app_id("git-herder");
    }
    eframe::run_native(
        "Git Herder",
        options,
        Box::new(move |cc| {
            let opts = Options {
                config_dir,
                open,
                remote_rx,
                ephemeral: false,
            };
            Ok(Box::new(App::new(&cc.egui_ctx, opts)))
        }),
    )
}

/// `--smoke-test`: real window + renderer, in-memory store, no single-instance socket.
fn smoke_test(open: Option<PathBuf>) -> eframe::Result {
    let config_dir = std::env::temp_dir().join(format!("git-herder-smoke-{}", std::process::id()));
    let options = crisol::native_options_sized("Git Herder", [1400.0, 900.0], [640.0, 420.0]);
    let result = eframe::run_native(
        "Git Herder",
        options,
        Box::new(move |cc| {
            let opts = Options {
                config_dir,
                open,
                remote_rx: None,
                ephemeral: true,
            };
            Ok(Box::new(Smoke {
                app: App::new(&cc.egui_ctx, opts),
                frames: 0,
            }))
        }),
    );
    if let Err(e) = &result {
        eprintln!("smoke-test: failed: {e}");
    }
    result
}
