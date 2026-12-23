"""Peak resident memory of each test of a class B run (stand-in modulator device), for finding where memory grows.

Usage: python scripts/mem-stages.py [SCALE] [ONLY,...]   SCALE (default 1.0) shortens every signal of the full profile.
Prints one line per test: the peak resident size reached during it (VmHWM, reset at the start of each test).
"""
import os
import resource
import sys

from dsd_measure import adapters, measure


def hwm_kb():
    with open("/proc/self/status", encoding="utf-8") as f:
        for line in f:
            if line.startswith("VmHWM:"):
                return int(line.split()[1])


def reset_hwm():
    with open("/proc/self/clear_refs", "w", encoding="utf-8") as f:
        f.write("5")


def main(argv):
    scale = float(argv[1]) if len(argv) > 1 else 1.0
    only = set(argv[2].split(",")) if len(argv) > 2 and argv[2] else None
    prof = dict(measure.PROFILES["full"])
    for k in ("seg_s", "noise_s", "imd_s", "hold_s", "jtest_s", "tone_s"):
        prof[k] = prof[k] * scale
    measure.PROFILES["scaled"] = prof
    here = os.path.dirname(os.path.abspath(__file__))
    cmd = f"{sys.executable} {here}/ref_modulate.py {{input}} {{output}} 11289600"
    ad = adapters.Cli("modulator", cmd, klass="B")
    ad.dsd_rate = 11289600
    state = {"name": None}

    def log(msg, end="\n"):
        if end == "":
            reset_hwm()
            state["name"] = msg.split(": ", 1)[-1].split(" ")[0]
        else:
            kids = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss / 1024  # biggest child so far, never reset
            print(f"peak {hwm_kb() / 1024:9.0f} MB  (biggest child so far {kids:.0f} MB)  {state['name']}  {msg}", flush=True)

    measure.measure_device(ad, "scaled", in_rate=44100, log=log, only=only)
    print(f"whole run peak {hwm_kb() / 1024:.0f} MB (this process only)")


main(sys.argv)
