//! Git Herder desktop application: workbench, engine bridge and UI.
pub mod ai;
pub mod app;
pub mod diagnostics;
pub mod engine;
pub mod forge;
pub mod i18n;
pub mod instance;
pub mod ops;
pub mod plugins;
pub mod state;
pub mod ui;
pub mod update;
pub mod watcher;
pub mod workspace;

/// Source repository (release tags are read from here by the opt-in update check).
pub const REPOSITORY_URL: &str = env!("CARGO_PKG_REPOSITORY");

/// Reduced-detail colour mark for the title bar (drawn at ~20 px).
pub const LOGO_SVG: &[u8] = include_bytes!("../../../packaging/icons/git-herder-small.svg");
/// Full-colour application icon (window / taskbar).
pub const ICON_PNG: &[u8] = include_bytes!("../../../packaging/icons/png/git-herder-256.png");

pub use app::{App, Cmd, NativeApp, Options};
