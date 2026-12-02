//! Dashboard section "My activity": the user's own commits across every repository, by
//! day, for the last 7 or 30 days — and the same as Markdown for a stand-up or a weekly
//! report.
use std::collections::BTreeMap;

use crisol::egui::{self, RichText, Ui};
use git_core::Commit;
use repo_store::ProjectId;

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};

#[derive(Default)]
pub struct TimelineState {
    pub days: i64,
    pub running: bool,
    /// Start of the loaded range; `None` until the first load.
    pub since: Option<i64>,
    pub items: Vec<(ProjectId, Commit)>,
}

/// `YYYY-MM-DD` (UTC) of a Unix time.
fn day(ts: i64) -> String {
    crate::ui::date(ts).chars().take(10).collect()
}

/// Commits grouped by day (newest first), then by repository name.
pub fn by_day<'a>(
    items: &'a [(ProjectId, Commit)],
    name: &dyn Fn(ProjectId) -> String,
) -> Vec<(String, BTreeMap<String, Vec<&'a Commit>>)> {
    let mut days: BTreeMap<String, BTreeMap<String, Vec<&Commit>>> = BTreeMap::new();
    for (id, c) in items {
        days.entry(day(c.author_time))
            .or_default()
            .entry(name(*id))
            .or_default()
            .push(c);
    }
    days.into_iter().rev().collect()
}

/// The timeline as Markdown: a heading per day, a list per repository.
pub fn markdown(items: &[(ProjectId, Commit)], name: &dyn Fn(ProjectId) -> String) -> String {
    let mut s = String::new();
    for (d, repos) in by_day(items, name) {
        s.push_str(&format!("## {d}\n\n"));
        for (repo, commits) in repos {
            s.push_str(&format!("- **{repo}**\n"));
            for c in commits {
                s.push_str(&format!("  - {} (`{}`)\n", c.summary, c.short()));
            }
        }
        s.push('\n');
    }
    s
}

pub fn section(app: &App, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    let names = |id: ProjectId| app.store.project(id).map(|p| p.name.clone()).unwrap_or_default();
    let tl = &app.timeline;
    let title = match tl.since {
        Some(_) => tf("timeline.title_n", &[&tl.items.len(), &tl.days]),
        None => t("timeline.title").to_owned(),
    };
    egui::CollapsingHeader::new(RichText::new(title).strong())
        .id_salt("timeline")
        .default_open(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for d in [1, 7, 30] {
                    let label = tf("timeline.days", &[&d]);
                    if ui
                        .selectable_label(tl.since.is_some() && tl.days == d, label)
                        .clicked()
                    {
                        cmds.push(Cmd::LoadActivity(d));
                    }
                }
                if tl.running {
                    ui.spinner();
                }
                if !tl.items.is_empty() && ui.button(t("timeline.copy_md")).clicked() {
                    cmds.push(Cmd::CopyText(markdown(&tl.items, &names)));
                }
            });
            if tl.since.is_some() && tl.items.is_empty() && !tl.running {
                ui.label(crate::ui::muted(ui, t("timeline.empty")));
            }
            egui::ScrollArea::vertical()
                .id_salt("timeline-list")
                .max_height(260.0)
                .show(ui, |ui| {
                    for (d, repos) in by_day(&tl.items, &names) {
                        ui.label(RichText::new(d).strong());
                        for (repo, commits) in repos {
                            ui.label(format!("  {repo} · {}", commits.len()));
                            for c in commits {
                                ui.horizontal(|ui| {
                                    ui.add_space(18.0);
                                    ui.label(RichText::new(c.short()).monospace());
                                    ui.label(&c.summary);
                                });
                            }
                        }
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(summary: &str, time: i64) -> Commit {
        Commit {
            oid: format!("{:040}", time),
            parents: Vec::new(),
            author_name: "A".into(),
            author_email: "a@x".into(),
            author_time: time,
            committer_name: "A".into(),
            committer_time: time,
            summary: summary.into(),
            refs: Vec::new(),
        }
    }

    #[test]
    fn markdown_groups_by_day_then_repository() {
        let day1 = 1_700_000_000; // 2023-11-14
        let day2 = day1 + 86_400;
        let items = vec![
            (1, commit("fix parser", day2)),
            (2, commit("docs", day1)),
            (1, commit("init", day1)),
        ];
        let name = |id: ProjectId| {
            if id == 1 {
                "api".to_owned()
            } else {
                "web".to_owned()
            }
        };
        let md = markdown(&items, &name);
        let first = md.find("## 2023-11-15").unwrap();
        let second = md.find("## 2023-11-14").unwrap();
        assert!(first < second, "newest day first:\n{md}");
        assert!(md.contains("- **api**\n  - fix parser ("));
        assert!(md[second..].contains("- **api**") && md[second..].contains("- **web**"));
    }
}
