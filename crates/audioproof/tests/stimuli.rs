//! The published list of test signals, and the matrix with and without its optional tools.

use audioproof::control::NoControl;
use audioproof::device::DeviceClass;
use audioproof::stimuli::{collect, judge, parse, render, Table, PUBLISHED};
use std::collections::BTreeSet;

fn published(class: &str) -> Table {
    let mut t = parse(PUBLISHED).unwrap();
    t.retain(|n, _| n.starts_with(class));
    let files = if class.starts_with('A') { 43 } else { 56 };
    assert_eq!(t.len(), files, "{class}");
    t
}

/// The files made here against the list. Other systems have their own `sin`, whose last bit can move a sample of a 32-bit
/// file, so the PCM files are held to the list where it was made and only reported elsewhere.
fn check(klass: DeviceClass) {
    let want = published(&format!("{}/", klass.as_str()));
    let got = collect(klass, 4, &NoControl).unwrap();
    let (ok, lines) = judge(&want, &got, false);
    println!("{}", lines.join("\n"));
    assert!(want.keys().eq(got.keys()), "{lines:?}");
    let home = cfg!(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    ));
    assert!(ok || !home, "{lines:?}");
}

#[test]
fn the_class_a_files_are_those_of_the_list() {
    check(DeviceClass::A);
}

#[test]
fn the_class_b_files_are_those_of_the_list() {
    check(DeviceClass::B);
}

/// The list of version 0.1.4, made by the Python generator: every PCM file of it is there still, byte for byte. Three files have
/// another name now (`polarity_2` to `polarity_4` are `stability` to `stability_3`), so the hashes are compared.
#[test]
fn the_pcm_files_are_those_of_the_python_version() {
    let old = parse(include_str!("data/stimuli-0.1.4.sha256")).unwrap();
    let hashes = |t: &Table| -> BTreeSet<String> {
        let pcm = t.iter().filter(|(n, _)| n.ends_with(".wav"));
        pcm.map(|(_, h)| h.clone()).collect()
    };
    let (old, new) = (hashes(&old), hashes(&parse(PUBLISHED).unwrap()));
    // more now: the tones that show the level of the converter, one for each input rate, the check of the channels, and the 13
    // files of the stress test
    assert_eq!((old.len(), new.len()), (40, 56));
    assert!(old.is_subset(&new));
}

#[test]
fn a_difference_is_judged_by_its_kind() {
    let h = |c: char| c.to_string().repeat(64);
    let list = |rows: &[(&str, char)]| -> Table {
        rows.iter().map(|(n, c)| (n.to_string(), h(*c))).collect()
    };
    let want = list(&[("A/x.dsf", '1'), ("B/p.wav", '2')]);
    assert_eq!(parse(&render(&want)).unwrap(), want);
    assert!(judge(&want, &want, true).0);
    let other_dsd = list(&[("A/x.dsf", '3'), ("B/p.wav", '2')]);
    assert!(judge(&want, &other_dsd, false).0);
    assert!(!judge(&want, &other_dsd, true).0);
    for bad in [
        list(&[("A/x.dsf", '1'), ("B/p.wav", '3')]),
        list(&[("B/p.wav", '2')]),
        list(&[("A/x.dsf", '1'), ("A/y.dsf", '1'), ("B/p.wav", '2')]),
    ] {
        assert!(!judge(&want, &bad, false).0, "{bad:?}");
    }
    let twice = format!("{0}  a.wav\n{0}  a.wav\n", h('1'));
    for bad in ["", "# only a comment\n", "abc  a.wav\n", twice.as_str()] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
}

#[cfg(feature = "cli")]
mod matrix {
    use serde_json::Value;
    use std::path::Path;
    use std::process::Command;

    /// Run `audioproof matrix`; the answer is the status, the table and the rows of the JSON file.
    fn matrix(dir: &Path, args: &[&str]) -> (Option<i32>, String, Value) {
        let json = dir.join("matrix.json");
        let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .arg("matrix")
            .args(args)
            .arg("--out")
            .arg(&json)
            .output()
            .unwrap();
        println!("{}", String::from_utf8_lossy(&o.stderr));
        let table = String::from_utf8(o.stdout).unwrap();
        println!("{table}");
        let v = serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).unwrap();
        (o.status.code(), table, v)
    }

    #[test]
    fn missing_tools_are_named_and_the_rest_is_measured() {
        let tmp = tempfile::tempdir().unwrap();
        let none = tmp.path().join("none");
        let none = none.to_str().unwrap();
        let (code, table, v) = matrix(tmp.path(), &["--sox", none, "--ffmpeg", none]);
        // a row that was asked for and is not there is no pass, however good the others are
        assert_eq!(code, Some(1));
        assert_eq!(table.matches("NOT MEASURED: ").count(), 3, "{table}");
        assert!(table.contains("INCOMPLETE, this is no pass"), "{table}");
        assert_eq!((&v["complete"], &v["errors"]), (&false.into(), &0.into()));
        assert_eq!(v["not_measured"].as_array().unwrap().len(), 3);
        // one of the two left out on purpose: the other one is still missing
        let (code, table, _) = matrix(tmp.path(), &["--without", "sox", "--ffmpeg", none]);
        assert_eq!(code, Some(1));
        assert_eq!(
            (
                table.matches("NOT MEASURED: ").count(),
                table.matches("left out: ").count()
            ),
            (1, 2)
        );
        let (code, table, v) = matrix(
            tmp.path(),
            &["--without", "sox,ffmpeg", "--sox", none, "--ffmpeg", none],
        );
        assert_eq!((code, &v["complete"]), (Some(0), &true.into()));
        assert_eq!(table.matches("left out: ").count(), 3, "{table}");
        let rows = v["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 3, "{v}");
        // IMD: nothing but the noise of the test signal in the windows of the seven products. It changes with the last digit of the
        // input, and so with the system: 48 inputs that differ there by at most one unit read -134.3 dB on average, with a
        // standard deviation of 0.6 dB. The limit is 5 standard deviations above. SINAD and DR(A) moved by 0.5 dB at most.
        for (r, least, imd) in [
            (&rows[0], 135.0, -131.0),
            (&rows[1], 100.0, -100.0),
            (&rows[2], 135.0, -131.0),
        ] {
            let f = |k: &str| r[k].as_f64().unwrap();
            assert!(f("gain_db").abs() < 0.001, "{r}");
            assert!(f("sinad_db") > least && f("sinad_db") < 200.0, "{r}");
            assert!(f("dr_a_db") > least && f("dr_a_db") < 200.0, "{r}");
            assert!(f("imd_db") < imd, "{r}");
        }
        assert_eq!(rows[1]["stimulus"], "5th-order loop");
        assert_eq!(rows[2]["readback"], "built-in");
    }

    /// A decoder that adds `k` times the square of the signal. Two tones of amplitude a then have a product of amplitude k a^2 at
    /// their difference, which is an intermodulation of k a / sqrt(2). One of -125 dB is 6 dB above the limit of the test before.
    #[test]
    fn a_small_intermodulation_is_found() {
        use audioproof::control::{Control, NoControl};
        use audioproof::device::{Device, DeviceClass, DsdOut, ReferenceDevice, Work};
        use audioproof::levels::ref_dbfs;
        struct Square(ReferenceDevice, f64);
        impl Device for Square {
            fn name(&self) -> &str {
                "square"
            }
            fn dsd_rate(&self) -> u32 {
                self.0.dsd_rate()
            }
            fn klass(&self) -> DeviceClass {
                DeviceClass::A
            }
            fn dsd_to_pcm(
                &self,
                d: &DsdOut,
                tag: &str,
                w: &mut Work,
                c: &dyn Control,
            ) -> audioproof::error::Result<(Vec<Vec<f64>>, u32)> {
                let (mut y, fs) = self.0.dsd_to_pcm(d, tag, w, c)?;
                y.iter_mut().flatten().for_each(|v| *v += self.1 * *v * *v);
                Ok((y, fs))
            }
        }
        let a = 0.5 * 10f64.powf(ref_dbfs() / 20.0);
        let k = 10f64.powf(-125.0 / 20.0) * 2f64.sqrt() / a;
        let dev = Square(ReferenceDevice::new_class_a(2_822_400, 352_800), k);
        let tools = audioproof::matrix::Tools {
            without_sox: true,
            without_ffmpeg: true,
            ..Default::default()
        };
        let v = audioproof::matrix::run(&[Box::new(dev)], &tools, &NoControl).unwrap();
        let imd = v["rows"][0]["imd_db"].as_f64().unwrap();
        // the noise of -134.3 dB beside it adds 0.5 dB, and moves by a few tenths
        assert!((imd + 124.5).abs() < 0.8, "{imd}");
    }

    /// Stand-ins for the tools: an ffmpeg that writes a record with a known fault, and two kinds of SoX.
    #[cfg(unix)]
    #[test]
    fn a_tool_is_read_and_a_failure_is_an_error() {
        use audioproof::wav::{write_wav, Subtype};
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a \"b\" c"); // the program's path is one word of the command
        std::fs::create_dir(&dir).unwrap();
        let script = |name: &str, text: &str| {
            let p = dir.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{text}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p.to_str().unwrap().to_string()
        };
        // 1 dB louder than it should be, with a 2nd harmonic at -80 dB (x^2 of a sine of amplitude a gives a^2 / 2)
        let gain = 10f64.powf(1.0 / 20.0);
        for (tag, x) in audioproof::matrix::signals() {
            let top = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let y = x.iter().map(|v| gain * (v + 2e-4 / top * v * v)).collect();
            let p = dir.join(format!("{tag}.wav"));
            write_wav(&p, &[y], audioproof::matrix::IN_RATE, Subtype::Float64).unwrap();
        }
        let ffmpeg = script(
            "ffmpeg",
            "[ \"$1\" = -version ] && exit 0\nfor o; do :; done\n\
             case \"$*\" in *-tone.dff*) t=tone;; *-low.dff*) t=low;; *-pair.dff*) t=pair;; esac\n\
             cp \"$(dirname \"$0\")/$t.wav\" \"$o\"",
        );
        let plain_sox = script("sox", "echo 'AUDIO FILE FORMATS: 8svx aif wav'");
        let (code, table, v) = matrix(tmp.path(), &["--sox", &plain_sox, "--ffmpeg", &ffmpeg]);
        // a SoX that cannot do DSD is a missing tool
        assert_eq!((code, &v["errors"]), (Some(1), &0.into()));
        assert_eq!(table.matches("SoX without DSD").count(), 2, "{table}");
        let r = &v["rows"][3];
        assert_eq!(r["readback"], "ffmpeg", "{v}");
        let near = |k: &str, want: f64, tol: f64| {
            let got = r[k].as_f64().unwrap();
            assert!((got - want).abs() < tol, "{k}: {got} for {want}");
        };
        near("gain_db", 1.0, 0.001);
        near("thd_db", -80.0, 0.05);
        near("sinad_db", 80.0, 0.05);

        let broken = script(
            "broken",
            "[ \"$1\" = --help ] && { echo 'dsf wav'; echo 'sdm* rate'; exit 0; }\necho no luck >&2\nexit 3",
        );
        // `broken` as an ffmpeg does not even print its version
        let (code, table, v) = matrix(tmp.path(), &["--sox", &broken, "--ffmpeg", &broken]);
        assert_eq!(code, Some(1));
        assert_eq!(table.matches("-version fails").count(), 1, "{table}");
        assert_eq!(v["errors"], 2, "{v}");
        assert_eq!(table.matches("no luck").count(), 2, "{table}");
    }
}
