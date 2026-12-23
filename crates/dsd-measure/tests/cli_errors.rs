//! Bad command-line values are usage errors (status 2, a message starting `error:`), never a panic.
//! For every command: a bad number (or bad value where the command has no number), a missing file
//! (or a missing required argument where the command takes no file), an unknown option, an empty argument.
//! Runtime failures on unreadable input (status 1) must not panic (status 101) either.
#![cfg(feature = "cli")]

use std::path::Path;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_dsd-measure");
/// An existing path, so that only the value under test is wrong.
const OK: &str = env!("CARGO_MANIFEST_DIR");
const MISSING: &str = "/nonexistent-dsd-measure-test/missing.file";

fn run(args: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(BIN)
        .args(args)
        .output()
        .expect("start dsd-measure");
    (
        o.status.code(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn assert_usage(args: &[&str]) {
    let (code, err) = run(args);
    assert_eq!(code, Some(2), "{args:?}: stderr: {err}");
    assert!(
        err.starts_with("error:"),
        "{args:?}: first line is not a one-line message: {err}"
    );
    assert!(
        !err.contains("panicked") && !err.contains("RUST_BACKTRACE"),
        "{args:?}: panic: {err}"
    );
}

#[test]
fn every_command_rejects_bad_values_with_status_2() {
    let cases: Vec<(&str, Vec<Vec<&str>>)> = vec![
        (
            "versions",
            vec![
                vec!["versions", "5"],
                vec!["versions", MISSING],
                vec!["versions", "--bogus"],
                vec!["versions", ""],
            ],
        ),
        (
            "file",
            vec![
                vec!["file", OK, "--stats=abc"],
                vec!["file", MISSING],
                vec!["file", OK, "--bogus"],
                vec!["file", ""],
            ],
        ),
        (
            "stimulus",
            vec![
                vec!["stimulus", "--out", "x.dsf", "--seconds", "abc"],
                vec!["stimulus"],
                vec!["stimulus", "--out", "x.dsf", "--bogus"],
                vec!["stimulus", "--out", ""],
            ],
        ),
        (
            "modulate",
            vec![
                vec!["modulate", OK, "o.dsf", "abc"],
                vec!["modulate", MISSING, "o.dsf"],
                vec!["modulate", OK, "o.dsf", "--bogus"],
                vec!["modulate", "", "o.dsf"],
            ],
        ),
        (
            "measure",
            vec![
                vec!["measure", "--device", "reference", "--rate", "abc"],
                vec!["measure"],
                vec!["measure", "--device", "reference", "--bogus"],
                vec!["measure", "--device", ""],
            ],
        ),
        (
            "quick",
            vec![
                vec!["quick", "reference", "--rate", "abc"],
                vec!["quick"],
                vec!["quick", "reference", "--bogus"],
                vec!["quick", ""],
            ],
        ),
        (
            "run",
            vec![
                vec!["run", OK, "--profile", "abc"],
                vec!["run", MISSING],
                vec!["run", OK, "--bogus"],
                vec!["run", ""],
            ],
        ),
        (
            "null",
            vec![
                vec!["null", OK, OK, "--trim-start", "abc"],
                vec!["null", MISSING, OK],
                vec!["null", OK, OK, "--bogus"],
                vec!["null", "", OK],
            ],
        ),
        (
            "modcheck",
            vec![
                vec!["modcheck", "--in-rate", "abc"],
                vec!["modcheck", "--command", "x", "--reference"],
                vec!["modcheck", "--bogus"],
                vec!["modcheck", "--command", ""],
            ],
        ),
        (
            "gate",
            vec![
                vec!["gate", OK, OK, "--scale", "abc"],
                vec!["gate", MISSING, OK],
                vec!["gate", OK, OK, "--bogus"],
                vec!["gate", "", OK],
            ],
        ),
        (
            "compare",
            vec![
                vec!["compare", OK],
                vec!["compare", MISSING, OK],
                vec!["compare", OK, OK, "--bogus"],
                vec!["compare", "", OK],
            ],
        ),
        (
            "--repeat",
            vec![
                vec!["quick", "reference", "--repeat", "0"],
                vec!["quick", "reference", "--repeat", "7"],
                vec!["measure", "--device", "reference", "--repeat", "abc"],
                vec!["run", OK, "--repeat", "-8"],
            ],
        ),
        (
            "dr",
            vec![
                vec!["dr", OK, "--stats=abc"],
                vec!["dr", MISSING],
                vec!["dr", OK, "--bogus"],
                vec!["dr", ""],
            ],
        ),
    ];
    for (cmd, list) in cases {
        assert_eq!(list.len(), 4, "{cmd}: four cases");
        for args in list {
            assert_usage(&args);
        }
    }
}

#[test]
fn unreadable_input_is_an_error_not_a_panic() {
    let dir = std::env::temp_dir().join(format!("dsdm-cli-errors-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let junk = dir.join("junk.wav");
    std::fs::write(&junk, b"this is not an audio file").unwrap();
    let empty = dir.join("empty.dsf");
    std::fs::write(&empty, b"").unwrap();
    let out = dir.join("out.dsf");
    let (j, e, o) = (
        junk.to_str().unwrap(),
        empty.to_str().unwrap(),
        out.to_str().unwrap(),
    );
    let cases: Vec<Vec<&str>> = vec![
        vec!["file", j],
        vec!["file", e],
        vec!["file", dir.to_str().unwrap()],
        vec!["dr", j],
        vec!["dr", e],
        vec!["modulate", j, o],
        vec!["modulate", e, o],
        vec!["null", j, e],
        vec!["run", j],
        vec!["gate", j, e],
        vec!["compare", j, e],
    ];
    for args in cases {
        let (code, err) = run(&args);
        assert!(
            matches!(code, Some(1) | Some(2)),
            "{args:?}: status {code:?}: {err}"
        );
        assert!(!err.contains("panicked"), "{args:?}: panic: {err}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// Run a suite of reference devices with these names; `--only none` names no test, so nothing is measured.
fn run_suite(dir: &Path, names: &[&str]) -> (Option<i32>, String) {
    let suite = dir.join("suite.toml");
    let text: String = names
        .iter()
        .map(|n| format!("[[device]]\nname = '{n}'\n"))
        .collect();
    std::fs::write(&suite, text).unwrap();
    let (suite, out) = (suite.to_str().unwrap(), dir.join("out"));
    let out = out.to_str().unwrap();
    run(&["run", suite, "--only", "none", "--out", out])
}

fn entries(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    v.sort();
    v
}

#[test]
fn a_device_name_cannot_leave_the_output_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("suite");
    std::fs::create_dir(&dir).unwrap();
    let absolute = tmp.path().join("abs");
    let absolute = absolute.to_str().unwrap();
    let (code, err) = run_suite(&dir, &["../x", absolute, "..", "My DAC_2-é"]);
    assert_eq!(code, Some(0), "{err}");
    // letters, digits, - and _ stay, every other character becomes -
    let mut want = vec![
        "---x".to_string(),
        absolute.replace(|c: char| !c.is_alphanumeric() && c != '-' && c != '_', "-"),
        "--".to_string(),
        "My-DAC_2-é".to_string(),
    ];
    want.sort();
    let out = dir.join("out");
    assert_eq!(entries(&out), want);
    for folder in &want {
        assert!(out.join(folder).join("results.json").is_file(), "{folder}");
    }
    assert_eq!(entries(&dir), ["out", "suite.toml"]);
    assert_eq!(entries(tmp.path()), ["suite"]);
}

#[test]
fn two_names_for_one_folder_are_refused_before_anything_is_written() {
    let tmp = tempfile::tempdir().unwrap();
    let (code, err) = run_suite(tmp.path(), &["a b", "a/b"]);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains(r#""a b" and "a/b""#), "{err}");
    assert!(err.contains(r#"folder "a-b""#), "{err}");
    assert_eq!(entries(tmp.path()), ["suite.toml"]);
    // one folder on Windows and macOS, which do not tell capitals from small letters
    let (code, err) = run_suite(tmp.path(), &["DAC", "dac"]);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains(r#""DAC" and "dac""#), "{err}");
    assert_eq!(entries(tmp.path()), ["suite.toml"]);
}
