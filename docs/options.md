[dsd-measure](../README.md) › [Documentation](README.md) › Command line options

# Command line options

Every command of the program. `dsd-measure COMMAND --help` lists the options of one command.

| Command | What it does |
|---|---|
| `quick` | measures one converter: the built-in reference, a known tool, or any command with `{input}` and `{output}` |
| `run` | runs a suite file (TOML) and writes `results.json` for each device |
| `measure` | measures a class A, B or C device given by a command, with free choice of rates and tests |
| `modcheck` | judges a PCM-to-DSD modulator at DSD512 and DSD1024 against fixed limits |
| `null` | compares two WAV or AIFF files after aligning them |
| `gate` | compares two results and fails when the new one is worse than its repeatability allows |
| `dr` | dynamic range, loudness, peaks and clipping of a file or a folder (WAV, AIFF, DSF, DSDIFF) |
| `file` | level, dynamic range and spectrum of a DSF or DSDIFF file |
| `modulate` | turns a WAV or AIFF file into DSF with the reference modulator |
| `stimulus` | writes a sine through the reference modulator |
| `versions` | prints versions |

A wrong option or value ends with status 2 and a message that starts with `error:`. A file that cannot be read ends with status 1.

## The suite file

<!-- docs-run: skip="an example, not a command" -->
```toml
[suite]
name = "two devices"
profile = "quick"
out = "report"

[[device]]
name = "my decoder"
adapter = "cli"
class = "A"
command = "mydecoder {input} {output}"

[[device]]
name = "reference decoder"
adapter = "reference"
class = "A"
```

Each device writes a folder named after it. Every character of the name except letters, digits, `-` and `_` becomes `-`, and two names that would share a folder are refused, also when they differ only in capitals. A suite file is a program: its commands run with your rights.

## See also

- [Library API](../crates/dsd-measure/API.md)
- [DSD512 and DSD1024](high-rates.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
