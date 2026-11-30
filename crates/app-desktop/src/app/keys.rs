//! Command ids, default shortcuts and the keymap.
use super::*;

/// Command ids for keybinding overrides and the palette.
pub fn command_by_id(id: &str) -> Option<Cmd> {
    Some(match id {
        "palette" => Cmd::OpenPalette,
        "quick-open" => Cmd::QuickOpen,
        "sidebar" => Cmd::ToggleSidebar,
        "console" => Cmd::ToggleConsole,
        "settings" => Cmd::OpenSettings,
        "shortcuts" => Cmd::ShowShortcuts,
        "add-repo" => Cmd::AddRepository,
        "clone" => Cmd::CloneDialog,
        "next-tab" => Cmd::NextTab,
        "prev-tab" => Cmd::PrevTab,
        "close-tab" => Cmd::CloseActiveTab,
        "dashboard" => Cmd::OpenDashboard,
        "fetch-all" => Cmd::FetchAll,
        "pull-all" => Cmd::PullAllFf,
        "refresh-all" => Cmd::RefreshAll,
        "zoom-in" => Cmd::ZoomIn,
        "zoom-out" => Cmd::ZoomOut,
        "zoom-reset" => Cmd::ZoomReset,
        "jump-head" => Cmd::JumpToHead,
        "search" => Cmd::FocusSearch,
        "high-contrast" => Cmd::ToggleHighContrast,
        "quit" => Cmd::Quit,
        _ => return None,
    })
}

/// Default shortcuts (id, chord) - also listed in the shortcuts reference.
pub const DEFAULT_SHORTCUTS: &[(&str, &str)] = &[
    ("palette", "Ctrl+Shift+P"),
    ("quick-open", "Ctrl+P"),
    ("sidebar", "Ctrl+B"),
    ("console", "Ctrl+J"),
    ("settings", "Ctrl+,"),
    ("shortcuts", "Ctrl+K"),
    ("add-repo", "Ctrl+O"),
    ("clone", "Ctrl+Shift+O"),
    ("next-tab", "Ctrl+Tab"),
    ("prev-tab", "Ctrl+Shift+Tab"),
    ("close-tab", "Ctrl+W"),
    ("dashboard", "Ctrl+Shift+D"),
    ("fetch-all", "Ctrl+Shift+F"),
    ("refresh-all", "F5"),
    ("zoom-in", "Ctrl+="),
    ("zoom-out", "Ctrl+-"),
    ("zoom-reset", "Ctrl+0"),
    ("jump-head", "Ctrl+Shift+H"),
    ("search", "Ctrl+F"),
    ("high-contrast", "Ctrl+Shift+C"),
    ("quit", "Ctrl+Q"),
];

pub fn default_keymap() -> Keymap<Cmd> {
    let mut k = Keymap::new();
    for (id, chord) in DEFAULT_SHORTCUTS {
        if let (Some((m, key)), Some(c)) = (ui::dialogs::parse_chord(chord), command_by_id(id)) {
            k.insert(m, key, c);
        }
    }
    // Alternative zoom key (Ctrl+Plus on keypads).
    k.insert(Modifiers::COMMAND, Key::Plus, Cmd::ZoomIn);
    k
}
