[dsd-measure](../../README.md) › [Documentation](../README.md) › Numeric port: oracle and tolerance table

# Numeric port: oracle and tolerance table

The Python release is the oracle for the Rust port (milestone M1). It is frozen at the release
tag that is current when the port starts; vectors are recorded with `scripts/oracle.py` from that
tag only. The streamed algorithm of issue 196 is the one recorded.

## Use

<!-- docs-run: skip="records vectors from the frozen release and needs a Rust candidate to compare; the harness is tested in tests/test_oracle.py" -->
```sh
python3 scripts/oracle.py record vectors/ [--stimuli DIR]    # oracle side, frozen tag
python3 scripts/oracle.py compare vectors/ candidate/        # port side writes the same layout
python3 scripts/oracle.py table
```

`record` always writes the synthetic stages (fixed seeds, small inputs: window, FIR taps, NTF,
modulator, file I/O, spectra, tone metrics). With `--stimuli DIR` it first checks every file
against `stimuli.sha256` (a mismatch stops it, nothing is recorded) and then records per-file
vectors: a hash of the DSD bits, or the first 65 536 samples and their power spectrum for WAV.
`manifest.json` holds versions (Python, numpy, scipy, machine), the class of each array and its
sha256. The modulator stage uses the pure-Python loop, so the vectors need no C build; the C core
must agree with it bit for bit.

## Tolerance table

| Stage | Class | Limit |
|---|---|---|
| Modulator bits and overload count | exact | identical bytes |
| File I/O (DSF bits, WAV samples) | exact | identical bytes |
| Window (7-term Blackman-Harris) | exact | identical bytes |
| FIR design (interpolation stages) | exact | identical bytes |
| NTF coefficients | rel_design | 1e-12 of the largest coefficient |
| Modulator largest \|w\| | rel_scalar | 1e-12 relative |
| FFT stages (power spectrum, Welch) | rel_spectrum | 1e-12 of the spectrum peak |
| Reported levels in dB | db_level | 1e-9 dB absolute |
| Final report | exact | every printed digit and every verdict identical |

"Relative to the peak" means the error is compared with 1e-12 times the largest oracle value of
the array, so bins near zero do not fail on rounding. Limits come from the owner's plan (1e-12 on
spectra, 1e-9 dB on levels).

## Assumptions (change by editing `TOLERANCE` and `ARRAYS` in the script)

- The NTF design uses a root finder and a bisection, which a Rust library cannot reproduce bit for
  bit; it gets 1e-12 relative instead of "exact". If the port reproduces scipy's `butter` and
  `poly` exactly, move it to `exact`.
- The window and FIR taps are exact as the plan says; if `firwin` in the port differs in the last
  bit, the plan's rule is to fix the port, not to loosen the table.
- The final-report comparison is not in the script: it is a byte comparison of the report files
  from both implementations on the same corpus, run by the port's gate.

## Not yet done (later milestones)

Vectors for the full validation corpus (`stimuli.sha256`) are recorded on a large build machine,
not on a small host: run `record --stimuli` there with the frozen tag. Intermediate stages inside
a run (per-piece decimation, per-device reports) are added when the port reaches them.

## See also

- [Design](../design.md)
- [Accuracy](../accuracy.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
