//! `git-herder [path]` — opens the workbench, or forwards `path` to the running instance.
use std::path::PathBuf;

use crisol::eframe;
use git_herder::{App, Options, diagnostics, instance};

fn usage() -> ! {
    println!(
        "Git Herder {}\n\nUsage: git-herder [PATH]\n\n  PATH   repository to add / focus\n",
        env!("CARGO_PKG_VERSION")
    );
    std::process::exit(0)
}

fn main() -> eframe::Result {
    let mut open: Option<PathBuf> = None;
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("-h" | "--help") => usage(),
            Some("-V" | "--version") => {
                println!("git-herder {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => open = Some(std::fs::canonicalize(&arg).unwrap_or_else(|_| PathBuf::from(&arg))),
        }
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
