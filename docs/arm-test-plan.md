[dsd-measure](../README.md) › [Documentation](README.md) › ARM test plan (aarch64 Linux)

# ARM test plan (aarch64 Linux)

The product is tested on real aarch64 hardware only. Emulation is not a test signal, and there are no ARM copies of valgrind, fuzzing, Miri or multi-hour soaks: x86-64 covers those.

## Where the legs run

All three legs are in the `arm64.yml` workflow and run only for a release-candidate tag. They are not part of the candidate gate's verdict: a red leg opens an issue and does not block a release.

| Leg | Starts | Command |
|---|---|---|
| `arm-pr` | on a release-candidate tag, or by hand on one | `sh scripts/ci-arm.sh pr`, then `sh scripts/ci-arm.sh simd` |
| `arm-full` | after `arm-pr` is green | `sh scripts/ci-arm.sh full` |
| `arm-wide` | by hand on a release-candidate tag | other userlands; on the first, the full profile |

A start by hand on a tag does not cancel the run that the tag push started; the legs of both wait for the board. A leg that never starts, because the board is busy or away, opens no issue: the run shows it as waiting.

There is no nightly ARM run. `arm-full` keeps `modcheck.json` and the `results.json` of the two reference reports as an artifact, for the comparison with x86-64 ([High rates](high-rates.md)).

## The board

6 cores, 7 GiB of usable memory, a job limit of 150 minutes, and heat limits that call for one job at a time. The legs therefore run in sequence.

## Leg times and memory

| Leg | Time limit set | Measured time | Peak memory |
|---|---|---|---|
| `arm-pr` | 55 min | not yet measured | not yet measured |
| `arm-full` | 140 min | not yet measured | not yet measured |

The limits are placeholders until the first release candidate has run both legs; the numbers then go in this table, and the limits are set from them.

`scripts/ci-arm.sh` measures them. The last lines of each call list, per step, the wall time and the peak resident memory of the largest process, then the time of the whole call and, where the system reports it, the peak of the whole container. They are printed when a step fails too; `arm-full` also keeps them as `usage.txt` in its artifact. The time of the packages step is not included. A step that ends with exit status 137 was killed, most often for memory.

## Signals that may be too big for 7 GiB

The product can need much more memory than the board has on its largest signals. If a step of `arm-full` is killed for memory, it is named here and moved to x86-64 only, with the reason.

## See also

- [High rates](high-rates.md)
- [Memory gate](memory-gate.md)
- [Release test plan](release-test-plan.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
