//! The commit table: lanes hugging each row's own branches, ref badges and summary in
//! the middle (wrapping onto extra lines rather than overlapping), fixed right columns that nothing overlaps, sideways scroll when the
//! pane is too narrow, and the selected commit's details unfolded under its row.
use super::*;

/// Width of the lanes a row actually uses: text starts right after its own branches.
fn row_graph_w(l: &git_graph::Row) -> f32 {
    let max = l
        .top
        .iter()
        .chain(&l.bottom)
        .flat_map(|e| [e.from, e.to])
        .chain([l.lane, l.width.saturating_sub(1)])
        .max()
        .unwrap_or(0);
    (max as f32 + 1.0) * LANE_W + crate::ui::style::PANEL_X as f32 + 6.0
}

pub(super) fn show_table(app: &mut App, ui: &mut Ui, id: ProjectId, px: &super::PluginUi) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    let focus_search = std::mem::take(&mut app.search_focus);
    let dark = ui.visuals().dark_mode;
    let now = crate::app::now_secs();
    let pull = app.pull_strategy(id);
    let follow_lanes = app.store.data.settings.graph_follow_lanes;
    let v = app.view(id);
    crate::ui::style::panel(ui, |ui| toolbar(v, ui, id, focus_search, pull, &mut cmds));
    ui.separator();
    if let Some(e) = &v.log_error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
    if v.rows.is_empty() {
        let msg = if v.log_loading {
            t("graph.loading")
        } else {
            t("graph.empty")
        };
        ui.centered_and_justified(|ui| ui.label(crate::ui::muted(ui, msg)));
        return cmds;
    }

    let n = v.rows.len();
    let sel_row = v
        .selected
        .as_deref()
        .and_then(|s| v.rows.iter().position(|r| r.id == s));
    // Clicking a row gives the graph keyboard focus; clicking elsewhere takes it away.
    let graph_rect = ui.available_rect_before_wrap();
    if ui.input(|i| i.pointer.any_pressed()) && !ui.rect_contains_pointer(graph_rect) {
        v.graph_focused = false;
    }
    let field_focused = ui.memory(|m| m.focused().is_some()) && ui.ctx().egui_wants_keyboard_input();
    if v.graph_focused && !field_focused {
        let (up, down, enter, esc) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        let target = match (sel_row, up, down) {
            (Some(r), true, _) => Some(r.saturating_sub(1)),
            (Some(r), _, true) => Some((r + 1).min(n - 1)),
            (None, _, true) => Some(0),
            _ => None,
        };
        if let Some(r) = target {
            cmds.push(Cmd::SelectCommit(id, v.rows[r].id.clone()));
            v.scroll_to_row = Some(r);
        }
        if enter {
            v.inline_open = !v.inline_open;
        }
        if esc {
            v.inline_open = false;
        }
    }

    // Columns (order and widths per repository); compact keeps only graph + summary.
    let cols = header::columns(&v.prefs);
    let cols_w = header::total(&cols);
    // Header strip above the table (drawn after it, when the scroll offset is known).
    let header_rect = (!cols.is_empty()).then(|| {
        ui.allocate_exact_size(egui::vec2(ui.available_width(), header::HEADER_H), Sense::hover())
            .0
    });
    let full_graph_w = v.layout.max_width().max(1) as f32 * LANE_W + crate::ui::style::PANEL_X as f32 + 6.0;
    // Never squeeze: past this width the table scrolls sideways instead of overlapping.
    // The vertical bar is solid (always shown) and takes its width from the viewport.
    let bar_w = egui::style::ScrollStyle::solid().allocated_width();
    let content_w = (ui.available_width() - bar_w).max(full_graph_w + SUMMARY_MIN + cols_w + 8.0);

    let open = (v.inline_open && !v.prefs.no_inline_details)
        .then_some(sel_row)
        .flatten()
        .filter(|&r| v.rows[r].commit.is_some());
    // Ref badges wrap onto extra lines (the row grows taller) within the room left
    // between this row's lanes and the fixed columns.
    let hide_tags = v.prefs.hide_tags;
    let hide_remotes = v.prefs.hide_remotes;
    // Setting: text right after each row's own lanes, or one column after the widest.
    let gw_of = |l: &git_graph::Row| {
        if follow_lanes {
            row_graph_w(l)
        } else {
            full_graph_w
        }
    };
    let mid_w = |gw: f32| content_w - cols_w - 8.0 - (gw + 4.0);
    let lines: Vec<(Vec<usize>, f32)> = v
        .rows
        .iter()
        .zip(v.layout.rows())
        .map(|(r, l)| match r.commit.and_then(|i| v.commits.get(i)) {
            Some(c) if !c.refs.is_empty() || px.badges.get(&c.oid).is_some_and(|d| !d.is_empty()) => {
                let badges = rows::ref_badges(
                    c,
                    hide_tags,
                    hide_remotes,
                    v.forge.as_ref(),
                    v.radar.as_ref().and_then(|r| r.as_ref().ok()),
                    px.badges.get(&c.oid).map(Vec::as_slice),
                );
                rows::wrap(&rows::widths(ui, &badges), rows::budget(mid_w(gw_of(l)), 0.0))
            }
            _ => (Vec::new(), 0.0),
        })
        .collect();
    let row_h = |r: usize| rows::row_height(lines[r].0.len());
    let offsets = rows::offsets((0..n).map(|r| row_h(r) + if open == Some(r) { DETAIL_H } else { 0.0 }));
    let mut area = egui::ScrollArea::both()
        .id_salt(("graph-scroll", id))
        // Always shown: the hidden columns must be discoverable when the pane is narrow.
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .auto_shrink(false);
    if let Some(r) = v.scroll_to_row.take() {
        let mid = offsets[r.min(n - 1)] + ROW_H / 2.0;
        area = area.vertical_scroll_offset((mid - ui.available_height() / 2.0).max(0.0));
    }
    // Solid bars (not floating): the sideways scroll must be visible without hovering.
    let scroll_style = std::mem::replace(&mut ui.spacing_mut().scroll, egui::style::ScrollStyle::solid());
    // Branch focus: the focused branch's commits stay, the rest is dimmed.
    navigate::focus_set(v);
    let focus = v.prefs.focus_branch.as_ref().and(v.focus_cache.take());
    let (mut drag_stopped, mut drop_target) = (false, None::<String>);
    let mut visible: Vec<String> = Vec::new();
    let out = area.show_viewport(ui, |ui, vp| {
        ui.set_min_size(egui::vec2(content_w, offsets[n]));
        let origin = ui.max_rect().min;
        let ctx = ui.ctx().clone();
        let probe =
            |kind: &'static str, key: &str, r: egui::Rect| crate::ui::probe::record(&ctx, kind, key, r);
        probe(
            "graph-view",
            "",
            egui::Rect::from_min_size(origin + vp.min.to_vec2(), vp.size()),
        );
        probe(
            "graph-content",
            "",
            egui::Rect::from_min_size(origin, egui::vec2(content_w, offsets[n])),
        );
        let first = rows::row_at(&offsets, vp.min.y);
        let last = rows::row_at(&offsets, vp.max.y);
        for row in first..=last {
            let GraphRow { id: oid, commit, .. } = v.rows[row].clone();
            if px.decorates && commit.is_some() {
                visible.push(oid.clone());
            }
            let layout = v.layout.rows()[row].clone();
            let rect = egui::Rect::from_min_size(
                origin + egui::vec2(0.0, offsets[row]),
                egui::vec2(content_w, row_h(row)),
            );
            let resp = ui.interact(
                rect,
                ui.scope_id().with(("graph-row", row)),
                Sense::click_and_drag(),
            );
            // Drag & drop: a commit dragged onto another row offers merge / rebase / pick.
            if resp.drag_started() && commit.is_some() {
                v.drag = Some(oid.clone());
            }
            if resp.drag_stopped() {
                drag_stopped = true;
            }
            if v.drag.is_some()
                && v.drag.as_deref() != Some(oid.as_str())
                && commit.is_some()
                && ui.rect_contains_pointer(rect)
            {
                drop_target = Some(oid.clone());
                ui.painter().rect_stroke(
                    rect,
                    2.0,
                    Stroke::new(2.0, ui.visuals().selection.stroke.color),
                    egui::StrokeKind::Inside,
                );
            }
            let selected = v.selected.as_deref() == Some(oid.as_str());
            let c = commit.and_then(|i| v.commits.get(i)).cloned();
            let dim = match &focus {
                Some((_, _, set)) if !set.contains(&oid) => 0.25,
                _ => 1.0,
            };
            probe(
                "dim",
                &oid,
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(dim, dim)),
            );
            // Painted rows are invisible to screen readers: describe the commit.
            let a11y = rows::a11y(
                c.as_ref(),
                v.status.as_ref().map(|s| s.entries.len()).unwrap_or(0),
            );
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &a11y));
            let painter = ui.painter();
            if selected {
                painter.rect_filled(rect, 0.0, ui.visuals().selection.bg_fill);
            } else if v.compare.as_deref() == Some(oid.as_str()) {
                painter.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.0, ui.visuals().selection.stroke.color),
                    egui::StrokeKind::Inside,
                );
            } else if resp.hovered() {
                painter.rect_filled(rect, 0.0, ui.visuals().widgets.hovered.weak_bg_fill);
            }

            // Lanes, clipped to this row's own graph width.
            let gw = gw_of(&layout);
            let left = rect.left();
            // The dot sits on the first line; a taller row stretches its edges.
            let (top, mid, bot) = (rect.top(), rect.top() + ROW_H / 2.0, rect.bottom());
            let lanes = ui.painter_at(egui::Rect::from_min_size(rect.min, egui::vec2(gw, rect.height())));
            for e in &layout.top {
                let a = Pos2::new(lane_x(left, e.from), top);
                segment(
                    &lanes,
                    a,
                    Pos2::new(lane_x(left, e.to), mid),
                    lane_color(e.color, dark).gamma_multiply(dim),
                );
            }
            for e in &layout.bottom {
                let a = Pos2::new(lane_x(left, e.from), mid);
                segment(
                    &lanes,
                    a,
                    Pos2::new(lane_x(left, e.to), bot),
                    lane_color(e.color, dark).gamma_multiply(dim),
                );
            }
            let center = Pos2::new(lane_x(left, layout.lane), mid);
            probe("row", &oid, rect);
            probe(
                "lanes",
                &oid,
                egui::Rect::from_min_size(rect.min, egui::vec2(gw, rect.height())),
            );
            probe(
                "dot",
                &oid,
                egui::Rect::from_center_size(center, egui::vec2(2.0 * DOT_R, 2.0 * DOT_R)),
            );
            let nc = lane_color(layout.color, dark).gamma_multiply(dim);
            if c.is_none() {
                lanes.circle_stroke(center, DOT_R, Stroke::new(2.0, nc));
            } else if layout.is_merge {
                lanes.circle_filled(center, DOT_R, ui.visuals().panel_fill);
                lanes.circle_stroke(center, DOT_R, Stroke::new(2.0, nc));
            } else {
                lanes.circle_filled(center, DOT_R, nc);
            }

            // Middle (badges + summary) ends where the fixed columns begin: no overlap.
            let cols_left = rect.right() - cols_w;
            let mid_rect = egui::Rect::from_min_max(
                egui::pos2(left + gw + 4.0, top),
                egui::pos2(cols_left - 8.0, top + ROW_H),
            );
            let alpha = if v.matches(row) { 1.0 } else { 0.35 } * dim;
            // Badge lines below the first are outside the first line's clip: clip to the row.
            let row_clip = rect.intersect(ui.clip_rect());
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(mid_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.set_clip_rect(mid_rect.intersect(ui.clip_rect()));
                    // Selectable labels would take the row's clicks.
                    ui.style_mut().interaction.selectable_labels = false;
                    ui.multiply_opacity(alpha);
                    let Some(c) = &c else {
                        let n = v.status.as_ref().map(|s| s.entries.len()).unwrap_or(0);
                        ui.label(RichText::new(tf("graph.uncommitted", &[&n])).italics().strong());
                        rows::ghost(ui, v);
                        return;
                    };
                    let (per_line, block_w) = &lines[row];
                    if !per_line.is_empty() {
                        let badges = rows::ref_badges(
                            c,
                            hide_tags,
                            hide_remotes,
                            v.forge.as_ref(),
                            v.radar.as_ref().and_then(|r| r.as_ref().ok()),
                            px.badges.get(&c.oid).map(Vec::as_slice),
                        );
                        let mut it = badges.iter();
                        for (i, count) in per_line.iter().enumerate() {
                            let y = top + i as f32 * rows::LINE_H;
                            let r = egui::Rect::from_min_size(
                                egui::pos2(mid_rect.left(), y),
                                egui::vec2(mid_rect.width(), ROW_H),
                            );
                            let mut bu = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(r)
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            bu.set_clip_rect(r.intersect(row_clip));
                            bu.spacing_mut().item_spacing.x = rows::BADGE_GAP;
                            for b in it.by_ref().take(*count) {
                                let r =
                                    crate::ui::style::badge(&mut bu, Some(b.icon), &b.text, b.color, b.kind);
                                probe("badge", &oid, r.rect);
                            }
                        }
                        ui.add_space(block_w + 8.0);
                    }
                    let (x, w) = (ui.cursor().min.x, ui.available_width().max(10.0));
                    crate::ui::style::cell(ui, w, RichText::new(&c.summary));
                    probe(
                        "summary",
                        &oid,
                        egui::Rect::from_x_y_ranges(x..=x + w, top..=top + ROW_H),
                    );
                },
            );
            if let Some(c) = &c
                && cols_w > 0.0
            {
                let r = egui::Rect::from_min_max(
                    egui::pos2(cols_left, top),
                    egui::pos2(rect.right(), top + ROW_H),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(r)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.set_clip_rect(r.intersect(ui.clip_rect()));
                        ui.style_mut().interaction.selectable_labels = false;
                        ui.multiply_opacity(alpha);
                        ui.spacing_mut().item_spacing.x = header::GAP;
                        let weak = ui.visuals().weak_text_color();
                        for col in &cols {
                            let x = ui.cursor().min.x;
                            probe(
                                col.kind.probe(),
                                &oid,
                                egui::Rect::from_x_y_ranges(x..=x + col.w, top..=top + ROW_H),
                            );
                            let text = match col.kind {
                                header::ColKind::Hash => RichText::new(c.short()).monospace(),
                                header::ColKind::Author => RichText::new(&c.author_name),
                                header::ColKind::Date => {
                                    RichText::new(crate::ui::relative_time(c.author_time, now))
                                }
                            };
                            crate::ui::style::cell(ui, col.w, text.color(weak));
                        }
                    },
                );
            }

            if resp.clicked() {
                v.graph_focused = true;
                ui.memory_mut(|m| m.surrender_focus(resp.id));
                // Git Graph: a click unfolds the details, a second click folds them.
                v.inline_open = !(selected && v.inline_open);
                cmds.push(Cmd::SelectCommit(id, oid.clone()));
            }
            if let Some(c) = c {
                let refs: Vec<&str> = c.refs.iter().map(|r| r.name()).collect();
                let refs = if refs.is_empty() {
                    String::new()
                } else {
                    format!("\n{}", refs.join(", "))
                };
                resp.on_hover_text(format!(
                    "{}\n{} <{}>\n{}{refs}",
                    c.oid,
                    c.author_name,
                    c.author_email,
                    crate::ui::date(c.author_time)
                ))
                .context_menu(|ui| context_menu(ui, id, v, &c, &px.commands, &mut cmds));
            } else if oid == WORKTREE_ROW {
                resp.context_menu(|ui| {
                    if crate::ui::read_only::git_button(ui, t("cmd.stage_all")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::StageAll));
                        ui.close();
                    }
                    if crate::ui::read_only::git_button(ui, t("cmd.stash")).clicked() {
                        cmds.push(Cmd::Git(
                            id,
                            GitOp::StashPush {
                                message: None,
                                include_untracked: true,
                                paths: Vec::new(),
                            },
                        ));
                        ui.close();
                    }
                });
            }

            // Unfolded details: lanes keep running beside them.
            if open == Some(row) {
                let d = egui::Rect::from_min_size(egui::pos2(left, bot), egui::vec2(content_w, DETAIL_H));
                let pass_w = layout
                    .bottom
                    .iter()
                    .map(|e| e.to)
                    .max()
                    .map_or(LANE_W, |m| (m as f32 + 1.0) * LANE_W)
                    + crate::ui::style::PANEL_X as f32
                    + 6.0;
                let lanes = ui.painter_at(egui::Rect::from_min_size(d.min, egui::vec2(pass_w, DETAIL_H)));
                for e in &layout.bottom {
                    let x = lane_x(left, e.to);
                    lanes.line_segment(
                        [Pos2::new(x, d.top()), Pos2::new(x, d.bottom())],
                        Stroke::new(1.8, lane_color(e.color, dark)),
                    );
                }
                // The panel stays inside the visible width even when scrolled sideways.
                let x0 = left + pass_w.max(vp.min.x) + 4.0;
                let x1 = (origin.x + vp.max.x - 8.0).max(x0 + 200.0);
                let panel =
                    egui::Rect::from_min_max(egui::pos2(x0, d.top() + 3.0), egui::pos2(x1, d.bottom() - 3.0));
                probe("inline", &oid, panel);
                super::inline::panel(ui, panel, v, id, &oid, now, &mut cmds);
            }
        }
        last
    });
    if !visible.is_empty() {
        cmds.push(Cmd::PluginDecorate(id, visible, false));
    }
    ui.spacing_mut().scroll = scroll_style;
    {
        let v = app.view(id);
        dnd::ghost(ui, v);
        if drag_stopped {
            if let (Some(src), Some(dst)) = (v.drag.take(), drop_target)
                && let Some(pos) = ui.ctx().pointer_latest_pos()
            {
                v.drop = Some(dnd::DropPlan { src, dst, pos });
            }
            v.drag = None;
        }
        dnd::menu(ui.ctx(), v, id, &mut cmds);
    }
    app.view(id).focus_cache = focus;
    // Markers on the vertical scroll bar (HEAD, tags, selection, search matches).
    let bar = egui::Rect::from_min_max(
        egui::pos2(out.inner_rect.right(), out.inner_rect.top()),
        egui::pos2(out.inner_rect.right() + bar_w, out.inner_rect.bottom()),
    );
    let v = app.view(id);
    let searching = !v.search.trim().is_empty();
    if let Some(r) = navigate::markers(ui, bar, v, &offsets, offsets[n], searching) {
        cmds.push(Cmd::SelectCommit(id, v.rows[r].id.clone()));
        v.scroll_to_row = Some(r);
    }
    if let Some(hr) = header_rect {
        // The columns sit at the right end of the (possibly scrolled) content.
        let cols_left = hr.left() - out.state.clamped_offset().x + content_w - cols_w;
        let mut hui = ui.new_child(egui::UiBuilder::new().max_rect(hr));
        hui.set_clip_rect(hr.intersect(ui.clip_rect()));
        header::show(&mut hui, hr, cols_left, &mut app.view(id).prefs);
    }
    // Paged loading: ask for the next block when the last rows become visible.
    let v = app.view(id);
    if out.inner + 50 >= n && !v.log_loading && !v.log_done {
        cmds.push(Cmd::LoadMore(id));
    }
    v.prefs.scroll_row = rows::row_at(&offsets, out.state.unclamped_offset().y);
    cmds
}
