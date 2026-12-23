//! Analyse one DSF or DFF file and print the JSON result.
//!
//! Shows the three things an app shell needs: a progress callback, a cancel token that another
//! thread can set, and the result as `serde_json::Value`.
//!
//! ```text
//! cargo run --example analyse_file -- tests/data/file.dsf
//! ```
//!
//! Progress goes to stderr, JSON to stdout. Ctrl-C is not handled here; a real app calls
//! `flag.cancel()` from its UI thread.

use std::path::Path;
use std::sync::Arc;

use dsd_measure::control::Flag;
use dsd_measure::fileanalysis::analyse_file;

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: analyse_file FILE.dsf|FILE.dff");
        std::process::exit(2);
    };

    // One Flag per run: the app keeps the Arc, the worker borrows it as `&dyn Control`.
    let mut flag = Flag::new();
    flag.on_progress = Some(Box::new(|fraction, text| {
        eprintln!("{:5.1} %  {}", fraction * 100.0, text);
    }));
    let flag = Arc::new(flag);

    // The analysis blocks, so it runs on a worker thread; the UI thread could call `flag.cancel()`.
    let worker = {
        let flag = Arc::clone(&flag);
        std::thread::spawn(move || analyse_file(Path::new(&path), &*flag, true, None))
    };

    match worker.join().expect("worker panicked") {
        Ok(json) => println!("{}", serde_json::to_string_pretty(&json).expect("JSON")),
        Err(dsd_measure::Error::Cancelled) => {
            eprintln!("cancelled");
            std::process::exit(130);
        }
        Err(e) => {
            // The message is fit to show to a user.
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
