//! Progress and cancellation for long runs. The caller passes a `&dyn Control`; the engine calls
//! `progress` as it advances and checks `cancelled` between pieces of work (every few megabytes of
//! input), returning [`crate::Error::Cancelled`].

use std::sync::atomic::{AtomicBool, Ordering};

pub trait Control: Sync {
    /// `fraction` is 0.0 to 1.0 for the whole run; `text` names the step.
    fn progress(&self, _fraction: f64, _text: &str) {}
    fn cancelled(&self) -> bool {
        false
    }
}

/// No progress, never cancelled.
pub struct NoControl;
impl Control for NoControl {}

/// Hands on a cancel but no progress: for a part of a run that would count its own progress from 0 to 1.
pub struct CancelOnly<'a>(pub &'a dyn Control);
impl Control for CancelOnly<'_> {
    fn cancelled(&self) -> bool {
        self.0.cancelled()
    }
}

/// Progress callback: fraction done and a message.
pub type ProgressFn = Box<dyn Fn(f64, &str) + Send + Sync>;

/// A cancel flag the UI can set from another thread; progress goes to an optional callback.
pub struct Flag {
    pub cancel: AtomicBool,
    pub on_progress: Option<ProgressFn>,
}

impl Flag {
    pub fn new() -> Self {
        Flag {
            cancel: AtomicBool::new(false),
            on_progress: None,
        }
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Default for Flag {
    fn default() -> Self {
        Self::new()
    }
}

impl Control for Flag {
    fn progress(&self, f: f64, t: &str) {
        if let Some(cb) = &self.on_progress {
            cb(f, t);
        }
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}
