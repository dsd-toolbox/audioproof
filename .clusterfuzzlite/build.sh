#!/bin/bash -eu
# Build the reader fuzzer. The readers are Python, so the wrapper does not
# preload a sanitizer library: the base image's notes say that preload crashes
# a Python-only target. The C core is the modulator, and this target does not call it.
PROJECT="${SRC}/dsd-measure"
if [ ! -f "${PROJECT}/pyproject.toml" ]; then
  PROJECT="${SRC}"
fi
cd "${PROJECT}"
pip3 install .
python3 -c 'import sys; from pathlib import Path; sys.path.insert(0, "fuzz"); import readers_fuzzer; readers_fuzzer.write_seeds(Path("cifuzz-corpus/readers_fuzzer"))'

for fuzzer in $(find "${PROJECT}" -name '*_fuzzer.py' -not -path '*/.git/*' -not -path '*/.venv/*'); do
  base=$(basename -s .py "$fuzzer")
  pyinstaller --distpath "$OUT" --onefile --name "${base}.pkg" \
    --collect-submodules dsd_measure --collect-all numpy \
    "$fuzzer"
  cat > "$OUT/${base}" << EOF
#!/bin/sh
# LLVMFuzzerTestOneInput for fuzzer detection.
this_dir=\$(dirname "\$0")
"\$this_dir/${base}.pkg" "\$@"
EOF
  chmod +x "$OUT/${base}"
  if [ -f "${PROJECT}/fuzz/${base}.options" ]; then
    cp "${PROJECT}/fuzz/${base}.options" "$OUT/${base}.options"
  fi
  corpus="${PROJECT}/cifuzz-corpus/${base}"
  if [ -d "${corpus}" ]; then
    python3 -c 'import pathlib, sys, zipfile
root, dest = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
with zipfile.ZipFile(dest, "w") as z:
    for p in root.rglob("*"):
        if p.is_file():
            z.write(p, p.relative_to(root).as_posix())
' "${corpus}" "$OUT/${base}_seed_corpus.zip"
  fi
done
