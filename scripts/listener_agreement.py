"""The part of listener-agreement.sh that scores and counts: listener_agreement.py FOLDER AUDIOPROOF."""

import csv
import io
import json
import os
import subprocess
import sys
import tempfile
import zipfile
from concurrent.futures import ProcessPoolExecutor, ThreadPoolExecutor
from pathlib import Path

import numpy as np
from scipy.stats import rankdata

AUDIO = "gensvs_eval_data/gensvs_eval_audio_and_embeddings"
# Stands in for Seabass and keeps the two files that audioproof prepares for it: the program itself takes a minute to start
KEEP = """#!/bin/sh
cp "$2" "$KEEP.test.wav" && cp "$4" "$KEEP.ref.wav" && echo '{"estimated_mean_mushra_score": 0}' > "$6"
"""
NAMES = {"two_f": "2f model", "visqol": "ViSQOL", "bleedless": "Bleedless", "fullness": "Fullness"}
AT_ONCE = min(4, os.cpu_count() or 1)


def own_scores(program: str, keep: Path, work: Path, i: int, original: Path, changed: Path) -> dict:
    out = work / f"{i}.json"
    words = [program, "listener", str(original), str(changed), "--json", str(out), "--seabass", str(keep)]
    subprocess.run(words, env={**os.environ, "KEEP": str(work / str(i))}, check=True, capture_output=True)
    s = json.loads(out.read_text())["sounds"][0]
    return {"visqol": s["visqol"]["score"], "bleedless": s["split"]["bleedless"], "fullness": s["split"]["fullness"]}


def two_f(path: str) -> float:
    from seabass.core.models.mms import estimated_mean_mushra_score_file

    return float(estimated_mean_mushra_score_file(test_path=f"{path}.test.wav", ref_path=f"{path}.ref.wav"))


def spearman(a: np.ndarray, b: np.ndarray) -> float:
    return float(np.corrcoef(rankdata(a), rankdata(b))[0, 1])


def interval(a: np.ndarray, b: np.ndarray, song: np.ndarray) -> tuple[float, float]:
    """95 %, from 2000 draws of whole songs: the passages of one song are not independent."""
    rng = np.random.default_rng(1)
    of = [np.flatnonzero(song == s) for s in np.unique(song)]
    draws = [np.concatenate([of[k] for k in rng.integers(len(of), size=len(of))]) for _ in range(2000)]
    low, high = np.percentile([spearman(a[d], b[d]) for d in draws], [2.5, 97.5])
    return float(low), float(high)


def main() -> None:
    folder, program = Path(sys.argv[1]), sys.argv[2]
    with tempfile.TemporaryDirectory() as t, zipfile.ZipFile(folder / "data.zip") as z:
        work = Path(t)
        rows = list(csv.DictReader(io.StringIO(z.read("gensvs_eval_data/gensvs_eval_data.csv").decode())))
        keep = work / "keep"
        keep.write_text(KEEP)
        keep.chmod(0o755)
        jobs = []
        for i, r in enumerate(rows):
            names = (f"target/target_{r['file_id']}.wav", f"{r['model_name']}/separated_vocals_{r['file_id']}.wav")
            paths = [work / f"{i}-{k}.wav" for k in range(2)]
            for path, name in zip(paths, names, strict=True):
                path.write_bytes(z.read(f"{AUDIO}/{name}"))
            jobs.append((i, *paths))
        with ThreadPoolExecutor(AT_ONCE) as e:
            scores = list(e.map(lambda j: own_scores(program, keep, work, *j), jobs))
        with ProcessPoolExecutor(AT_ONCE) as e:
            for s, x in zip(
                scores, e.map(two_f, [str(work / str(i)) for i in range(len(rows))], chunksize=5), strict=True
            ):
                s["two_f"] = x
    people = np.array([float(r["DMOS"]) for r in rows])
    song = np.array([r["file_id"] for r in rows])
    kind = np.array([r["model_type"] for r in rows])
    groups = {"All": kind != "", "Discriminative": kind == "discriminative", "Generative": kind == "generative"}
    print(
        f"Spearman's rank correlation with the mean rating of {len(rows)} passages from {len(set(song))} songs, and its 95 % interval"
    )
    print("| Score | " + " | ".join(f"{g} ({int(q.sum())})" for g, q in groups.items()) + " |")
    print("|---" * (len(groups) + 1) + "|")
    for key, name in NAMES.items():
        x = np.array([s[key] for s in scores])
        cells = []
        for q in groups.values():
            low, high = interval(x[q], people[q], song[q])
            cells.append(f"{spearman(x[q], people[q]):.2f} ({low:.2f} to {high:.2f})")
        print(f"| {name} | " + " | ".join(cells) + " |")


if __name__ == "__main__":
    main()
