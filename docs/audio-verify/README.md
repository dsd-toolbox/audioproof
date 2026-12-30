[audioproof](../../README.md) › [Documentation](../README.md) › audio-verify: is a decoder bit-exact?

# audio-verify: is a decoder bit-exact?

`audioproof audio-verify` checks a FLAC decoder in CI: every sample has to be right, and a damaged file must not crash it. For the other direction see [is an encoder lossless?](encoder.md)

<!-- docs-run: skip="needs a FLAC decoder" -->
```sh
audioproof audio-verify --command "mydecoder {input} {output}" -o audio-verify
```

The command decodes one FLAC file into a WAV file with integer samples of the same size: 8-bit files as 8-bit WAV, 24-bit as 24-bit, 32-bit as 32-bit. 12 and 20-bit samples sit at the top of 2 and 3 bytes, with zero bits below. The command runs without a shell and with your rights, so use only commands you trust.

## What it does

1. **Valid files.** A built-in set covers every kind of subframe, 8, 12, 16, 20 and 24 bits, mono, stereo in all four codings, six channels and unused low bits. `--corpus FOLDER` adds your own valid files. The output has to equal the built-in reference reader sample for sample.
2. **Damaged files.** The same files with flipped bits and cut ends, then random damage (`--fuzz`, repeatable with `--seed`). The decoder must not crash or hang. If the reference still reads the file, the output has to match.

A decoder that accepts a damaged file which the reference refuses is counted, not failed: decoders may skip checks.

| Status | Meaning |
|---|---|
| 0 | pass |
| 1 | a mismatch, a crash or a hang; `report.json` names each case, and `failures/` keeps the files |
| 2 | the check could not run, for example because the command does not start |

A mismatch names the channel and the first sample that differs. Look at the sample size first: `ffmpeg -i {input} {output}`, for example, writes 16-bit WAV for 8-bit and 24-bit files, and that is a true mismatch.

One file may hold 2^28 samples, all channels counted. It then takes about 1 GiB of memory, and a small damaged file can claim that much. A decoder that crashes often can make the system write a memory dump each time; switch the dumps off on a CI machine before the check. FLAC is the only codec. Opus and WavPack are not planned: they are built when a project asks for them.

## As a GitHub Action

Build your decoder first, then name its command:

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

Replace `COMMIT` with the full hash of a commit of audioproof, best that of the newest [release](https://github.com/dsd-toolbox/audioproof/releases); 0.2.1 is the first one with the action. The commit fixes the version of the action and of the check. The action builds audioproof from source, so the job needs Rust 1.85 or newer. It is tested on Linux x86-64 only. It checks decoders; for an [encoder](encoder.md), run the program itself.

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

A library needs a small program around it. [examples/flac-decoder](../../examples/flac-decoder/src/main.rs) is one for the Rust library [rusty_flac](https://crates.io/crates/rusty_flac). It ends with an abort when the library panics, because an ordinary Rust panic ends with status 101, which counts as "refused the file" and not as a crash.

## When the check finds a crash

A crash, a hang or a memory fault on a damaged file may be a security problem.

- **Logs and artifacts of a public repository are public,** and the report holds the files that crash your decoder. To look at a crash in private first, set `artifact-name: ""`; the log still names the damaged case.
- **In someone else's decoder:** report it to that project in private first, through its security contact, and do not publish the file.
- **In audioproof itself:** use the [security policy](../../SECURITY.md).

## How the check was checked

The reference reader is written from the format description (RFC 9639). The tests plant one wrong sample, a crash, a hang and a refused file, and each is found.

Two decoders were run on 2026-12-24 with the default settings and, as `--corpus`, the 64 common files of the [IETF decoder testbench](https://github.com/ietf-wg-cellar/flac-test-files) (commit `aa7b0c6cf32994c106ae517a08134c28a96ff5b2`, CC0 1.0). A pass means that no fault was found in these cases, not that there is none.

| Decoder | Version | Outcome | Damaged files accepted that the reference refuses |
|---|---|---|---|
| [The official FLAC program](https://github.com/xiph/flac) | 1.5.0 | pass, 1791 of 1791 cases | 0 |
| [rusty_flac](https://crates.io/crates/rusty_flac), function `decode`, through the example program | 0.7.1 | pass, 1791 of 1791 cases | 27 |

`containers/audio-verify` builds an image with the official FLAC programs and the testbench files (64 common, 11 uncommon and 11 faulty, CC0 1.0), and stops when a download differs from its recorded SHA-256. Without a container engine, `sh containers/audio-verify/build-reference.sh FOLDER` puts the same programs and files into an empty folder. The image is not published.

## See also

- [Encoders](encoder.md): is the file really lossless?
- [Command line options](../options.md#audio-verify)
- [User guide](../user-guide.md)
- [Security policy](../../SECURITY.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
