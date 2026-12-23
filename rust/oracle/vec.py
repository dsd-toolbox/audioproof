"""Tiny vector store: float64 arrays go to <name>.bin (raw little-endian), the cases to <name>.json."""
import json
import numpy as np


class Store:
    def __init__(self):
        self.buf = bytearray()
        self.cases = []
        self.seen = {}

    def arr(self, a, dtype="<f8"):
        a = np.ascontiguousarray(np.asarray(a).ravel(), dtype=dtype)
        raw = a.tobytes()
        if len(raw) > 4096 and raw in self.seen:  # identical big arrays are stored once
            return {"off": self.seen[raw], "len": int(a.size), "dtype": dtype}
        off = len(self.buf)
        self.buf += raw
        if len(raw) > 4096:
            self.seen[raw] = off
        return {"off": off, "len": int(a.size), "dtype": dtype}

    def case(self, fn, args=None, inputs=None, outputs=None, tol=None, note=None):
        self.cases.append({
            "fn": fn, "args": args or {},
            "in": {k: self.arr(v) for k, v in (inputs or {}).items()},
            "out": {k: self.arr(v) for k, v in (outputs or {}).items()},
            "scalars": {}, "note": note})
        return self.cases[-1]

    def save(self, path):
        with open(path + ".bin", "wb") as f:
            f.write(self.buf)
        with open(path + ".json", "w") as f:
            json.dump(self.cases, f, separators=(",", ":"))
        print(path, len(self.cases), "cases", len(self.buf), "bytes")
