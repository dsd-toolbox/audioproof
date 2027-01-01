# Security policy

audioproof reads audio files that tools and devices produce and runs commands you give it, so it should be run on data you trust. A suite file's `command` and `version` entries run as programs with your privileges: only run suite files you trust. With `container`, the command of a device runs in a container without network; the rest of the file still runs as you.

## Supported versions

| Version | Security fixes |
|---|---|
| the newest release (Rust, 0.5.0 or later) | Yes |
| the `main` branch (Rust) | Yes |
| 0.1.0 to 0.1.4 (Python) | No, no longer maintained |

## Reporting a vulnerability

Do not open a public issue. Use the [private form](https://github.com/dsd-toolbox/audioproof/security/advisories/new) (**Security** tab, **Report a vulnerability**). Only the maintainers can read it. Include the version, the platform and the files or command that trigger the problem.

The changelog names each fixed vulnerability in the section of the release that fixes it, with its CVE or GitHub number if it has one.

## Scope

In scope: the readers for WAV, AIFF, DSF, DSDIFF and FLAC files, and the code that runs commands. Out of scope: the third-party tools you choose to measure.

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
