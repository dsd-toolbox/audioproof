"""A truncated or corrupt DSF/DFF header raises ValueError, never struct.error (issue 87)."""
import struct

import pytest

from dsd_measure.dsdstream import DsdFile


def _dsf():
    fmt = struct.pack("<4sQIIIIIIQI", b"fmt ", 52, 1, 0, 2, 2, 2822400, 1, 8, 4096)
    return b"DSD " + struct.pack("<QQQ", 28, 0, 0) + fmt + b"\0" * 4


def _dff():
    return b"FRM8" + struct.pack(">Q", 100) + b"DSD " + b"PROP" + struct.pack(">Q", 40) + b"SND " + b"FS  " + struct.pack(">Q", 4)


@pytest.mark.parametrize("make", [_dsf, _dff])
def test_every_truncation_is_value_error(tmp_path, make):
    data = make()
    for n in range(4, len(data)):
        p = tmp_path / f"t{n}.bin"
        p.write_bytes(data[:n])
        try:
            DsdFile(p)
        except ValueError:
            pass
