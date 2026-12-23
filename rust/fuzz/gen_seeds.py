#!/usr/bin/env python3
"""Writes the small seed files into corpus/{aiff,pcm,dsd}. Run: python3 -I gen_seeds.py"""
import math, os, struct

here = os.path.dirname(os.path.abspath(__file__))

def put(target, name, data):
    d = os.path.join(here, "corpus", target)
    os.makedirs(d, exist_ok=True)
    open(os.path.join(d, name), "wb").write(data)

def ext80(x):
    e = int(math.floor(math.log2(x)))
    mant = int(x / 2.0 ** (e - 63))
    return struct.pack(">HQ", 16383 + e, mant)

def aiff(ch=2, bits=16, frames=64, comp=None, little=False, rate=None):
    w = (bits + 7) // 8
    raw = b"".join(
        (int(8000 * math.sin(i * 0.3)) & ((1 << 8 * w) - 1)).to_bytes(w, "little" if little else "big")
        for i in range(frames) for _ in range(ch))
    comm = struct.pack(">hIh", ch, frames, bits) + (rate or ext80(48000.0))
    if comp:
        comm += comp + b"\x00\x00"
    ssnd = struct.pack(">II", 0, 0) + raw
    body = (b"AIFC" if comp else b"AIFF")
    body += b"COMM" + struct.pack(">I", len(comm)) + comm
    body += b"SSND" + struct.pack(">I", len(ssnd)) + ssnd
    return b"FORM" + struct.pack(">I", len(body)) + body

def wav(ch=2, bits=16, frames=64, rate=48000):
    w = bits // 8
    raw = b"".join(struct.pack("<h", int(8000 * math.sin(i * 0.3))) for i in range(frames) for _ in range(ch))
    fmt = struct.pack("<HHIIHH", 1, ch, rate, rate * ch * w, ch * w, bits)
    body = b"WAVE" + b"fmt " + struct.pack("<I", 16) + fmt + b"data" + struct.pack("<I", len(raw)) + raw
    return b"RIFF" + struct.pack("<I", len(body)) + body

def dsf(ch=2, rate=2822400, block=4096):
    data = bytes([0x69, 0x96, 0xAA, 0x55] * (block // 4)) * ch
    fmt = b"fmt " + struct.pack("<QIIIIIIQII", 52, 1, 0, 2 if ch == 2 else 1, ch, rate, 1, block * 8, block, 0)
    dat = b"data" + struct.pack("<Q", 12 + len(data)) + data
    total = 28 + len(fmt) + len(dat)
    return b"DSD " + struct.pack("<QQQ", 28, total, 0) + fmt + dat

def chunk(cid, body):
    return cid + struct.pack(">Q", len(body)) + body + (b"\0" if len(body) % 2 else b"")

def dff(ch=2, rate=2822400):
    prop = b"SND " + chunk(b"FS  ", struct.pack(">I", rate)) + chunk(b"CHNL", struct.pack(">H", ch) + b"SLFTSRGT"[: 4 * ch]) \
        + chunk(b"CMPR", b"DSD " + b"\x0enot compressed\0")
    data = bytes([0x69, 0x96, 0xAA, 0x55]) * 64 * ch
    body = b"DSD " + chunk(b"FVER", struct.pack(">I", 0x01050000)) + chunk(b"PROP", prop) + chunk(b"DSD ", data)
    return b"FRM8" + struct.pack(">Q", len(body)) + body

seeds = {
    "aiff16-stereo.aiff": aiff(),
    "aiff24-mono.aiff": aiff(1, 24),
    "aiff32.aiff": aiff(2, 32),
    "aifc-sowt.aifc": aiff(2, 16, comp=b"sowt", little=True),
    "aifc-none.aifc": aiff(1, 8, comp=b"NONE"),
}
for n, d in seeds.items():
    put("aiff", n, d)
    put("pcm", n, d)
for n, d in {"wav16-stereo.wav": wav(), "wav16-mono.wav": wav(1)}.items():
    put("pcm", n, d)
put("dsd", "stereo.dsf", dsf())
put("dsd", "mono.dsf", dsf(1))
put("dsd", "stereo.dff", dff())
put("dsd", "mono.dff", dff(1))

# Regression inputs: headers that once made a reader panic, overflow or loop (tests/hostile_headers.rs has the same cases).
def patched(data, at, value):
    return data[:at] + value + data[at + len(value):]

def dff_with_chunk(cid, size):
    return b"FRM8" + struct.pack(">Q", 1000) + b"DSD " + cid + struct.pack(">Q", size) + bytes(64)

U64_MAX = 2 ** 64 - 1
hostile_aiff = {
    "bad-rate-nan.aiff": aiff(1, 16, 4, rate=struct.pack(">HQ", 0x7000, 0)),
    "bad-rate-inf.aiff": aiff(1, 16, 4, rate=struct.pack(">HQ", 0x7FFE, 1 << 63)),
}
for n, d in hostile_aiff.items():
    put("aiff", n, d)
    put("pcm", n, d)
for cid in (b"PROP", b"DSD ", b"FVER"):
    for label, size in {"max": U64_MAX, "max-11": U64_MAX - 11, "2p63": 1 << 63}.items():
        put("dsd", f"bad-chunk-{cid.decode().strip().lower()}-{label}.dff", dff_with_chunk(cid, size))
put("dsd", "bad-form-size.dff", patched(dff_with_chunk(b"FVER", 8), 4, struct.pack(">Q", U64_MAX)))
put("dsd", "bad-samples.dsf", patched(dsf(), 64, struct.pack("<Q", U64_MAX)))
