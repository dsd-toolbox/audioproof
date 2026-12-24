[dsd-measure](../../README.md) › [Documentation](../README.md) › [audio-verify](README.md) › audio-verify results

# audio-verify results

What `audio-verify` has checked so far. A pass means that no fault was found in these cases, not that there is none.

| Decoder | Version | Checked | Outcome | Damaged files accepted that the reference refuses |
|---|---|---|---|---|
| [The official FLAC program](https://github.com/xiph/flac) | 1.5.0 | 2026-12-24 | pass, 1791 of 1791 cases | 0 |
| [rusty_flac](https://crates.io/crates/rusty_flac), function `decode` | 0.7.1 | 2026-12-24 | pass, 1791 of 1791 cases | 27 |

Accepting a damaged file is no failure: a decoder may skip checks. `decode` does not compare the MD5 sum of the samples, for example; its documentation says so.

Each run used the default settings and the 64 common files of the [IETF decoder testbench](../reference-tools.md#the-flac-reference-image) as `--corpus`. `rusty_flac` ran through [examples/flac-decoder](../../examples/flac-decoder/src/main.rs).

The [disclosure policy](disclosure-policy.md) says when a failure is listed.

## See also

- [audio-verify](README.md)
- [GitHub Action](action.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
