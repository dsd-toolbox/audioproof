[audioproof](../../README.md) › [Documentation](../README.md) › [audio-verify](README.md) › audio-verify as a GitHub Action

# audio-verify as a GitHub Action

Run [audio-verify](README.md) on your FLAC decoder in every pull request.

Build your decoder first, then name its command. It reads the FLAC file `{input}` and writes the WAV file `{output}`:

```yaml
jobs:
  audio-verify:
    runs-on: ubuntu-24.04
    permissions:
      contents: read
    steps:
      - uses: actions/checkout@v7
      - run: cargo build --release --locked
      - uses: dsd-toolbox/audioproof/.github/actions/audio-verify@COMMIT
        with:
          command: target/release/mydecoder {input} {output}
```

Replace `COMMIT` with the full hash of a commit of audioproof, best that of the newest [release](https://github.com/dsd-toolbox/audioproof/releases); 0.2.1 is the first one with the action. The commit fixes the version of the action and of the check.

The action builds audioproof from source, so the job needs Rust 1.85 or newer. It is tested on Linux x86-64 only. It checks decoders; for an [encoder](encoder.md), run the program itself.

## Inputs

| Input | Default | Meaning |
|---|---|---|
| `command` | required | the decoder; runs in the workspace, without a shell |
| `corpus` | none | folder with more `.flac` files, all of them valid |
| `fuzz` | 200 | number of files with random damage |
| `seed` | 1 | seed of the random damage |
| `timeout` | 30 | longest time for one file, in seconds |
| `out` | `audio-verify` | report folder |
| `artifact-name` | `audio-verify` | name of the uploaded report; empty uploads nothing |

The output `result` is `pass`, `fail` or `error` (the check could not run). The step fails unless it is `pass`. The job summary shows the first failures.

**Logs and artifacts of a public repository are public.** The report holds the files that crash your decoder. If you want to look at a crash in private first, set `artifact-name: ""`; the log still names the damaged case.

## A decoder library without a command

A library needs a small program around it. [examples/flac-decoder](../../examples/flac-decoder/src/main.rs) is one for the Rust library [rusty_flac](https://crates.io/crates/rusty_flac). It ends with an abort when the library panics. An ordinary Rust panic ends with status 101, which counts as "refused the file" and not as a crash. The CI of audioproof runs the action on this program.

## See also

- [audio-verify](README.md): what is checked, and how to read a failure.
- [Results](results.md)
- [Disclosure policy](disclosure-policy.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
