//! `modcheck --stimuli` and `--compare`: are the bits of two runs, or of two machines, the same?
#![cfg(feature = "cli")]

use audioproof::modcheck::compare;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

fn modcheck(args: &[&str]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
        .arg("modcheck")
        .args(args)
        .output()
        .unwrap();
    let text = [o.stdout, o.stderr].concat();
    (o.status.code(), String::from_utf8_lossy(&text).into_owned())
}

fn result(rate: u32, hashes: Value) -> Value {
    json!({"rates": [{"rate": rate, "hashes": hashes}]})
}

#[test]
fn compare_counts_only_what_had_the_same_input() {
    let a = result(
        22_579_200,
        json!({"x": {"input": "1", "output": "a"}, "y": {"input": "2", "output": "b"}}),
    );
    let c = compare(&a, &a).unwrap();
    assert_eq!((c.same, c.different, c.not_compared), (2, 0, 0));
    assert_eq!(c.verdict(), Some(true));

    // one differs, also when another could not be compared
    let b = result(
        22_579_200,
        json!({"x": {"input": "1", "output": "z"}, "y": {"input": "9", "output": "b"}}),
    );
    let c = compare(&a, &b).unwrap();
    assert_eq!((c.same, c.different, c.not_compared), (0, 1, 1));
    assert_eq!(c.verdict(), Some(false));

    // a signal in one result only, an unknown input, another rate, no signal: never "all the same"
    for (b, counts) in [
        (
            result(22_579_200, json!({"x": {"input": "1", "output": "a"}})),
            (1, 0, 1),
        ),
        (
            result(
                22_579_200,
                json!({"x": {"input": "1", "output": "a"}, "y": {"output": "b"}}),
            ),
            (1, 0, 1),
        ),
        (
            result(45_158_400, json!({"x": {"input": "1", "output": "a"}})),
            (0, 0, 3),
        ),
    ] {
        let c = compare(&a, &b).unwrap();
        assert_eq!((c.same, c.different, c.not_compared), counts, "{b}");
        assert_eq!(c.verdict(), None, "{b}");
    }
    let none = json!({"rates": []});
    assert_eq!(compare(&none, &none).unwrap().verdict(), None);
    assert!(compare(&a, &json!({"pass": true})).is_err());
}

/// A converter that fails the same way on both machines gave nothing to compare.
#[test]
fn a_signal_without_an_output_is_never_the_same() {
    let good = json!({"x": {"input": "1", "output": "a"}, "y": {"input": "2", "output": "b"}});
    let failed = json!({"x": {"input": "1", "output": null}, "y": {"input": "2", "output": null}});
    let one = json!({"x": {"input": "1", "output": "a"}, "y": {"input": "2", "output": null}});
    let two_rates = |h: &Value| json!({"rates": [{"rate": 22_579_200, "hashes": good}, {"rate": 45_158_400, "hashes": h}]});
    for (a, b, counts, note) in [
        (
            two_rates(&failed),
            two_rates(&failed),
            (2, 0, 2),
            "DSD1024 x: not compared, no output in either result",
        ),
        (
            two_rates(&one),
            two_rates(&one),
            (3, 0, 1),
            "DSD1024 y: not compared, no output in either result",
        ),
        (
            two_rates(&good),
            two_rates(&one),
            (3, 0, 1),
            "DSD1024 y: not compared, no output in one result",
        ),
    ] {
        let c = compare(&a, &b).unwrap();
        assert_eq!((c.same, c.different, c.not_compared), counts, "{b}");
        assert_eq!(c.verdict(), None, "{b}");
        assert!(c.notes.iter().any(|n| n == note), "{:?}", c.notes);
    }
    // an entry without the word "output" is not a result
    let bad = result(22_579_200, json!({"x": {"input": "1"}}));
    assert!(compare(&bad, &bad).is_err());
}

/// A command that fails leaves every signal in the result, and two such results are not "all the same".
#[cfg(unix)]
#[test]
fn two_failed_runs_do_not_compare_as_identical() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let (code, text) = modcheck(&[
        "--command",
        "false",
        "--rates",
        "64",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert_eq!(code, Some(1), "{text}");
    let r = out.join("modcheck.json");
    let r = r.to_str().unwrap();
    let (code, text) = modcheck(&["--compare", r, r]);
    assert_eq!(code, Some(2), "{text}");
    assert!(
        text.contains("0 outputs identical, 0 different, 10 not compared"),
        "{text}"
    );
}

/// The recorded input hash must be that of the file the command was given at every rate.
#[cfg(unix)]
#[test]
fn a_command_that_changes_its_input_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let (code, text) = modcheck(&[
        "--command",
        "cp /dev/null {input}",
        "--rates",
        "64",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert_eq!(code, Some(1), "{text}");
    let text = std::fs::read_to_string(out.join("modcheck.json")).unwrap();
    assert!(
        text.contains("the command changed its input file"),
        "{text}"
    );
}

/// The two-machine check of docs/high-rates.md. The command is a copy: with a DSD64 source it gives a DSD64 file back.
#[cfg(unix)]
#[test]
fn two_runs_with_the_same_input_files_compare_as_identical() {
    let tmp = tempfile::tempdir().unwrap();
    let path = |n: &str| tmp.path().join(n).to_string_lossy().into_owned();
    let run = |out: &str| {
        let (stim, out) = (path("stimuli"), path(out));
        modcheck(&[
            "--command",
            "cp {input} {output}",
            "--source",
            "dsd64",
            "--rates",
            "64",
            "--stimuli",
            &stim,
            "-o",
            &out,
        ])
    };
    let (_, text) = run("a");
    let kept = tmp.path().join("stimuli").join("tone_0-88200-dsd64.dsf");
    assert!(kept.exists(), "{text}");
    let before = std::fs::metadata(&kept).unwrap().modified().unwrap();
    run("b");
    assert_eq!(
        before,
        std::fs::metadata(&kept).unwrap().modified().unwrap(),
        "the kept file is used, not written again"
    );
    let (a, b) = (path("a/modcheck.json"), path("b/modcheck.json"));
    let (code, text) = modcheck(&["--compare", &a, &b]);
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.contains("10 outputs identical, 0 different, 0 not compared"),
        "{text}"
    );

    // other bits for the same input
    let mut r: Value = serde_json::from_str(&std::fs::read_to_string(&b).unwrap()).unwrap();
    r["rates"][0]["hashes"]["tone_0"]["output"] = json!("0");
    std::fs::write(&b, r.to_string()).unwrap();
    let (code, text) = modcheck(&["--compare", &a, &b]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("DSD64 tone_0: DIFFERENT bits"), "{text}");
}

/// Of a kept DSD64 file the format is checked, not only the size.
#[cfg(unix)]
#[test]
fn a_kept_dsd64_file_with_another_header_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let path = |n: &str| tmp.path().join(n).to_string_lossy().into_owned();
    let (stim, out) = (path("stimuli"), path("out"));
    let run = || {
        modcheck(&[
            "--command",
            "false",
            "--source",
            "dsd64",
            "--rates",
            "64",
            "--stimuli",
            &stim,
            "-o",
            &out,
        ])
    };
    let refusal = "is not the input this run needs";
    let (_, text) = run();
    assert!(!text.contains(refusal), "{text}");
    let file = Path::new(&stim).join("tone_0-88200-dsd64.dsf");
    let mut bytes = std::fs::read(&file).unwrap();
    // the sample rate in the fmt chunk of a DSF file: DSD128 instead of DSD64
    assert_eq!(bytes[56..60], 2_822_400u32.to_le_bytes());
    bytes[56..60].copy_from_slice(&5_644_800u32.to_le_bytes());
    std::fs::write(&file, bytes).unwrap();
    let (code, text) = run();
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains(refusal), "{text}");
}

/// A kept file that is not the signal of this run is refused, not measured.
#[cfg(unix)]
#[test]
fn a_wrong_kept_input_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let stim = tmp.path().join("stimuli");
    let run = |stim: &Path| {
        modcheck(&[
            "--command",
            "false",
            "--rates",
            "64",
            "--stimuli",
            stim.to_str().unwrap(),
            "-o",
            tmp.path().join("out").to_str().unwrap(),
        ])
    };
    refuses_a_changed_file(&stim, &run);
}

/// The same for the 64-bit float files of `--at-loop`, and a folder with files of the other kind is refused too.
#[cfg(unix)]
#[test]
fn a_wrong_kept_float_input_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let stim = tmp.path().join("stimuli");
    let run = |stim: &Path, more: &[&str]| {
        let out = tmp.path().join("out");
        let mut args = vec!["--command", "false", "--rates", "64", "--stimuli"];
        args.extend([stim.to_str().unwrap(), "-o", out.to_str().unwrap()]);
        args.extend(more);
        modcheck(&args)
    };
    let raised = |stim: &Path| run(stim, &["--at-loop", "--gain-db", "6.0206"]);
    refuses_a_changed_file(&stim, &raised);
    let whole_numbers = tmp.path().join("whole");
    run(&whole_numbers, &[]);
    let (code, text) = raised(&whole_numbers);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("is not the input this run needs"), "{text}");
}

#[cfg(unix)]
fn refuses_a_changed_file(stim: &Path, run: &dyn Fn(&Path) -> (Option<i32>, String)) {
    // the command fails, the input files are there all the same, and a second run accepts them
    let refusal = "is not the input this run needs";
    for _ in 0..2 {
        let (code, text) = run(stim);
        assert_eq!(code, Some(1), "{text}");
        assert!(!text.contains(refusal), "{text}");
    }
    let file = stim.join("tone_0-88200.wav");
    let mut bytes = std::fs::read(&file).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle..middle + 400].fill(0x55);
    std::fs::write(&file, bytes).unwrap();
    let (code, text) = run(stim);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains(refusal), "{text}");
}
