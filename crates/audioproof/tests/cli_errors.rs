//! Bad command-line values are usage errors (status 2, a message starting `error:`), never a panic.
//! For every command: a bad number (or bad value where the command has no number), a missing file
//! (or a missing required argument where the command takes no file), an unknown option, an empty argument.
//! Runtime failures on unreadable input (status 1) must not panic (status 101) either.
#![cfg(feature = "cli")]

use std::path::Path;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_audioproof");
/// An existing path, so that only the value under test is wrong.
const OK: &str = env!("CARGO_MANIFEST_DIR");
const MISSING: &str = "/nonexistent-audioproof-test/missing.file";

fn run(args: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(BIN)
        .args(args)
        .output()
        .expect("start audioproof");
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
            "identical",
            vec![
                vec!["identical", OK, OK, "--max-shift", "abc"],
                vec!["identical", OK, MISSING],
                vec!["identical", OK, OK, "--bogus"],
                vec!["identical", OK, ""],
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
            "stimuli",
            vec![
                vec!["stimuli", "--jobs", "abc"],
                vec!["stimuli", "--check", MISSING],
                vec!["stimuli", "--write", "x", "--strict-dsd"],
                vec!["stimuli", "--write", ""],
            ],
        ),
        (
            "matrix",
            vec![
                vec!["matrix", "--rate", "abc"],
                vec!["matrix", MISSING],
                vec!["matrix", "--bogus"],
                vec!["matrix", "--decoder", ""],
            ],
        ),
        (
            "resampler",
            vec![
                vec!["resampler", "--reference", "--pairs", "44100:44100"],
                vec!["resampler"],
                vec!["resampler", "--bogus"],
                vec!["resampler", "--command", ""],
            ],
        ),
        (
            "pcm-stage",
            vec![
                vec!["pcm-stage", "--reference", "--rates", "1000"],
                vec!["pcm-stage"],
                vec!["pcm-stage", "--reference", "--target", MISSING],
                vec!["pcm-stage", "--command", ""],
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
            "compare-devices",
            vec![
                vec!["compare-devices", OK, "--sort", "abc"],
                vec!["compare-devices", MISSING],
                vec!["compare-devices", OK, "--bogus"],
                vec!["compare-devices", ""],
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
fn modcheck_refuses_no_floor_for_the_reference_run() {
    assert_usage(&["modcheck", "--reference", "--no-floor"]);
}

/// The reference modulator has no gain, and a DSD64 source cannot be made louder.
#[test]
fn modcheck_refuses_at_loop_where_nothing_can_be_raised() {
    assert_usage(&["modcheck", "--reference", "--at-loop"]);
    assert_usage(&["modcheck", "--compare", OK, OK, "--at-loop"]);
    let (code, err) = run(&[
        "modcheck",
        "--command",
        "x",
        "--source",
        "dsd64",
        "--at-loop",
    ]);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("only PCM files"), "{err}");
}

/// A format is that of the PCM files a converter reads: refused where there are none, or where it cannot hold the signals.
#[test]
fn an_input_format_without_pcm_files_is_refused() {
    let float = ["--input-format", "float64"];
    let with = |args: &[&'static str], more: &[&'static str]| [args, more].concat();
    assert_usage(&with(&["modcheck", "--reference"], &float));
    assert_usage(&with(&["modcheck", "--compare", OK, OK], &float));
    assert_usage(&["modcheck", "--command", "x", "--input-format", "pcm16"]);
    assert_usage(&["quick", "x", "--class", "B", "--input-format", "pcm8"]);
    let command = ["modcheck", "--command", "x"];
    let class_b = "is for a class B converter";
    for (args, why) in [
        (with(&command, &["--source", "dsd64"]), "for the PCM files"),
        (vec!["quick", "x", "--class", "A"], class_b),
        (vec!["measure", "--device", "x", "--class", "C"], class_b),
        (
            vec!["measure", "--device", "x", "--source", "dsd64"],
            class_b,
        ),
    ] {
        let (code, err) = run(&with(&args, &float));
        assert_eq!(code, Some(1), "{args:?}: {err}");
        assert!(err.contains(why), "{args:?}: {err}");
    }
    let (code, err) = run(&with(&command, &["--at-loop", "--input-format", "pcm32"]));
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("--at-loop needs float64"), "{err}");
}

/// The decoder reads what a class B or C converter writes. A class A converter is a decoder itself.
#[test]
fn a_stop_band_without_dsd_to_read_is_refused() {
    let deep = ["--stop-band", "220"];
    assert_usage(&["modcheck", "--reference", "--stop-band", "200"]);
    assert_usage(&["modcheck", "--compare", OK, OK, "--stop-band", "220"]);
    for start in [["quick", "x"], ["measure", "--device=x"]] {
        let (code, err) = run(&[&start[..], &["--class", "A"], &deep].concat());
        assert_eq!(code, Some(1), "{err}");
        assert!(err.contains("--stop-band is for a converter"), "{err}");
    }
}

/// The modulator that looks ahead writes DSD64 for a class A converter, and nothing else.
#[test]
fn a_look_ahead_modulator_with_nothing_to_write_is_refused() {
    assert_usage(&["quick", "x", "--reference-modulator", "best"]);
    let ahead = ["--reference-modulator", "look-ahead"];
    for (more, why) in [
        (&["--class", "B"][..], "is for class A"),
        (&["--class", "C"], "is for class A"),
        (&["--class", "A", "--rate", "5644800"], "is for DSD64"),
        (&["--class", "A", "--rates", "5644800"], "is for DSD64"),
    ] {
        let (code, err) = run(&[&["measure", "--device=x"], more, &ahead].concat());
        assert_eq!(code, Some(1), "{err}");
        assert!(err.contains(why), "{err}");
    }
}

#[test]
fn the_matrix_refuses_an_input_it_does_not_have() {
    assert_usage(&["matrix", "--in-rate", "48000"]);
    assert_usage(&["matrix", "--channels", "3"]);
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
        vec!["compare-devices", j],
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

/// The GitHub Action reads status 1 as a fault of the decoder, so a wrong time limit has to be status 2.
#[test]
fn a_time_limit_that_is_no_time_is_a_usage_error() {
    for limit in ["abc", "", "-1", "0", "nan", "inf", "1e300"] {
        let option = format!("--timeout={limit}");
        let (code, err) = run(&["audio-verify", "--command", "x {input} {output}", &option]);
        assert_eq!(code, Some(2), "{option}: {err}");
        assert!(
            err.starts_with("error:") && err.contains("--timeout"),
            "{option}: {err}"
        );
    }
}

/// Run a suite of reference devices with these names, with the shortest test there is.
fn run_suite(dir: &Path, names: &[&str]) -> (Option<i32>, String) {
    let suite = dir.join("suite.toml");
    let text: String = names
        .iter()
        .map(|n| format!("[[device]]\nname = '{n}'\nadapter = 'reference'\n"))
        .collect();
    std::fs::write(&suite, text).unwrap();
    let (suite, out) = (suite.to_str().unwrap(), dir.join("out"));
    let out = out.to_str().unwrap();
    run(&[
        "run",
        suite,
        "--profile",
        "tiny",
        "--only",
        "polarity",
        "--out",
        out,
    ])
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

/// Every key and option has an effect or is refused with a sentence that names it.
#[test]
fn nothing_in_a_suite_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("suite.toml");
    let out = dir.path().join("out");
    let try_suite = |text: &str| {
        std::fs::write(&file, text).unwrap();
        let args = [
            "run",
            file.to_str().unwrap(),
            "--profile",
            "tiny",
            "--only",
            "polarity",
            "--out",
            out.to_str().unwrap(),
        ];
        run(&args)
    };
    let cli = "name = 'x'\ncommand = 'conv {input} {output}'\n";
    for (device, words) in [
        ("name = 'x'\nadaptor = 'cli'", "there is no key \"adaptor\""),
        ("name = 'x'\nadapter = 'cli'", "needs a command"),
        ("name = 'x'\nadapter = 'import'", "unknown adapter"),
        (
            "name = 'x'\nadapter = 'reference'\ncommand = 'conv'",
            "takes no command",
        ),
        (
            "name = 'x'\ngain_db = 3.0",
            "gain_db is for a converter with a command",
        ),
        (
            "name = 'x'\nversion = 'conv -V'",
            "version is for a converter with a command",
        ),
        (
            "name = 'x'\ntarget_rate = 5644800",
            "target_rate is for class C",
        ),
        (
            "name = 'x'\nclass = 'C'\nrates = [5644800]",
            "rates is for class A and B",
        ),
        (
            "name = 'x'\nclass = 'B'\nout_rate = 88200",
            "out_rate is for",
        ),
        (
            "name = 'x'\ndsd_rate = '2822400'",
            "dsd_rate has to be a rate in Hz",
        ),
        (
            "name = 'x'\ndsd_rate = -1",
            "dsd_rate has to be a rate in Hz",
        ),
        (
            "name = 'x'\nrates = [5644800, 'DSD256']",
            "rates has to be a list",
        ),
        ("name = 'x'\ninput_ext = 'dff'", "input_ext is for"),
        ("name = 5", "name has to be a text"),
    ] {
        let (code, err) = try_suite(&format!("[[device]]\n{device}\n"));
        assert!(
            code == Some(1) && err.contains(words),
            "{device}: {code:?} {err}"
        );
    }
    for (device, words) in [
        ("out_rate = 88200", "out_rate is for"),
        ("class = 'B'\ninput_ext = 'dff'", "input_ext is for"),
        ("source = 'dsd64'", "source = \"dsd64\" is for class B"),
        ("source = 'dsd256'", "source = \"dsd256\" is for class B"),
        (
            "class = 'B'\nsource = 'dsd512'",
            "use pcm, dsd64, dsd128 or dsd256",
        ),
        ("input_ext = 'wav'", "input_ext is dsf or dff"),
        ("in_rate = 44100", "in_rate is for a class B converter"),
        ("input_format = 'pcm16'", "input_format is for a class B"),
        (
            "class = 'B'\ninput_format = 'pcm8'",
            "input_format has to be pcm16, pcm24",
        ),
        ("container = '-v'", "is no name of a container image"),
        (
            "container = 'x'\nversion = 'conv -V'",
            "version is for a command without a container",
        ),
    ] {
        let (code, err) = try_suite(&format!("[[device]]\n{cli}{device}\n"));
        assert!(
            code == Some(1) && err.contains(words),
            "{device}: {code:?} {err}"
        );
    }
    for (head, words) in [
        (
            "[suite]\nprofil = 'full'",
            "[suite]: there is no key \"profil\"",
        ),
        ("[suite]\nin_rate = 'x'", "in_rate has to be a rate"),
        ("[suite]\nengine = 'lxc'", "unknown container engine"),
        ("jobs = 3", "suite file: there is no key \"jobs\""),
    ] {
        let (code, err) = try_suite(&format!(
            "{head}\n[[device]]\nname = 'x'\nadapter = 'reference'\n"
        ));
        assert!(
            code == Some(1) && err.contains(words),
            "{head}: {code:?} {err}"
        );
    }
    assert!(!out.exists(), "a refused suite writes nothing");
    let (code, err) =
        try_suite("[suite]\nname = 'mine'\n[[device]]\nname = 'x'\nadapter = 'reference'\n");
    assert!(code == Some(0) && err.contains("suite mine"), "{err}");
    // a forgotten command is not the built-in device under another name
    let (code, err) = try_suite("[[device]]\nname = 'x'\n");
    assert!(
        code == Some(1) && err.contains("a command is needed"),
        "{err}"
    );
}

/// A DSD rate that cannot be measured, anywhere in the suite, is found before the first device is measured.
#[test]
fn a_rate_that_cannot_be_measured_stops_the_run_first() {
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("suite.toml"), dir.path().join("out"));
    for second in [
        "class = 'A'\ndsd_rate = 3072000",
        "class = 'B'\nrates = [6144000]",
        "class = 'C'\ntarget_rate = 6144000",
    ] {
        let text = format!("[suite]\nprofile = 'tiny'\n[[device]]\nname = 'first'\nadapter = 'reference'\n[[device]]\nname = 'second'\nadapter = 'reference'\n{second}\n");
        std::fs::write(&file, text).unwrap();
        let (code, err) = run(&[
            "run",
            file.to_str().unwrap(),
            "--only",
            "polarity",
            "--out",
            out.to_str().unwrap(),
        ]);
        assert!(
            code == Some(1) && err.contains("multiples of 44.1 kHz"),
            "{second}: {code:?} {err}"
        );
        assert!(!out.exists(), "{second}");
    }
}

/// A version command that fails is no version, and it is asked before anything is measured.
#[test]
fn a_version_command_that_fails_stops_the_run_first() {
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("suite.toml"), dir.path().join("out"));
    let text = format!(
        "[[device]]\nname = 'a'\nadapter = 'reference'\n[[device]]\nname = 'b'\ncommand = 'conv {{input}} {{output}}'\nversion = '''\"{BIN}\" no-such-command'''\n"
    );
    std::fs::write(&file, text).unwrap();
    let args = [
        "run",
        file.to_str().unwrap(),
        "--only",
        "rate_null",
        "--out",
        out.to_str().unwrap(),
    ];
    let (code, err) = run(&args);
    assert!(
        code == Some(1) && err.contains("version command"),
        "{code:?} {err}"
    );
    assert!(!out.exists());
}

/// The keys that need a converter: a whole number for the gain counts, and the version goes into the result.
#[test]
fn gain_and_version_of_a_suite_have_an_effect() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("suite.toml");
    let level = |gain: &str| {
        let out = dir.path().join(format!("out{}", gain.len()));
        let text = format!(
            "[suite]\nprofile = 'tiny'\n[[device]]\nname = 'x'\nclass = 'B'\ncommand = '''\"{BIN}\" modulate {{input}} {{output}} {{rate}}'''\nversion = '''\"{BIN}\" --version'''\n{gain}"
        );
        std::fs::write(&file, text).unwrap();
        let (code, err) = run(&[
            "run",
            file.to_str().unwrap(),
            "--only",
            "levels",
            "--out",
            out.to_str().unwrap(),
        ]);
        assert_eq!(code, Some(0), "{err}");
        let r: serde_json::Value =
            serde_json::from_slice(&std::fs::read(out.join("x/results.json")).unwrap()).unwrap();
        assert_eq!(
            r["device_version"],
            concat!("audioproof ", env!("CARGO_PKG_VERSION"))
        );
        r["metrics"]["gain_error_db"].as_f64().unwrap()
    };
    let moved = level("gain_db = 3\n") - level("");
    assert!((moved - 3.0).abs() < 0.001, "{moved}");
}

#[test]
fn options_without_an_effect_are_refused() {
    let wav = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/content_mono48.wav");
    let dsf = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/file.dsf");
    for (args, words) in [
        (
            vec![
                "measure",
                "--device",
                "reference",
                "--class",
                "B",
                "--out-rate",
                "88200",
            ],
            "--out-rate",
        ),
        (
            vec![
                "measure",
                "--device",
                "reference",
                "--class",
                "A",
                "--target-rate",
                "5644800",
            ],
            "--target-rate",
        ),
        (
            vec![
                "measure",
                "--device",
                "reference",
                "--class",
                "C",
                "--rates",
                "5644800",
            ],
            "--rates",
        ),
        (
            vec![
                "quick",
                "x",
                "--command",
                "conv {input} {output}",
                "--out-rate",
                "88200",
            ],
            "--out-rate",
        ),
        (vec!["null", wav, wav, "--suite", "x.toml"], "--suite"),
        (
            vec!["null", dsf, "reference", "--diff-wav", "x.wav"],
            "--diff-wav",
        ),
    ] {
        let (code, err) = run(&args);
        assert!(
            matches!(code, Some(1) | Some(2)) && err.contains(words),
            "{args:?}: {code:?} {err}"
        );
    }
}

/// A converter that does not start is no pass, whichever command measures it.
#[test]
fn a_program_that_does_not_start_is_a_failed_run() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("r.json");
    let args = [
        "measure",
        "--device",
        "/nonexistent/conv {input} {output}",
        "--class",
        "A",
        "--profile",
        "tiny",
        "--only",
        "levels",
        "--out",
        out.to_str().unwrap(),
    ];
    let (code, err) = run(&args);
    assert_eq!(code, Some(1), "{err}");
}

#[test]
fn a_rate_of_zero_is_refused_not_divided_by() {
    let dsf = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/file.dsf");
    for decoder in ["reference@0", "x=pcm0:conv {input} {output}"] {
        let (code, err) = run(&["null", dsf, decoder]);
        assert!(
            matches!(code, Some(1) | Some(2)) && err.contains("needs a rate in Hz"),
            "{decoder}: {code:?} {err}"
        );
    }
}

#[test]
fn modcheck_compare_refuses_what_it_cannot_compare_with_status_2() {
    for args in [
        vec!["modcheck", "--compare", OK],
        vec!["modcheck", "--compare", OK, MISSING],
        vec!["modcheck", "--compare", OK, OK, "--reference"],
        vec!["modcheck", "--compare", OK, OK, "--command", "x"],
        vec!["modcheck", "--compare", OK, OK, "--stimuli", "x"],
        // options without an effect here
        vec!["modcheck", "--compare", OK, OK, "--rates", "512"],
        vec!["modcheck", "--compare", OK, OK, "--form", "full"],
        vec!["modcheck", "--compare", OK, OK, "--source", "dsd64"],
        vec!["modcheck", "--compare", OK, OK, "--noise-modulation"],
        vec!["modcheck", "--compare", OK, OK, "--in-rate", "88200"],
        vec!["modcheck", "--compare", OK, OK, "-o", "x"],
        vec!["modcheck", "--reference", "--stimuli", "x"],
        vec!["modcheck", "--command", "x", "--stimuli", ""],
        // a folder, and a file that is not JSON
        vec!["modcheck", "--compare", OK, OK],
        vec!["modcheck", "--compare", BIN, BIN],
    ] {
        assert_usage(&args);
    }
}

/// `null --gate` ends with status 1 for a file that is the same but louder, and with 0 when that is allowed.
#[test]
fn the_null_gate_fails_a_louder_file() {
    use audioproof::wav::{write_wav, Subtype};
    let dir = tempfile::tempdir().unwrap();
    let x: Vec<f64> = (0..10 * 44_100)
        .map(|k| 0.3 * (k as f64 * 0.1).sin() + 0.1 * (k as f64 * 0.7).sin())
        .collect();
    let (a, b) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
    write_wav(&a, std::slice::from_ref(&x), 44_100, Subtype::Float64).unwrap();
    write_wav(
        &b,
        &[x.iter().map(|v| v * 1.01).collect()],
        44_100,
        Subtype::Float64,
    )
    .unwrap();
    let (a, b) = (a.to_str().unwrap(), b.to_str().unwrap());
    assert_eq!(run(&["null", a, a, "--gate"]).0, Some(0));
    assert_eq!(run(&["null", a, b]).0, Some(0));
    let (code, err) = run(&["null", a, b, "--gate"]);
    assert!(code == Some(1) && err.contains("gain"), "{code:?} {err}");
    assert_eq!(
        run(&["null", a, b, "--gate", "--max-gain-db", "0.1"]).0,
        Some(0)
    );
    assert_eq!(run(&["null", a, b, "--max-gain-db", "0.1"]).0, Some(2));
    // a limit that is not a number would never be exceeded
    for option in [
        "--max-gain-db",
        "--max-offset-us",
        "--min-depth-db",
        "--max-length-ms",
    ] {
        let (code, err) = run(&["null", a, b, "--gate", option, "nan"]);
        assert!(
            code == Some(1) && err.contains("is no limit"),
            "{option}: {code:?} {err}"
        );
    }
    // half of the file is lost: the rest is the same, the output is not
    let half = dir.path().join("half.wav");
    write_wav(
        &half,
        &[x[..x.len() / 2].to_vec()],
        44_100,
        Subtype::Float64,
    )
    .unwrap();
    let half = half.to_str().unwrap();
    let args = ["null", a, half, "--max-delay", "0.05", "--gate"];
    let (code, err) = run(&args);
    assert!(
        code == Some(1) && err.contains("lengths differ"),
        "{code:?} {err}"
    );
}

/// A converter that writes too little is named with what is missing. It once crashed the whole program, and every other result
/// of the run was lost.
#[cfg(unix)]
#[test]
fn a_converter_that_writes_too_little_is_a_failed_test_not_a_crash() {
    use audioproof::wav::{write_wav, Subtype};
    let dir = tempfile::tempdir().unwrap();
    for samples in [0usize, 1000, 70_000] {
        let (short, out) = (dir.path().join("short.wav"), dir.path().join("r.json"));
        write_wav(&short, &[vec![0.0; samples]], 88_200, Subtype::Pcm16).unwrap();
        let device = format!(
            "sh -c 'cp {} \"$1\"' x {{output}} {{input}}",
            short.display()
        );
        let args = [
            "measure",
            "--device",
            &device,
            "--class",
            "A",
            "--profile",
            "tiny",
            "--only",
            "levels,noise",
            "--out",
            out.to_str().unwrap(),
        ];
        let (code, err) = run(&args);
        assert_eq!(code, Some(1), "{samples}: {err}");
        let r: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
        assert_eq!(r["errors"], serde_json::json!(["levels", "noise"]));
        assert!(
            r["not_run"]["levels"]
                .as_str()
                .unwrap()
                .contains("s of sound where"),
            "{}",
            r["not_run"]
        );
    }
}

/// Asked for by name and not measured is no success; a test that does not exist for the device is named and does no harm.
#[test]
fn a_test_that_was_asked_for_and_could_not_run_is_status_1() {
    let measure = |class: &str, only: &str| {
        let args = [
            "measure",
            "--device",
            "reference",
            "--class",
            class,
            "--profile",
            "tiny",
            "--only",
            only,
            "--out",
            NULL,
        ];
        run(&args)
    };
    let (code, err) = measure("A", "rate_null");
    assert!(
        code == Some(1) && err.contains("nothing was measured"),
        "{code:?} {err}"
    );
    let (code, err) = measure("B", "polarity,alias_tones");
    assert!(
        code == Some(0) && err.contains("alias_tones: class A only"),
        "{code:?} {err}"
    );
}

#[cfg(windows)]
const NULL: &str = "NUL";
#[cfg(not(windows))]
const NULL: &str = "/dev/null";
