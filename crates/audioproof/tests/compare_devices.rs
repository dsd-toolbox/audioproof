//! `audioproof compare-devices`: many converters with the same signals in one table.
#![cfg(feature = "cli")]

use serde_json::Value;
use std::path::Path;
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_audioproof");

/// The built-in modulator as a converter with a command.
fn modulator() -> String {
    format!("'''\"{BIN}\" modulate {{input}} {{output}} {{rate}}'''")
}

fn device(name: &str, more: &str) -> String {
    format!("[[device]]\nname = '{name}'\nclass = 'B'\n{more}\n")
}

fn compare(dir: &Path, suite: &str, args: &[&str]) -> Command {
    let file = dir.join("suite.toml");
    std::fs::write(&file, suite).unwrap();
    let mut c = Command::new(BIN);
    c.arg("compare-devices").arg(file);
    c.args(["--profile", "tiny", "--format", "json"]).args(args);
    c
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn rows(o: &Output) -> Vec<Value> {
    let v: Value = serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}\n{}", text(&o.stdout), text(&o.stderr)));
    v["rows"].as_array().unwrap().clone()
}

fn sinad(row: &Value) -> f64 {
    row["figures"]["sinad"].as_f64().unwrap()
}

#[test]
fn each_converter_stands_beside_the_floor_of_its_own_files() {
    let dir = tempfile::tempdir().unwrap();
    let command = format!("command = {}", modulator());
    let suite = [
        device("broken", "command = 'no-such-program {input} {output}'"),
        device(
            "disc",
            &format!("{command}\nin_rate = 44100\ninput_format = 'pcm16'"),
        ),
        device("fine", &command),
    ]
    .concat();
    let out = dir.path().join("out");
    let o = compare(dir.path(), &suite, &["-o", out.to_str().unwrap()])
        .output()
        .unwrap();
    let rows = rows(&o);
    assert_eq!(o.status.code(), Some(1), "a row is not complete");
    let names: Vec<&str> = rows.iter().map(|r| r["name"].as_str().unwrap()).collect();
    let floor = "floor of the method";
    assert_eq!(names, ["fine", "disc", "broken", floor, floor]);
    let (fine, disc, broken) = (&rows[0], &rows[1], &rows[2]);
    let floor_of = |reads: &str| {
        let own = |r: &&Value| r["floor"] == true && r["reads"] == reads;
        rows.iter().find(own).unwrap()
    };
    for (row, reads) in [(fine, "88.2 kHz pcm32"), (disc, "44.1 kHz pcm16")] {
        // the same modulator on the same samples
        assert_eq!(row["reads"], reads);
        let off = sinad(row) - sinad(floor_of(reads));
        assert!(off.abs() < 1.0, "{reads}: {off}");
        let near = row["at_floor"].as_array().unwrap();
        assert!(near.contains(&"sinad".into()), "{row}");
        assert!(row["level_db"].as_f64().unwrap().abs() < 0.01, "{row}");
        assert_eq!(row["problems"], serde_json::json!([]));
        assert!(row["speed"]["seconds"].as_f64().unwrap() > 0.0);
        if cfg!(target_os = "linux") {
            let mib = row["speed"]["peak_memory_mib"].as_f64().unwrap();
            assert!((1.0..2000.0).contains(&mib), "{mib} MiB");
        }
    }
    // a tone at -9 dBFS rms over the noise of 16 bits with dither
    assert!((84.0..92.0).contains(&sinad(disc)), "{}", sinad(disc));
    assert!(sinad(fine) > 130.0, "{}", sinad(fine));
    assert!(broken["figures"]["sinad"].is_null() && broken["speed"].is_null());
    assert_eq!(broken["problems"].as_array().unwrap().len(), 1, "{broken}");
    let read = |n: &str| std::fs::read_to_string(out.join(n)).unwrap();
    assert_eq!(read("comparison.json"), text(&o.stdout));
    assert_eq!(read("comparison.csv").lines().count(), 6);
    let md = read("comparison.md");
    println!("{md}");
    assert!(md.contains("\nNOT COMPLETE: broken: "), "{md}");
}

#[test]
fn what_cannot_be_compared_is_refused_before_anything_is_measured() {
    let dir = tempfile::tempdir().unwrap();
    let command = "command = 'conv {input} {output}'";
    for (suite, words) in [
        (
            [device("x", command), device("x", command)].concat(),
            "two devices have the name \"x\"",
        ),
        (
            device("x", &format!("{command}\nrates = [5644800]")),
            "rates needs {rate}",
        ),
        (
            device("x", &format!("{command}\nsource = 'dsd64'")),
            "compared as class C",
        ),
    ] {
        let o = compare(dir.path(), &suite, &[]).output().unwrap();
        let err = text(&o.stderr);
        assert_eq!(o.status.code(), Some(1), "{suite}: {err}");
        assert!(err.contains(words) && o.stdout.is_empty(), "{suite}: {err}");
    }
}

/// A `podman` that has one image and starts the program on this machine, and notes how it was called.
#[cfg(unix)]
const FAKE_PODMAN: &str = r#"#!/bin/sh
echo "$*" >> "$FAKE_LOG"
if [ "$1" = image ]; then
    [ "$5" = conv:1 ] && echo sha256:feed && exit 0
    echo "no such image" >&2
    exit 125
fi
[ "$1" = run ] || exit 1
shift
while [ "$1" != --entrypoint ]; do
    [ "$1" = --volume ] && dir=${2%:/work:Z}
    shift
done
prog=$2
shift 3
for a; do
    shift
    case "$a" in /work/*) a=$dir/${a#/work/} ;; esac
    set -- "$@" "$a"
done
exec "$prog" "$@"
"#;

#[cfg(unix)]
fn script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn a_converter_in_a_container_has_no_network_and_is_removed_when_it_hangs() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    script(&bin.join("podman"), FAKE_PODMAN);
    let log = dir.path().join("log");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let run = |suite: &str, args: &[&str]| {
        let _ = std::fs::remove_file(&log);
        let mut c = compare(dir.path(), suite, args);
        let o = c.env("PATH", &path).env("FAKE_LOG", &log).output().unwrap();
        (o, std::fs::read_to_string(&log).unwrap_or_default())
    };
    let boxed = |image: &str, command: &str| {
        device("x", &format!("command = {command}\ncontainer = '{image}'"))
    };

    let (o, calls) = run(&boxed("conv:1", &modulator()), &[]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let row = &rows(&o)[0];
    assert_eq!(row["container"]["image"], "conv:1");
    assert_eq!(row["container"]["id"], "sha256:feed");
    let started: Vec<&str> = calls.lines().filter(|l| l.starts_with("run ")).collect();
    assert!(started.len() > 5, "{calls}");
    for l in started {
        assert!(
            l.contains("--network none")
                && l.contains(" sha256:feed modulate /work/input.wav /work/output.dsf"),
            "{l}"
        );
    }

    let hangs = boxed("conv:1", "'sleep 60'");
    let (o, calls) = run(&hangs, &["--timeout", "1"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stdout).contains("was stopped after 1 s"));
    let name = calls
        .lines()
        .find_map(|l| l.strip_prefix("run --rm --name ")?.split(' ').next())
        .unwrap();
    assert!(calls.contains(&format!("rm --force {name}\n")), "{calls}");

    // an image that is not there is not fetched
    let (o, calls) = run(&boxed("other:1", &modulator()), &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("pull or build it first"));
    assert_eq!(calls.lines().count(), 1, "{calls}");

    // the null test would start the command without its container
    let dsf = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/file.dsf");
    let file = dir.path().join("suite.toml");
    let o = Command::new(BIN)
        .args(["null", dsf, "x", "--suite", file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("the null test runs no containers"));
}

#[cfg(unix)]
#[test]
fn a_converter_that_takes_stereo_only_gets_stereo() {
    let dir = tempfile::tempdir().unwrap();
    let conv = dir.path().join("conv");
    // byte 22 of a WAV file is the number of channels
    let body = format!(
        "#!/bin/sh\n[ $(od -An -tu1 -j22 -N1 \"$1\") = 2 ] || exit 3\nexec \"{BIN}\" modulate \"$1\" \"$2\" 2822400\n"
    );
    script(&conv, &body);
    let command = format!("command = '{} {{input}} {{output}}'", conv.display());
    let o = compare(dir.path(), &device("two", &command), &[])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stdout));
    let row = &rows(&o)[0];
    assert_eq!((&row["name"], &row["channels"]), (&"two".into(), &2.into()));
}

/// The same with every real engine this machine has. The image is this program and its libraries.
#[cfg(target_os = "linux")]
#[test]
fn a_real_container_engine_converts() {
    let output = |c: &mut Command| c.output().ok().filter(|o| o.status.success());
    let dir = tempfile::tempdir().unwrap();
    let image = format!("localhost/audioproof-test:{}", std::process::id());
    for engine in ["podman", "docker"] {
        if output(Command::new(engine).arg("info")).is_none() {
            println!("SKIPPED: {engine} cannot be used here");
            continue;
        }
        std::fs::create_dir_all(dir.path().join("usr/bin")).unwrap();
        std::fs::copy(BIN, dir.path().join("usr/bin/audioproof")).unwrap();
        let libraries = text(&output(Command::new("ldd").arg(BIN)).unwrap().stdout);
        let libraries = libraries
            .split_whitespace()
            .filter_map(|w| w.strip_prefix('/'));
        let tar = dir.path().join("image.tar");
        let mut pack = Command::new("tar");
        pack.arg("-chf").arg(&tar).arg("-C").arg(dir.path());
        pack.args(["usr/bin/audioproof", "-C", "/"]).args(libraries);
        output(&mut pack).unwrap();
        output(Command::new(engine).arg("import").arg(&tar).arg(&image)).unwrap();
        let more = format!(
            "command = 'audioproof modulate {{input}} {{output}} {{rate}}'\ncontainer = '{image}'"
        );
        let suite = format!("[suite]\nengine = '{engine}'\n{}", device("x", &more));
        let o = compare(dir.path(), &suite, &[]).output().unwrap();
        let _ = output(Command::new(engine).args(["rmi", &image]));
        let all = text(&o.stdout) + &text(&o.stderr);
        assert_eq!(o.status.code(), Some(0), "{engine}: {all}");
        println!("{engine}: {}", rows(&o)[0]["speed"]);
        assert!(sinad(&rows(&o)[0]) > 130.0, "{engine}: {all}");
    }
}
