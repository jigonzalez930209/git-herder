//! Git Herder desktop application: workbench, engine bridge and UI.
pub mod app;
pub mod diagnostics;
pub mod engine;
pub mod i18n;
pub mod instance;
pub mod ops;
pub mod state;
pub mod ui;
pub mod update;
pub mod watcher;

/// Source repository (release tags are read from here by the opt-in update check).
pub const REPOSITORY_URL: &str = env!("CARGO_PKG_REPOSITORY");

pub use app::{App, Cmd, Options};
