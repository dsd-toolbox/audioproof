//! Generic signal-processing routines matched to the numbers of `scipy.signal` and `numpy`.
//!
//! No DSD specifics live here. Each function documents the scipy function it mirrors and the
//! tolerance against it, measured by `tests/oracle.rs` on vectors recorded from numpy 2.5.5 and
//! scipy 1.18.1 (the scripts are in the history, at commit `9bf11baa8789`).
//!
//! Tolerance vocabulary used in the docs: "bit-identical" (every bit equal in the recorded
//! cases), "N ulp" (at most N units in the last place per element) and "rel X" (largest absolute
//! error divided by the largest absolute value of the array).
#![forbid(unsafe_code)]

pub mod conv;
pub mod fft;
pub mod fir;
pub mod fminbound;
pub mod iir;
pub mod linalg;
pub mod ndimage;
pub mod peaks;
pub mod resample;
pub mod special;
pub mod spectral;
pub mod window;

pub use num_complex::Complex64;
