# Security policy

audioproof reads audio files that tools and devices produce and runs commands you give it, so it should be run on data you trust. A suite file's `command` and `version` entries run as programs with your privileges: only run suite files you trust. With `container`, the command of a device runs in a container without network; the rest of the file still runs as you.

## Supported versions

| Version | Security fixes |
|---|---|
| the newest release (Rust, 0.4.0 or later) | Yes |
| the `main` branch (Rust) | Yes |
| 0.1.0 to 0.1.4 (Python) | No, no longer maintained |

## Reporting a vulnerability

Do not open a public issue. Use the repository's **Security** tab, **Report a vulnerability**, and include the version, the platform and the files or command that trigger the problem.

## Scope

In scope: the readers for WAV, AIFF, DSF, DSDIFF and FLAC files, and the code that runs commands. Out of scope: the third-party tools you choose to measure.

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
