//! Typed errors.
use std::fmt;

#[derive(Debug)]
pub enum Error {
    /// The file is not of the expected format (bad magic, missing chunk, unusable header).
    Format(String),
    /// The file ends before the header or the data it announces.
    Truncated(String),
    /// An argument is out of range (empty channel list, order 0, mismatched lengths).
    Argument(String),
    /// The caller's cancellation token was set.
    Cancelled,
    Io(std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Format(m) => write!(f, "format error: {m}"),
            Error::Truncated(m) => write!(f, "truncated file: {m}"),
            Error::Argument(m) => write!(f, "bad argument: {m}"),
            Error::Cancelled => write!(f, "cancelled"),
            Error::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
