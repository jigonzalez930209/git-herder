//! Opt-in OS notifications for work that finishes while the window is in the background.
use super::*;

impl App {
    /// Show a desktop notification when enabled in settings and the window is unfocused.
    /// Delivery happens on a short-lived thread so a slow notification daemon never
    /// stalls the UI; failures are logged and otherwise ignored.
    pub(crate) fn os_notify(&self, title: &str, body: &str) {
        if !self.store.data.settings.os_notifications || self.window_focused {
            return;
        }
        let (title, body) = (title.to_owned(), body.to_owned());
        let spawned = std::thread::Builder::new()
            .name("os-notify".into())
            .spawn(move || {
                let r = notify_rust::Notification::new()
                    .appname("Git Herder")
                    .summary(&title)
                    .body(&body)
                    .icon("git-herder")
                    .show();
                if let Err(e) = r {
                    tracing::debug!("OS notification failed: {e}");
                }
            });
        if let Err(e) = spawned {
            tracing::debug!("could not spawn notification thread: {e}");
        }
    }
}
