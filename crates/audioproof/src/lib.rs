//! DSD and PCM converter measurement: a port of the Python `dsd-measure` (0.1.4) to Rust.
//!
//! Layout follows the port stages: [`levels`], [`signals`], file I/O ([`dsd`], [`wav`] writer, [`pcm`] streaming WAV and AIFF reader),
//! the reference delta-sigma modulator ([`modulator`]) and the measurement stages. The numbers are
//! checked against vectors recorded from the Python original (the scripts are in the history, at commit `9bf11baa8789`); each module states its tolerance.
#![forbid(unsafe_code)]

pub mod aes17;
pub mod aiff;
pub mod analyse;
pub mod compare_devices;
pub mod content;
pub mod control;
pub mod converter;
pub mod decode;
pub mod decoders;
pub mod device;
pub mod dsd;
pub mod encodefile;
pub mod error;
pub mod fileanalysis;
pub mod filtered;
pub mod flac;
pub mod floor;
pub mod floors;
pub mod gate;
pub mod identical;
pub mod levels;
pub mod listener;
mod look_ahead;
pub mod matrix;
pub mod measure;
mod memory;
pub mod modcheck;
pub mod modulator;
mod noise_table;
pub mod nulltest;
pub mod onebit;
pub mod outformat;
pub mod pcm;
pub mod pcm_stage;
#[cfg(feature = "plots")]
pub mod plots;
pub mod repeat;
pub mod resampler;
pub mod rng;
pub mod signals;
mod split;
pub mod stereo;
pub mod stimuli;
pub mod stress;
pub mod verify;
pub mod verify_encoder;
pub mod voice;
pub mod wav;

pub use error::{Error, Result};
