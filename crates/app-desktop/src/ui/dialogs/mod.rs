//! Modal overlays: command palette / quick open, confirmations, name prompts, clone,
//! settings, shortcuts reference, about, maintenance previews, bulk progress and the
//! safe-close prompt.
mod ai;
mod ai_settings;
mod plugins;
pub use ai_settings::ai_settings;
mod bulk;
mod repo_settings;
mod secrets;
pub mod simulation;
pub use bulk::bulk_menu;
mod forms;
#[allow(unused_imports)]
pub use forms::*;
mod windows;
use crisol::egui::{self, Key, Modifiers, RichText, Ui};
use crisol::{
    ConfirmPrompt, NamePrompt, PaletteItem, PaletteLabels, PromptAction, SettingsDialog, ThemeId,
    settings_row, settings_section, settings_switch, show_confirm_prompt, show_name_prompt, show_palette,
    show_settings_dialog,
};
use git_core::ResetMode;
use repo_store::PullPreference;
#[allow(unused_imports)]
pub use windows::*;

use crate::app::{App, Cmd, DEFAULT_SHORTCUTS, PromptKind, command_by_id};
use crate::engine::DiffKey;
use crate::i18n::{LANGUAGES, t, tf};
use crate::ops::GitOp;

/// Parse a chord like `Ctrl+Shift+P`, `F5` or `Ctrl+,`.
pub fn parse_chord(chord: &str) -> Option<(Modifiers, Key)> {
    let mut mods = Modifiers::NONE;
    let parts: Vec<&str> = if let Some(head) = chord.strip_suffix("++") {
        let mut p: Vec<&str> = head.split('+').filter(|s| !s.is_empty()).collect();
        p.push("+");
        p
    } else {
        chord.split('+').collect()
    };
    let (key, modifiers) = parts.split_last()?;
    for m in modifiers {
        match m.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "cmd" | "command" => mods |= Modifiers::COMMAND,
            "shift" => mods |= Modifiers::SHIFT,
            "alt" | "option" => mods |= Modifiers::ALT,
            _ => return None,
        }
    }
    let key = match key.trim() {
        "," => Key::Comma,
        "=" => Key::Equals,
        "-" => Key::Minus,
        "+" => Key::Plus,
        "." => Key::Period,
        "/" => Key::Slash,
        "0" => Key::Num0,
        "1" => Key::Num1,
        "2" => Key::Num2,
        "3" => Key::Num3,
        "4" => Key::Num4,
        "5" => Key::Num5,
        "6" => Key::Num6,
        "7" => Key::Num7,
        "8" => Key::Num8,
        "9" => Key::Num9,
        k => Key::from_name(k).or_else(|| Key::from_name(&k.to_ascii_uppercase()))?,
    };
    Some((mods, key))
}

/// Title and message for a destructive (or protected) operation.
pub fn confirm_text(op: &GitOp, protected_push: bool) -> (String, String) {
    if protected_push {
        return (
            t("confirm.protected_title").to_owned(),
            tf("confirm.protected_body", &[&crate::ops::label_text(&op.label())]),
        );
    }
    let body = match op {
        GitOp::Discard { tracked, untracked } => {
            let n = tracked.len() + untracked.len();
            crate::i18n::tn("confirm.discard", n, &[&n])
        }
        GitOp::DiscardLines { .. } => t("confirm.discard_lines").to_owned(),
        GitOp::Reset {
            rev,
            mode: ResetMode::Hard,
        } => tf("confirm.reset_hard", &[&short(rev)]),
        GitOp::DeleteBranch { name, force } => tf(
            if *force {
                "confirm.delete_branch_force"
            } else {
                "confirm.delete_branch"
            },
            &[name],
        ),
        GitOp::DeleteRemoteBranch { remote, branch } => {
            tf("confirm.delete_remote_branch", &[&format!("{remote}/{branch}")])
        }
        GitOp::StashDrop { index } => tf("confirm.stash_drop", &[index]),
        GitOp::Push {
            force_with_lease: true,
            ..
        } => t("confirm.force_push").to_owned(),
        GitOp::FetchAllBranches => t("confirm.fetch_all_branches").to_owned(),
        _ => tf("confirm.generic", &[&crate::ops::label_text(&op.label())]),
    };
    let message = if op.is_undoable() {
        format!("{body}\n\n{}", t("confirm.undo_hint"))
    } else {
        body
    };
    (short_title(&crate::ops::label_text(&op.label())), message)
}

fn short(rev: &str) -> &str {
    if (rev.len() == 40 || rev.len() == 64) && rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        &rev[..7]
    } else {
        rev
    }
}

/// A window that opens in the middle (it can still be moved), not over the menus.
pub(crate) fn centered(ctx: &egui::Context, title: String) -> egui::Window<'static> {
    egui::Window::new(title)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
}

/// Titles share a row with the close button: long names are cut in the middle, so the
/// end of a path stays readable.
fn short_title(s: &str) -> String {
    const MAX: usize = 32;
    let n = s.chars().count();
    if n <= MAX {
        return s.to_owned();
    }
    let head: String = s.chars().take(16).collect();
    let tail: String = s.chars().skip(n - (MAX - 17)).collect();
    format!("{head}…{tail}")
}

const SUBMIT_ID: &str = "git-herder-prompt-submit";

/// True once after the name prompt was confirmed this frame.
pub fn prompt_submitted(_app: &mut App, ctx: &egui::Context) -> Option<()> {
    let id = egui::Id::unique(SUBMIT_ID);
    ctx.data_mut(|d| d.remove_temp::<bool>(id))
        .filter(|b| *b)
        .map(|_| ())
}

/// Most recent loaded commits offered by the palette.
const PALETTE_COMMITS: usize = 2_000;

fn palette_items(app: &App) -> Vec<PaletteItem<Cmd>> {
    let mut items = Vec::new();
    for p in &app.store.data.projects {
        items.push(PaletteItem {
            label: p.name.clone(),
            detail: p.path.display().to_string(),
            value: Cmd::OpenTab(p.id),
        });
    }
    for (i, v) in app.store.data.saved_views.iter().enumerate() {
        items.push(PaletteItem {
            label: tf("views.palette", &[&v.name]),
            detail: t("views.palette_detail").to_owned(),
            value: Cmd::ApplyView(i),
        });
    }
    if app.quick_open {
        return items;
    }
    items.push(PaletteItem {
        label: format!("> {}", t("cmd.plugins")),
        detail: String::new(),
        value: Cmd::OpenPlugins,
    });
    for op in [
        crate::app::BulkOp::Fetch,
        crate::app::BulkOp::FetchPrune,
        crate::app::BulkOp::PullFf,
        crate::app::BulkOp::Push,
        crate::app::BulkOp::Stash,
    ] {
        items.push(PaletteItem {
            label: format!("> {}: {}", t("bulk.menu_all"), op.name()),
            detail: t("bulk.scope.all").to_owned(),
            value: Cmd::Bulk(op, crate::app::BulkScope::All),
        });
    }
    items.push(PaletteItem {
        label: format!("> {}: {}", t("bulk.menu_all"), t("bulk.op.checkout_prompt")),
        detail: t("bulk.scope.all").to_owned(),
        value: Cmd::BulkCheckoutPrompt(crate::app::BulkScope::All),
    });
    for (id, chord) in DEFAULT_SHORTCUTS {
        if let Some(cmd) = command_by_id(id) {
            items.push(PaletteItem {
                label: format!("> {}", t(&format!("cmd.{id}"))),
                detail: (*chord).into(),
                value: cmd,
            });
        }
    }
    if let Some(id) = app.active().filter(|i| *i != crate::app::DASHBOARD) {
        let extra: [(&str, Cmd); 9] = [
            (
                "cmd.fetch",
                Cmd::Git(
                    id,
                    GitOp::Fetch {
                        remote: None,
                        prune: true,
                    },
                ),
            ),
            ("cmd.pull", Cmd::Git(id, GitOp::Pull(app.pull_strategy(id)))),
            (
                "cmd.push",
                Cmd::Git(
                    id,
                    GitOp::push_current(app.views.get(&id).and_then(|v| v.status.as_ref())),
                ),
            ),
            ("cmd.stage_all", Cmd::Git(id, GitOp::StageAll)),
            ("cmd.new_branch", Cmd::BranchPrompt(id, None)),
            (
                "cmd.stash",
                Cmd::Git(
                    id,
                    GitOp::StashPush {
                        message: None,
                        include_untracked: true,
                        paths: Vec::new(),
                    },
                ),
            ),
            ("cmd.undo", Cmd::UndoLast(id)),
            ("cmd.terminal", Cmd::NewTerminal(id)),
            ("repo_settings.open", Cmd::RepoSettings(Some(id))),
        ];
        for (k, c) in extra {
            items.push(PaletteItem {
                label: format!("> {}", t(k)),
                detail: String::new(),
                value: c,
            });
        }
        // Plugin commands: repository-wide ones, and commit ones for the selected commit.
        let selected = app.views.get(&id).and_then(|v| v.selected.clone());
        for c in app.plugins.host.commands(plugin_host::When::Palette) {
            let ctx = match c.when {
                plugin_host::When::Palette | plugin_host::When::Repo => plugin_host::Context::default(),
                plugin_host::When::Commit if selected.is_some() => plugin_host::Context {
                    commit: selected.clone(),
                    ..Default::default()
                },
                _ => continue,
            };
            items.push(PaletteItem {
                label: format!("> {}: {}", c.plugin_name, c.title),
                detail: t("plugins.palette_detail").to_owned(),
                value: Cmd::PluginRun(id, c.plugin, c.id, ctx),
            });
        }
        if let Some(info) = app.views.get(&id).and_then(|v| v.info.as_ref()) {
            for b in info.branches.iter().filter(|b| !b.is_remote && !b.is_head) {
                items.push(PaletteItem {
                    label: tf("palette.checkout", &[&b.name]),
                    detail: b.subject.clone(),
                    value: Cmd::Git(
                        id,
                        GitOp::Checkout {
                            target: b.name.clone(),
                            auto_stash: false,
                        },
                    ),
                });
            }
        }
        if let Some(v) = app.views.get(&id) {
            // Changed files of the working tree.
            if let Some(st) = &v.status {
                for e in &st.entries {
                    let key = if e.kind == git_core::EntryKind::Untracked {
                        DiffKey::Untracked(e.path.clone())
                    } else if e.is_staged() && !e.is_unstaged() {
                        DiffKey::Staged(e.path.clone())
                    } else {
                        DiffKey::Unstaged(e.path.clone())
                    };
                    items.push(PaletteItem {
                        label: tf("palette.file", &[&e.path]),
                        detail: t("palette.changed_file").to_owned(),
                        value: Cmd::ShowFile(id, key, e.path.clone()),
                    });
                }
            }
            // Loaded commits (already in memory: no Git call while typing).
            for c in v.commits.iter().take(PALETTE_COMMITS) {
                items.push(PaletteItem {
                    label: format!("{} {}", c.short(), c.summary),
                    detail: format!("{} · {}", c.author_name, crate::ui::date(c.author_time)),
                    value: Cmd::GoToCommit(id, c.oid.clone()),
                });
            }
        }
    }
    if app.engine.git.is_none() {
        for it in items.iter_mut().filter(|it| it.value.needs_git()) {
            it.detail = t("error.needs_git").to_owned();
        }
    }
    items
}

/// Draw every open overlay; returns the commands they produced.
pub fn overlays(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    let ctx = ui.ctx().clone();
    let mut cmds = Vec::new();

    if app.palette.open {
        let items = palette_items(app);
        let title = if app.quick_open {
            t("palette.quick_title")
        } else {
            t("palette.title")
        };
        let labels = PaletteLabels {
            title,
            hint: t("palette.hint"),
            empty: t("palette.empty"),
            close: t("common.close"),
        };
        if let Some(c) = show_palette(&ctx, &mut app.palette, labels, &items) {
            cmds.push(c);
        }
        // The palette's search field (focused) is announced with the palette title.
        if app.palette.open
            && let Some(focused) = ctx.memory(|m| m.focused())
        {
            crate::ui::style::a11y_name(&ctx, focused, title);
        }
        if !app.palette.open {
            app.quick_open = false;
        }
    }

    if let Some(c) = &app.confirm {
        let p = ConfirmPrompt {
            title: &c.title,
            message: &c.message,
            confirm: t("common.confirm"),
            cancel: t("common.cancel"),
            danger: c.op.is_destructive() || matches!(c.op, GitOp::FetchAllBranches),
        };
        match show_confirm_prompt(&ctx, &p) {
            Some(PromptAction::Submit) => {
                let c = app.confirm.take().expect("confirm present");
                cmds.push(Cmd::GitConfirmed(c.repo, c.op));
            }
            Some(PromptAction::Cancel) => app.confirm = None,
            _ => {}
        }
    }

    name_prompt(app, &ctx);
    clone_dialog(app, &ctx, &mut cmds);
    settings(app, &ctx, &mut cmds);
    about(app, &ctx);
    previews(app, &ctx, &mut cmds);
    bulk::bulk_report(app, &ctx, &mut cmds);
    bulk::bulk_confirm(app, &ctx, &mut cmds);
    secrets::findings(app, &ctx, &mut cmds);
    simulation::simulation(app, &ctx, &mut cmds);
    ai::ai_windows(app, &ctx, &mut cmds);
    plugins::plugin_windows(app, &ctx, &mut cmds);
    repo_settings::repo_settings(app, &ctx, &mut cmds);
    crate::update::ui::window(app, &ctx, &mut cmds);

    if app.close_prompt {
        let mut open = true;
        match crisol::show_choice_window(
            &ctx,
            t("close.title"),
            t("close.body"),
            &[t("close.quit_anyway"), t("common.cancel")],
            &mut open,
        ) {
            Some(0) => {
                app.close_prompt = false;
                app.close_guard.allow_close(&ctx);
            }
            Some(_) => {
                app.close_prompt = false;
                app.close_guard.reset();
                app.updates.next = None;
            }
            None if !open => {
                app.close_prompt = false;
                app.updates.next = None;
            }
            None => {}
        }
    }
    let _ = app.toasts.show(&ctx, &mut app.icons);
    cmds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_parse() {
        assert_eq!(
            parse_chord("Ctrl+Shift+P"),
            Some((Modifiers::COMMAND | Modifiers::SHIFT, Key::P))
        );
        assert_eq!(parse_chord("F5"), Some((Modifiers::NONE, Key::F5)));
        assert_eq!(parse_chord("Ctrl+,"), Some((Modifiers::COMMAND, Key::Comma)));
        assert_eq!(parse_chord("Ctrl+Tab"), Some((Modifiers::COMMAND, Key::Tab)));
        assert_eq!(parse_chord("Hyper+X"), None);
        for (_, c) in DEFAULT_SHORTCUTS {
            assert!(parse_chord(c).is_some(), "{c}");
        }
    }

    #[test]
    fn clone_names() {
        assert_eq!(repo_name_from_url("git@github.com:org/repo.git"), "repo");
        assert_eq!(repo_name_from_url("https://x.org/a/b/"), "b");
        assert_eq!(repo_name_from_url("srv:proj"), "proj");
    }
}
