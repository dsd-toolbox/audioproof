[dsd-measure](../../README.md) › [Documentation](../README.md) › audio-verify: a CI check for audio code

# audio-verify: a CI check for audio code

`audio-verify` is a drop-in check for code that decodes, encodes or converts audio, built on dsd-measure.

- **Lossless codecs** (FLAC first) are proven bit-exact against the reference implementation: official conformance files, fuzzed input and a corruption sweep.
- **Lossy codecs, resamplers and DSD/PCM converters** are proven within limits measured with dsd-measure's metrics.

It is a side project: it never displaces dsd-measure itself. Status and plan: issue 456 of the project tracker.

## Use it in GitHub Actions

Build your decoder in an earlier step, then:

<!-- docs-run: skip="a GitHub Actions workflow, not a command" -->
```yaml
jobs:
  audio-verify:
    runs-on: ubuntu-latest
    permissions:
      contents: read
    steps:
      - uses: actions/checkout@<full commit SHA>
        with:
          persist-credentials: false
      - uses: actions/setup-python@<full commit SHA>
        with:
          python-version: "3.12"
      - run: cargo build --release --locked
      - uses: dsd-toolbox/dsd-measure/.github/actions/audio-verify@<full commit SHA>
        with:
          codec: flac
          command: target/release/my-decoder {input} {output}
```

Pin the action to a full commit SHA: the one pin names both the action and the tool.

| Input | Default | Meaning |
|---|---|---|
| `codec` | `flac` | Codec to verify. |
| `command` | required | Command run on each file, with `{input}` and `{output}` placeholders. It runs with your job's privileges: only pass commands you trust. |
| `mode` | `bit-exact` | `bit-exact`, or `measured` for lossy codecs, resamplers and converters. |
| `out` | `audio-verify` | Report folder, relative to the workspace. |
| `artifact-name` | `audio-verify` | Name of the uploaded report; give each job its own. |

| Output | Meaning |
|---|---|
| `result` | `pass`, `fail` (a mismatch, exit status 1) or `error` (could not run, exit status 2). |
| `report` | The report folder. |

The action uses no secrets and no network apart from pip's download of the hashed wheels in `requirements.lock`, the build backend, and the artifact service. It writes only to the workspace and the runner's temporary folder.

## Reading a failure

A `fail` names the file and the first differing sample (bit-exact mode) or the metric and its limit (measured mode). The report folder in the job's artifact holds the full list. A `fail` is a finding about your code until shown otherwise; an `error` is not a verdict either way.

## Reporting a problem

See the [disclosure policy](disclosure-policy.md) for what to do when the check finds a security problem in a codec, and for reporting one in `audio-verify` itself.

## Results

The [results page](results.md) lists the codecs checked, the version, and the outcome.

## See also

- [Disclosure policy](disclosure-policy.md)
- [Results](results.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
