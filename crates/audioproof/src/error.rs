//! Errors.

use std::fmt;

/// Everything that can go wrong reading a file or running a measurement.
#[derive(Debug)]
pub enum Error {
    /// A file could not be read or written.
    Io(std::io::Error),
    /// A file is not what its name says, or its header is unusable.
    Format(String),
    /// A request that cannot be met (bad rate ratio, bad option).
    Invalid(String),
    /// The converter does not take one channel, and it does take two: measure it with two.
    StereoOnly(String),
    /// The caller cancelled the run.
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Format(s) | Error::Invalid(s) | Error::StereoOnly(s) => write!(f, "{s}"),
            Error::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
