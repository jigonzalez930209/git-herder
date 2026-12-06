//! Semantic Git in the inspector: a commit's changes in terms of functions and types,
//! a file's symbols (churn, semantic blame, timeline), and help for conflicts where one
//! side moved or renamed what the other side edited.
use git_semantic::{Change, Event, Lang};

use super::*;
use crate::engine::semantic::FileSymbols;

fn change_text(c: &Change) -> String {
    match c {
        Change::Added { name } => tf("sem.added", &[name]),
        Change::Removed { name } => tf("sem.removed", &[name]),
        Change::Modified {
            name,
            signature: true,
            ..
        } => tf("sem.signature", &[name]),
        Change::Modified { name, .. } => tf("sem.body", &[name]),
        Change::FormatOnly { name } => tf("sem.format", &[name]),
        Change::Renamed { from, to } => tf("sem.renamed", &[from, to]),
        Change::MovedTo { name, file } => tf("sem.moved_to", &[name, file]),
        Change::MovedFrom { name, file } => tf("sem.moved_from", &[name, file]),
    }
}

/// Commit view: what the commit did to functions and types.
pub(crate) fn semantic_summary(ui: &mut Ui, v: &RepoView) {
    let Some((oid, r)) = &v.semantic else { return };
    if v.selected.as_deref() != Some(oid.as_str()) {
        return;
    }
    match r {
        Ok(files) if !files.is_empty() => {
            ui.label(RichText::new(t("sem.title")).strong());
            for f in files {
                ui.label(RichText::new(&f.path).monospace().small());
                for c in &f.changes {
                    let weak = matches!(c, Change::FormatOnly { .. });
                    let text = format!("  • {}", change_text(c));
                    ui.label(if weak {
                        crate::ui::muted(ui, text)
                    } else {
                        RichText::new(text)
                    });
                }
            }
            ui.separator();
        }
        _ => {}
    }
}

fn event_text(e: Event) -> &'static str {
    match e {
        Event::Created => t("sem.ev_created"),
        Event::Changed { signature: true } => t("sem.ev_signature"),
        Event::Changed { .. } => t("sem.ev_changed"),
        Event::Reformatted => t("sem.ev_reformatted"),
        Event::Deleted => t("sem.ev_deleted"),
    }
}

/// File view: the file's symbols with churn and semantic blame; one symbol's timeline.
pub(crate) fn symbols_panel(ui: &mut Ui, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let now = crate::app::now_secs();
    let fs = match &v.symbols {
        None => return,
        Some(Err(e)) => {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        Some(Ok(fs)) => fs.clone(),
    };
    ui.label(RichText::new(tf("sem.symbols_of", &[&fs.path])).strong());
    if fs.symbols.is_empty() {
        ui.label(crate::ui::muted(ui, t("sem.no_symbols")));
        return;
    }
    let max = fs
        .symbols
        .iter()
        .map(|(_, s)| FileSymbols::churn(s))
        .max()
        .unwrap_or(1)
        .max(1);
    // Riskiest first: most logic changes.
    let mut list = fs.symbols.clone();
    list.sort_by_key(|(_, s)| std::cmp::Reverse(FileSymbols::churn(s)));
    for (sym, steps) in &list {
        let churn = FileSymbols::churn(steps);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(50.0, 8.0), Sense::hover());
            ui.painter().rect_filled(
                egui::Rect::from_min_size(rect.min, egui::vec2(50.0 * churn as f32 / max as f32, 8.0)),
                2.0,
                ui.visuals().warn_fg_color,
            );
            let open = v.symbol_open.as_deref() == Some(sym.name.as_str());
            if ui
                .selectable_label(open, RichText::new(&sym.name).monospace())
                .clicked()
            {
                v.symbol_open = (!open).then(|| sym.name.clone());
            }
            ui.label(crate::ui::muted(ui, tf("sem.churn", &[&churn])));
            if let Some(b) = FileSymbols::blame(steps) {
                ui.label(crate::ui::muted(
                    ui,
                    tf(
                        "sem.blame",
                        &[&b.rev.author, &crate::ui::relative_time(b.rev.time, now)],
                    ),
                ));
            }
        });
        if v.symbol_open.as_deref() == Some(sym.name.as_str()) {
            for s in steps {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(20.0);
                    if ui
                        .link(RichText::new(&s.rev.oid[..s.rev.oid.len().min(7)]).monospace())
                        .clicked()
                    {
                        cmds.push(Cmd::SelectCommit(id, s.rev.oid.clone()));
                    }
                    ui.label(RichText::new(event_text(s.event)).strong());
                    if let Some(f) = &s.moved_from {
                        ui.label(tf("sem.moved_from_file", &[f]));
                    }
                    if s.rev.path != fs.path {
                        ui.label(crate::ui::muted(ui, tf("sem.as_path", &[&s.rev.path])));
                    }
                    ui.label(&s.rev.summary);
                    ui.label(crate::ui::muted(
                        ui,
                        format!("{} · {}", s.rev.author, crate::ui::relative_time(s.rev.time, now)),
                    ));
                });
            }
        }
    }
}

/// One side moved / renamed / removed a symbol the other side changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assist {
    pub name: String,
    pub message: String,
    /// The changed version of the symbol, to apply where it now lives.
    pub changed_text: String,
}

fn text_of(src: &str, s: &git_semantic::Symbol) -> String {
    src.lines()
        .skip(s.start_line as usize - 1)
        .take((s.end_line - s.start_line + 1) as usize)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Refactor-aware merge help for a conflicted file (pure).
pub fn assists(path: &str, base: &str, ours: &str, theirs: &str) -> Vec<Assist> {
    let Some(lang) = Lang::from_path(path) else {
        return Vec::new();
    };
    let (b, o, t) = (
        git_semantic::symbols(lang, base),
        git_semantic::symbols(lang, ours),
        git_semantic::symbols(lang, theirs),
    );
    let mut out = Vec::new();
    for (side_gone, gone, side_changed, changed, changed_src) in [
        ("ours", &o, "theirs", &t, theirs),
        ("theirs", &t, "ours", &o, ours),
    ] {
        for s in &b {
            let Some(edit) = changed.iter().find(|x| x.name == s.name) else {
                continue;
            };
            if edit.logic == s.logic || gone.iter().any(|x| x.name == s.name) {
                continue;
            }
            // Gone on one side: renamed there (same body) or moved / removed.
            let renamed = gone
                .iter()
                .find(|x| x.kind == s.kind && x.body_logic == s.body_logic);
            let message = match renamed {
                Some(r) => tf(
                    "sem.assist_renamed",
                    &[&side_gone, &s.name, &r.name, &side_changed],
                ),
                None => tf("sem.assist_moved", &[&side_gone, &s.name, &side_changed]),
            };
            out.push(Assist {
                name: s.name.clone(),
                message,
                changed_text: text_of(changed_src, edit),
            });
        }
    }
    out
}

/// Conflict view: the assists, each with a button copying the changed version.
pub(crate) fn conflict_assist(ui: &mut Ui, list: &[Assist], cmds: &mut Vec<Cmd>) {
    for a in list {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(ui.visuals().warn_fg_color, &a.message);
            if crate::ui::style::small_button(ui, t("sem.copy_changed")).clicked() {
                cmds.push(Cmd::CopyText(a.changed_text.clone()));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moved_on_one_side_edited_on_the_other() {
        let base = "fn keep() {}\nfn parse(s: &str) -> u32 {\n    s.len() as u32\n}\n";
        let ours = "fn keep() {}\n"; // moved elsewhere
        let theirs = "fn keep() {}\nfn parse(s: &str) -> u32 {\n    s.trim().len() as u32\n}\n";
        let a = assists("src/lib.rs", base, ours, theirs);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].name, "parse");
        assert!(a[0].changed_text.contains("s.trim()"));
        // Renamed on our side: said so, with the new name.
        let ours = "fn keep() {}\nfn tokenize(s: &str) -> u32 {\n    s.len() as u32\n}\n";
        let a = assists("src/lib.rs", base, ours, theirs);
        assert!(a[0].message.contains("tokenize"), "{}", a[0].message);
        assert!(assists("notes.md", base, ours, theirs).is_empty());
    }
}
