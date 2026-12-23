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
        "view-1" => Cmd::ActiveView(crate::state::InspectorTab::Changes),
        "view-2" => Cmd::ActiveView(crate::state::InspectorTab::Commit),
        "view-3" => Cmd::ActiveView(crate::state::InspectorTab::Branches),
        "view-4" => Cmd::ActiveView(crate::state::InspectorTab::PullRequests),
        "view-5" => Cmd::ActiveView(crate::state::InspectorTab::Radar),
        "view-6" => Cmd::ActiveView(crate::state::InspectorTab::General),
        "view-7" => Cmd::ActiveView(crate::state::InspectorTab::Tools),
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
    ("view-1", "Ctrl+1"),
    ("view-2", "Ctrl+2"),
    ("view-3", "Ctrl+3"),
    ("view-4", "Ctrl+4"),
    ("view-5", "Ctrl+5"),
    ("view-6", "Ctrl+6"),
    ("view-7", "Ctrl+7"),
    ("quit", "Ctrl+Q"),
];

pub fn default_keymap() -> Keymap<Cmd> {
    keymap_for(&[])
}

/// Default shortcuts with the user's changes: a changed command answers only to its new
/// chord, and the user's chord wins when another command uses it by default.
pub fn keymap_for(overrides: &[(String, String)]) -> Keymap<Cmd> {
    let mut k = Keymap::new();
    let mut changed = Vec::new();
    for (id, chord) in overrides {
        if let (Some((m, key)), Some(c)) = (ui::dialogs::parse_chord(chord), command_by_id(id)) {
            k.insert(m, key, c);
            changed.push(id.as_str());
        }
    }
    for (id, chord) in DEFAULT_SHORTCUTS {
        if !changed.contains(id)
            && let (Some((m, key)), Some(c)) = (ui::dialogs::parse_chord(chord), command_by_id(id))
        {
            k.insert(m, key, c);
        }
    }
    // Alternative zoom key (Ctrl+Plus on keypads).
    k.insert(Modifiers::COMMAND, Key::Plus, Cmd::ZoomIn);
    k
}

/// Where a shortcut applies (a small `when` clause).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// Anywhere, even while typing (needs a Ctrl/Cmd chord).
    Always,
    /// Only when a repository tab (not the dashboard) is active.
    RepoTab,
    /// Only when no text field or terminal has keyboard focus.
    NotTyping,
}

/// Current state the `when` clauses are evaluated against.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyContext {
    pub typing: bool,
    pub repo_tab: bool,
    pub command_modifier: bool,
}

/// The `when` clause of each command id.
pub fn when_for(id: &str) -> When {
    match id {
        "jump-head" | "search" | "close-tab" | "view-1" | "view-2" | "view-3" | "view-4" | "view-5"
        | "view-6" | "view-7" => When::RepoTab,
        "refresh-all" => When::NotTyping,
        _ => When::Always,
    }
}

fn id_of(cmd: &Cmd) -> Option<&'static str> {
    DEFAULT_SHORTCUTS.iter().map(|(id, _)| *id).find(|id| {
        command_by_id(id).is_some_and(|c| std::mem::discriminant(&c) == std::mem::discriminant(cmd))
    })
}

/// Should `cmd`, triggered by a shortcut, run in context `k`?
pub fn allowed(cmd: &Cmd, k: &KeyContext) -> bool {
    // While typing only chords with Ctrl/Cmd reach commands (plain keys belong to the field).
    if k.typing && !k.command_modifier {
        return false;
    }
    match id_of(cmd).map(when_for).unwrap_or(When::Always) {
        When::Always => true,
        When::RepoTab => k.repo_tab,
        When::NotTyping => !k.typing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_shortcut_replaces_the_default() {
        let k = keymap_for(&[("console".into(), "Ctrl+B".into())]);
        assert!(!k.contains(Modifiers::COMMAND, Key::J), "old chord still bound");
        assert!(k.contains(Modifiers::COMMAND, Key::B));
        // An unreadable chord keeps the default.
        let k = keymap_for(&[("console".into(), "Ctrl+".into())]);
        assert!(k.contains(Modifiers::COMMAND, Key::J));
    }

    #[test]
    fn when_clauses() {
        let idle = KeyContext {
            typing: false,
            repo_tab: false,
            command_modifier: true,
        };
        let in_repo = KeyContext {
            repo_tab: true,
            ..idle
        };
        let typing = KeyContext {
            typing: true,
            repo_tab: true,
            command_modifier: true,
        };
        assert!(allowed(&Cmd::OpenPalette, &idle));
        assert!(!allowed(&Cmd::JumpToHead, &idle), "needs a repository tab");
        assert!(allowed(&Cmd::JumpToHead, &in_repo));
        assert!(
            !allowed(&Cmd::RefreshAll, &typing),
            "F5 must not fire while typing"
        );
        assert!(
            allowed(&Cmd::OpenPalette, &typing),
            "Ctrl chords still work in fields"
        );
        assert!(!allowed(
            &Cmd::OpenPalette,
            &KeyContext {
                command_modifier: false,
                ..typing
            }
        ));
    }
}
