use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Cooperative cancellation flag shared between the scheduler and running work. It also
/// carries the latest progress line of the running command (e.g. `Receiving objects: 42%`).
#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<String>>>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
    /// Record the latest progress line reported by Git.
    pub fn set_progress(&self, line: &str) {
        let line = line.trim();
        if !line.is_empty()
            && let Ok(mut p) = self.progress.lock()
        {
            *p = Some(line.to_owned());
        }
    }
    /// Latest progress line, if the command reported any.
    pub fn progress(&self) -> Option<String> {
        self.progress.lock().ok().and_then(|p| p.clone())
    }
}
