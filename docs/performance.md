[audioproof](../README.md) › [Documentation](README.md) › Performance

# Performance

Peak memory and run time of the release build, for the longest measurement the tool makes: 44.1 kHz PCM to DSD256. Memory is the peak resident size of one process.

The runs were made on 2026-12-23 on shared machines that were busy with other work (load about 52). Read the times as rough, and as too long for an idle machine. Memory varies little: another full-profile run, on a slightly older build, peaked at 493 MiB where the table below has 472.

## Measuring a modulator at DSD256

AMD Ryzen AI Max+ 395, four threads. The device is the built-in reference modulator, class B.

| Run | Time (s) | Peak memory (MiB) |
|---|---:|---:|
| Quick profile | 179 | 300 |
| Full profile | 439 | 472 |
| Full profile, the modulator as a separate command | 523 | 406, and 260 for the command |

The commands, in the order of the table:

<!-- docs-run: skip="the full profile runs for minutes" -->
```sh
audioproof --stats measure --device reference --class B --rate 11289600 --in-rate 44100 --profile quick -o quick.json
audioproof --stats measure --device reference --class B --rate 11289600 --in-rate 44100 --profile full -o full.json
audioproof --stats measure --device "audioproof modulate {input} {output} 11289600" --class B --rate 11289600 --in-rate 44100 --profile full -o command.json
```

`--stats` prints the time and the peak at the end of the run. It shows the peak of a converter that runs as a separate command only when that command reports it, as the built-in `modulate` does when `AUDIOPROOF_CHILD_PEAK_FILE` names a file.

## Memory and file length

Files are read, converted and analysed in pieces, so the peak hardly moves when the file gets longer.

`modulate`, 44.1 kHz mono 16-bit PCM to DSD256, on an AMD Ryzen 9 5950X:

| Length of the input (s) | Time (s) | Peak memory (MiB) |
|---:|---:|---:|
| 60 | 40 | 262 |
| 120 | 75 | 266 |
| 240 | 118 | 268 |

<!-- docs-run: skip="needs a WAV file of the length to be measured" -->
```sh
audioproof --stats modulate in.wav out.dsf 11289600
```

The other paths, from the tests in `crates/audioproof/tests/memory.rs`. The tests fail when the longer run needs over 15 % plus 20 MiB more than the shorter one; the whole impulse test may need 500 MiB, because at DSD256 its output is longer as well. The built-in decoder has no 48 kHz output, so a small decoder in the test makes that row.

| Path | Shorter run | Longer run |
|---|---:|---:|
| Encode to DSD256 | 174 MiB at 4 s | 183 MiB at 16 s |
| Write a DSD256 file and analyse it | 184 MiB at 8 s | 185 MiB at 32 s |
| Impulse test of a DSD decoder, 44.1 kHz output | 184 MiB at DSD64, 12 s | 243 MiB at DSD256, 24 s |
| The same, 48 kHz output | not measured | 239 MiB at DSD256, 109 s |
| Writing the two DSD256 streams of that test | 241 MiB at 24 s | 241 MiB at 109 s |
| Analyse a stereo WAV file | 35 MiB at 30 s | 34 MiB at 600 s |
| `modulate` to DSD64 | 203 MiB at 60 s | 204 MiB at 300 s |

<!-- docs-run: skip="needs a Rust toolchain" -->
```sh
cargo test --release --locked -p audioproof --test memory -- --nocapture --test-threads=1
```

## Against the Python version

The full profile from PCM to DSD256. The Python figures were measured earlier, on other machines and with other converters, and were not run again for this page.

| Version | Peak memory |
|---|---:|
| Python 0.1.2 | about 36 GB |
| Python 0.1.4 | under 5 GiB for all processes, under 2 GiB for the largest |
| Rust, the modulator as a separate command | 406 MiB, and 260 MiB for the command |

There is no like-for-like time for the full profile. On the quick profile the Rust version is not faster: the reference decoder took 66 s and the reference modulator 77 s, one after the other, where Python took 129 to 134 s for both in one run. Memory was 239 and 273 MB against about 705 MB. Those runs were made on a busy machine too.

## See also

- [Command line options](options.md)
- [Measurement footprint](footprint.md)
- [DSD512 and DSD1024](high-rates.md#file-sizes-time-and-memory)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
