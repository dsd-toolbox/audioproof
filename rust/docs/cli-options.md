# Rust command line against the Python command line

Compared on 20 Dec 2026 from the clap definitions in `crates/dsd-measure/src/main.rs` and the argparse definitions in `src/dsd_measure/cli.py` on `main`. Only differences are listed; an option not named here has the same name, short flag and meaning in both.

## Errors

Every command of the Rust CLI treats a bad value as a usage error: status 2 and a message starting `error:` (clap adds a usage line after it), never a panic. Tests: `crates/dsd-measure/tests/cli_errors.rs` (four cases per command: bad number or bad value, missing file or missing required argument, unknown option, empty argument; plus unreadable input, which ends with status 1 and no panic). Input paths (`file`, `dr`, `modulate`, `run`, `null`, `gate`) are checked to exist when the command line is read, and an empty text value (`--out ""`, `--device ""`, `--command ""`) is refused.

`run` names a device's folder as the Python tool does: every character of the device name but letters, digits, `-` and `_` becomes `-`. Two devices whose names give the same folder are refused (status 1) before anything is measured. Rust also counts some combining marks and symbols (such as Ⓐ) as letters, which Python does not, so a name with them can give another folder name; it still stays in the output folder.

## Differences

| Command | In Python only | In Rust only | Different |
|---|---|---|---|
| (all) | `-v/--verbose`, `-j/--jobs`, `--no-cache`, `--plan` on `run` and `quick` | `--stats` (any command) | Short flags in Rust: `-o` only |
| `run` | `--plan`, `-v`, `-j`, `--no-cache` | | `--only` is one comma-separated value in Rust, a list (`--only A B`) in Python; `--profile` also takes `tiny` in Rust |
| `quick` | `--args`, `--plan`, `-v`, `-j`, `--no-cache` | `--rate`, `--out-rate`, `--target-rate`, `--in-rate` | `--profile` also takes `tiny` in Rust |
| `null` | `--source`, `--device`, `--suite`, `--out-dir`, `--rate`, `--channels`, `--keep-work` | | Rust compares two WAV tracks (`TRACK_A TRACK_B`); Python takes a DSD file and decoders (`FILE DEVICE ...`). `--diff-wav` takes a path in Rust, is a flag in Python. Defaults of `--trim-start`, `--trim-end`, `--max-delay` (0.5) are explicit in Rust |
| `modcheck` | `--compare`, `--source`, `--output-ext`, `--timeout`, `--stimuli`, `--floor`, `--keep` | | Neither `--command` nor `--reference` is required in Rust (Python requires one of the three); they conflict in both. `--rates` takes a list in both (Rust: strings such as `512`) |
| `gate` | | | Same `OLD NEW --scale --json` (Python stores `--json` as `json_out`; the flag is the same) |
| `dr` | `--against`, `--null`, `--json` | `-o/--out` | Python takes a file or a folder, Rust the same (`path`); the figures go to standard output, or to `-o FILE` in Rust |
| `versions` | | | Same |
| `stimulus`, `modulate`, `measure`, `file` | | all four (Python has `signals`, and `quick` and `run` instead of `measure`) | not comparable |
| Python commands with no Rust command yet | `check`, `compare`, `schema`, `cache`, `stimuli`, `init`, `signals`, `ui` | | |

`--version` exists in both (clap also accepts `-V`).
