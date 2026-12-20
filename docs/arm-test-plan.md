[dsd-measure](../README.md) › [Documentation](README.md) › ARM test plan (aarch64 Linux)

# ARM test plan (aarch64 Linux)

The product is tested on real aarch64 hardware only. Emulation is not a test signal, and there are no ARM copies of valgrind, fuzzing, Miri or multi-hour soaks: x86-64 covers those.

## Where the legs run

| Leg | Workflow | Runs | Command |
|---|---|---|---|
| `arm-pr` | `candidate-gate.yml` (part of the verdict) and `arm64.yml` | on a release-candidate tag, and by hand | `sh scripts/ci-arm.sh pr`, then `sh scripts/ci-arm.sh simd` |
| `arm-full` | `candidate-gate.yml` (part of the verdict) | after `arm-pr`, one job at a time | `sh scripts/ci-arm.sh full` |
| `arm-wide` | `arm64.yml` | by hand only | other userlands, on the first the full profile |

There is no nightly ARM run. Pull requests on the public repository get a per-push ARM check on GitHub-hosted ARM runners. The aarch64 wheel is built by `wheels.yml`.

## The board

6 cores, 7 GiB of usable memory, a job limit of 150 minutes, and heat limits that call for one job at a time. The legs of this product therefore run in sequence (`needs:`), never as a wide matrix inside the gate.

## Leg times and memory

| Leg | Time limit set | Measured time | Peak memory |
|---|---|---|---|
| `arm-pr` | 55 min | not yet measured | not yet measured |
| `arm-full` | 140 min | not yet measured | not yet measured |

The limits are placeholders until the first candidate-gate run on the board gives real numbers; the numbers go in this table, and the limits are then set from them.

## Signals that may be too big for 7 GiB

The product can need much more memory than the board has on its largest signals (one measured x86-64 run peaked near 36 GiB, see [memory gate](memory-gate.md)). `arm-full` runs the full profile and the DSD512 and DSD1024 modulator check. If the first run is killed for memory, the step that was killed is named here and is not hidden: it is moved to the x86-64 gate only, with the reason written in this section.

## See also

- [Memory gate](memory-gate.md)
- [Release test plan](release-test-plan.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).
