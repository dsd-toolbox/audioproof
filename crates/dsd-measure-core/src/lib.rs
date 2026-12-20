//! dsd-measure-core: the plain Rust API under the Python package.
//!
//! Shell independent: no Python, no printing. Long operations take a [`Progress`] (a callback with
//! `(done, total, stage)` and a cancellation token) and return a typed [`Error`].

pub mod aiff;
pub mod dff;
pub mod dsf;
pub mod dsm;
pub mod error;
pub mod progress;
pub mod wav;

pub use error::{Error, Result};
pub use progress::{CancelToken, Progress};
