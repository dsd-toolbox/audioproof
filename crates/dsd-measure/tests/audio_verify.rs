//! The audio-verify command: a right decoder passes, a wrong one and a crashing one are caught. The program's own reference
//! reader (`flac-decode`) is the right decoder; a shell line around it makes the wrong ones.

use dsd_measure::control::NoControl;
use dsd_measure::verify::{self, VerifyOptions};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const ME: &str = env!("CARGO_BIN_EXE_dsd-measure");

fn verify(out: &Path, command: &str, more: &[&str]) -> (Option<i32>, serde_json::Value, String) {
    let o = Command::new(ME)
        .args(["audio-verify", "--command", command])
        .args(["--corrupt-per-file", "4", "-o", out.to_str().unwrap()])
        .args(more)
        .output()
        .unwrap();
    let r = std::fs::read(out.join("report.json")).unwrap_or(b"null".to_vec());
    let text =
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    (o.status.code(), serde_json::from_slice(&r).unwrap(), text)
}

/// Settings for the valid files and their cut ends alone: seven cases for each small file.
fn options(out: &Path, command: String) -> VerifyOptions {
    VerifyOptions {
        command,
        out: out.to_path_buf(),
        corpus: None,
        fuzz: 0,
        seed: 0,
        corrupt_per_file: 0,
        timeout: Duration::from_secs(60),
    }
}

#[test]
fn the_reference_reader_passes_its_own_check() {
    let d = tempfile::tempdir().unwrap();
    // the quotes keep a path with spaces, or with the backslashes of Windows, in one piece
    let (code, r, text) = verify(
        d.path(),
        &format!("'{ME}' flac-decode {{input}} {{output}}"),
        &["--fuzz", "40"],
    );
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(
        (&r["result"], &r["failed"]),
        (&"pass".into(), &0.into()),
        "{r}"
    );
    assert!(r["cases"].as_u64().unwrap() > 400, "{r}");
    assert!(r["damaged_rejected_by_both"].as_u64().unwrap() > 300, "{r}");
    assert_eq!(r["damaged_accepted_by_command_only"], 0);
}

#[test]
fn a_check_that_cannot_run_ends_with_status_2() {
    let d = tempfile::tempdir().unwrap();
    let run = |c: &str, more: &[&str]| verify(d.path(), c, more).0;
    assert_eq!(run("decoder {input}", &[]), Some(2));
    assert_eq!(run("/nonexistent/decoder {input} {output}", &[]), Some(2));
    let empty = d.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let c = format!("'{ME}' flac-decode {{input}} {{output}}");
    assert_eq!(run(&c, &["--corpus", empty.to_str().unwrap()]), Some(2));
    assert_eq!(run(&c, &["--codec", "opus"]), Some(2));
}

#[test]
fn the_files_of_a_folder_are_checked_too() {
    let d = tempfile::tempdir().unwrap();
    let folder = d.path().join("corpus");
    std::fs::create_dir(&folder).unwrap();
    let good = verify::corpus().swap_remove(0).1;
    std::fs::write(folder.join("one.flac"), &good).unwrap();
    std::fs::write(folder.join("TWO.FLAC"), &good).unwrap();
    std::fs::write(folder.join("notes.txt"), "no sound").unwrap();
    let mut opts = options(
        &d.path().join("out"),
        format!("'{ME}' flac-decode {{input}} {{output}}"),
    );
    let alone = verify::run(&opts, &NoControl).unwrap();
    opts.corpus = Some(folder.clone());
    let more = verify::run(&opts, &NoControl).unwrap();
    assert_eq!(alone["result"], "pass");
    assert_eq!(more["result"], "pass");
    let cases = |r: &serde_json::Value| r["cases"].as_u64().unwrap();
    assert_eq!(cases(&more), cases(&alone) + 2 * 7);

    // a damaged file in the folder is a fault of the folder, and the check does not pass over it
    std::fs::write(folder.join("broken.flac"), &good[..good.len() / 2]).unwrap();
    let r = verify::run(&opts, &NoControl).unwrap();
    assert_eq!(r["result"], "fail");
    assert_eq!(r["failed"], 1);
    let f = &r["failures"][0];
    assert_eq!(f["case"], "broken.flac");
    assert_eq!(f["kind"], "reference-error");
}

#[cfg(unix)]
mod faults {
    use super::*;
    use dsd_measure::control::Flag;
    use dsd_measure::Error;

    fn wrong(line: &str) -> (Option<i32>, serde_json::Value) {
        let d = tempfile::tempdir().unwrap();
        let c = format!("sh -c '{line}' {ME} {{input}} {{output}}");
        let (code, r, _) = verify(d.path(), &c, &["--fuzz", "0"]);
        let f = d
            .path()
            .join(r["failures"][0]["file"].as_str().unwrap_or("none"));
        assert!(f.is_file(), "the failing file is kept: {r}");
        (code, r)
    }

    #[test]
    fn one_wrong_sample_is_found_with_its_place() {
        // byte 44 + 100: sample 100 of the first file, which is mono and has 8 bits
        let (code, r) = wrong(
            r#""$0" flac-decode "$1" "$2" || exit 1; printf "\\001" | dd of="$2" bs=1 seek=144 conv=notrunc 2>/dev/null"#,
        );
        assert_eq!(code, Some(1));
        let f = &r["failures"][0];
        assert_eq!(f["kind"], "mismatch");
        let text = f["detail"].as_str().unwrap();
        assert!(text.contains("channel 0, sample 100: got -127"), "{text}");
        assert!(text.contains("(1 samples differ)"), "{text}");
    }

    #[test]
    fn a_crash_on_a_damaged_file_is_found() {
        // KILL and not SEGV: a segmentation fault makes the system write a memory dump, here some hundred in a row. On GitHub's
        // Linux machines that took minutes, and the machines were shut down soon after.
        let (code, r) = wrong(r#""$0" flac-decode "$1" "$2" 2>/dev/null || kill -KILL $$"#);
        assert_eq!(code, Some(1));
        let all = r["failures"].as_array().unwrap();
        assert!(all.iter().all(|f| f["kind"] == "crash"), "{r}");
        assert!(
            all[0]["detail"].as_str().unwrap().contains("signal 9"),
            "{r}"
        );
    }

    #[test]
    fn a_decoder_that_hangs_is_stopped() {
        let d = tempfile::tempdir().unwrap();
        let (code, r, _) = verify(
            d.path(),
            "sh -c 'exec sleep 30' x {input} {output}",
            &["--timeout", "0.02", "--fuzz", "0"],
        );
        assert_eq!(code, Some(1));
        let f = &r["failures"][0];
        assert_eq!(f["kind"], "crash");
        assert!(
            f["detail"].as_str().unwrap().contains("no result within"),
            "{f}"
        );
        assert_eq!(r["every_valid_file_failed"], true);
    }

    #[test]
    fn a_decoder_that_refuses_a_valid_file_fails() {
        let (code, r) = wrong(r#"exit 3 # "$0" "$1" "$2""#);
        assert_eq!(code, Some(1));
        assert_eq!(r["failures"][0]["kind"], "rejected-valid");
    }

    #[test]
    fn the_output_of_the_file_before_does_not_count() {
        // decodes the first file, then says "done" without writing anything
        let d = tempfile::tempdir().unwrap();
        let mark = d.path().join("mark");
        let c = format!(
            r#"sh -c 'test -e {0} && exit 0; : > {0}; "$0" flac-decode "$1" "$2"' {ME} {{input}} {{output}}"#,
            mark.display()
        );
        let r = verify::run(&options(d.path(), c), &NoControl).unwrap();
        assert_eq!(r["result"], "fail");
        assert_eq!(r["failed"], verify::corpus().len() - 1);
        assert_eq!(r["every_valid_file_failed"], false);
        assert_eq!(r["damaged_accepted_by_command_only"], 0);
        let all = r["failures"].as_array().unwrap();
        assert!(all.iter().all(|f| f["kind"] == "rejected-valid"), "{r}");
    }

    #[test]
    fn output_for_a_damaged_file_is_counted_and_not_failed() {
        let d = tempfile::tempdir().unwrap();
        let (flac, wav) = (d.path().join("a.flac"), d.path().join("a.wav"));
        std::fs::write(&flac, &verify::corpus()[0].1).unwrap();
        verify::decode_to_wav(&flac, &wav).unwrap();
        let c = format!(
            r#"sh -c '"$0" flac-decode "$1" "$2" 2>/dev/null || cp {} "$2"' {ME} {{input}} {{output}}"#,
            wav.display()
        );
        let r = verify::run(&options(d.path(), c), &NoControl).unwrap();
        assert_eq!(r["result"], "pass", "{r}");
        let damaged = r["cases"].as_u64().unwrap() - verify::corpus().len() as u64;
        assert!(damaged > 200, "{r}");
        assert_eq!(r["damaged_accepted_by_command_only"], damaged);
        assert_eq!(r["damaged_rejected_by_both"], 0);
    }

    #[test]
    fn every_failure_is_counted_and_the_first_hundred_are_kept() {
        let d = tempfile::tempdir().unwrap();
        let c = "sh -c 'kill -KILL $$' x {input} {output}".to_string();
        let r = verify::run(&options(d.path(), c), &NoControl).unwrap();
        assert!(r["cases"].as_u64().unwrap() > 300, "{r}");
        assert_eq!(r["failed"], r["cases"]);
        assert_eq!(r["passed"], 0);
        let kept = r["failures"].as_array().unwrap();
        assert_eq!(kept.len(), 100);
        let files = std::fs::read_dir(d.path().join("failures")).unwrap();
        assert_eq!(files.count(), 100);
        // each kept file is the one that was decoded; the valid files come first
        for (f, (name, bytes)) in kept.iter().zip(verify::corpus()) {
            assert_eq!(f["case"], name);
            let file = d.path().join(f["file"].as_str().unwrap());
            assert!(std::fs::read(file).unwrap() == bytes, "{name}");
        }
    }

    #[test]
    fn a_cancelled_check_stops_the_decoder_and_writes_no_report() {
        let d = tempfile::tempdir().unwrap();
        let c = "sh -c 'exec sleep 30' x {input} {output}".to_string();
        let flag = Flag::new();
        flag.cancel();
        // the short time limit only ends this test soon should cancelling ever have no effect
        let mut opts = options(d.path(), c);
        opts.timeout = Duration::from_millis(50);
        let r = verify::run(&opts, &flag);
        assert!(matches!(r, Err(Error::Cancelled)));
        assert!(!d.path().join("report.json").exists());
    }
}

/// Two fuzz inputs that reach places no other seed does; they are here because the bytes read as text to Git.
#[test]
fn a_header_with_nothing_behind_it_is_refused() {
    for tail in [[0x80, 0x01, 0x60, 0x91], [0xad, 0x09, 0x6f, 0x09]] {
        let file = [b"fLaC".as_slice(), &tail].concat();
        assert!(dsd_measure::flac::read(&file).is_err(), "{tail:02x?}");
    }
}
