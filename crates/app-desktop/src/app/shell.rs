//! Workbench and eframe integration.
use super::*;

impl WorkbenchApp for App {
    type Command = Cmd;

    fn sidebar_visible(&self) -> bool {
        self.store.data.session.sidebar_visible
    }
    fn sidebar_width(&self) -> f32 {
        self.store.data.session.sidebar_width
    }
    fn tab_strip_visible(&self) -> bool {
        true
    }
    fn status_bar_visible(&self) -> bool {
        true
    }
    fn bottom_panel_visible(&self) -> bool {
        self.store.data.session.bottom_panel_open
    }
    fn bottom_panel_height(&self) -> f32 {
        self.store.data.session.bottom_panel_height
    }
    fn title_bar(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        ui::chrome::title_bar(self, ui)
    }
    fn sidebar(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        let w = ui.available_width();
        if (w - self.store.data.session.sidebar_width).abs() > 1.0 {
            self.store.data.session.sidebar_width = w;
        }
        ui::sidebar::show(self, ui)
    }
    fn tab_strip(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        ui::chrome::tab_strip(self, ui)
    }
    fn central(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        ui::chrome::central(self, ui)
    }
    fn status_bar(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        ui::chrome::status_bar(self, ui)
    }
    fn bottom_panel(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        let h = ui.available_height() + 16.0;
        if (h - self.store.data.session.bottom_panel_height).abs() > 2.0 {
            self.store.data.session.bottom_panel_height = h;
        }
        ui::console::show(self, ui)
    }
    fn overlays(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        ui::dialogs::overlays(self, ui)
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::ui::probe::begin_frame(ctx);
        crate::ui::style::apply(ctx);
        if self.theme.sync_system(ctx) {
            self.store.mark_dirty();
        }
        if self.high_contrast {
            ui::apply_high_contrast(ctx);
        }
        // Shortcuts respect their `when` clause (typing, repository tab).
        let keys = crate::app::keys::KeyContext {
            typing: ctx.memory(|m| m.focused().is_some()) && ctx.egui_wants_keyboard_input(),
            repo_tab: self.active().is_some_and(|a| a != DASHBOARD),
            command_modifier: ctx.input(|i| i.modifiers.command),
        };
        if let Some(cmd) = self.keymap.command_cloned(ctx)
            && crate::app::keys::allowed(&cmd, &keys)
        {
            self.handle(ctx, cmd);
        }
        // Close guard: running P0 Git commands or terminal processes.
        let busy = self.has_running_work();
        if self.close_guard.should_prompt(ctx, busy) {
            self.close_prompt = true;
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.close_guard.is_allowed() {
            self.shutdown();
        }
        self.tick(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Detached windows first, their commands last: a repository moving between
        // windows is never drawn twice in one frame.
        let detached = ui::detached::show(self, &ctx);
        for cmd in show_workbench(ui, self) {
            self.handle(&ctx, cmd);
        }
        for cmd in detached {
            self.handle(&ctx, cmd);
        }
        if let Some(()) = ui::dialogs::prompt_submitted(self, &ctx) {
            self.handle_prompt_submit(&ctx);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.theme.clear_color()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
        self.leave_update();
    }
}

/// Thread-safe `eframe::App` wrapper so detached windows run as independent
/// deferred viewports (`ViewportClass::Deferred`) instead of depending on
/// root-window redraws (which stall on Wayland when the root window is occluded).
pub struct NativeApp(pub std::sync::Arc<std::sync::Mutex<App>>);

impl NativeApp {
    pub fn new(app: App) -> Self {
        Self(std::sync::Arc::new(std::sync::Mutex::new(app)))
    }
}

impl eframe::App for NativeApp {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Ok(mut app) = self.0.lock() {
            app.logic(ctx, frame);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let detached_specs = {
            let Ok(mut app) = self.0.lock() else {
                return;
            };
            let mut specs = Vec::new();
            for id in app.detached.clone() {
                let Some(name) = app.store.project(id).map(|p| p.name.clone()) else {
                    app.handle(&ctx, Cmd::AttachTab(id));
                    continue;
                };
                let focus = app.focus_detached == Some(id);
                if focus {
                    app.focus_detached = None;
                }
                specs.push((id, name, focus));
            }
            for cmd in show_workbench(ui, &mut *app) {
                app.handle(&ctx, cmd);
            }
            if let Some(()) = ui::dialogs::prompt_submitted(&mut app, &ctx) {
                app.handle_prompt_submit(&ctx);
            }
            specs
        };
        ui::detached::show_deferred(&self.0, &ctx, detached_specs);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.0
            .lock()
            .map(|app| app.clear_color(visuals))
            .unwrap_or([0.0, 0.0, 0.0, 1.0])
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Ok(mut app) = self.0.lock() {
            app.on_exit(gl);
        }
    }
}
