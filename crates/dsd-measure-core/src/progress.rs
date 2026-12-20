//! Progress callback and cancellation token.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::error::{Error, Result};

/// A cheap, clonable flag: set it from any thread to stop a running operation.
#[derive(Clone, Default, Debug)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Progress sink plus token. Operations call [`Progress::step`] at least every
/// [`Progress::MAX_STEP`] items, so a cancel is honoured well inside a second.
pub struct Progress<'a> {
    cb: Option<&'a mut dyn FnMut(u64, u64, &str)>,
    token: CancelToken,
}

impl<'a> Progress<'a> {
    /// Largest number of modulator samples between two checks (about 10 ms of work).
    pub const MAX_STEP: usize = 1 << 20;

    /// No callback, never cancelled.
    pub fn none() -> Progress<'static> {
        Progress { cb: None, token: CancelToken::new() }
    }
    pub fn new(cb: &'a mut dyn FnMut(u64, u64, &str), token: CancelToken) -> Self {
        Progress { cb: Some(cb), token }
    }
    pub fn with_token(token: CancelToken) -> Progress<'static> {
        Progress { cb: None, token }
    }
    /// Report `(done, total, stage)`; `Err(Cancelled)` when the token is set.
    pub fn step(&mut self, done: u64, total: u64, stage: &str) -> Result<()> {
        if self.token.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if let Some(cb) = self.cb.as_mut() {
            cb(done, total, stage);
        }
        Ok(())
    }
}
