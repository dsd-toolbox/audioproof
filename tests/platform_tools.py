"""Small stand-in programs for the tests, and the reasons a test cannot run on Windows (see issue 475).

A skip names the POSIX feature the test is about; a test that is only written in POSIX style is ported instead.
"""

import os
import stat

import pytest

WINDOWS = os.name == "nt"

needs_file_modes = pytest.mark.skipif(WINDOWS, reason="the private-names file must have mode 0600; Windows has no such modes")
needs_sh_syntax = pytest.mark.skipif(WINDOWS, reason="the command under test is written in sh syntax; Windows runs cmd")
needs_scripts_on_path = pytest.mark.skipif(
    WINDOWS, reason="the stand-in is a script found by its bare name; Windows starts only .exe files that way")


def program(path, sh, cmd):
    """An executable script at ``path``: ``sh`` lines on POSIX, ``cmd`` lines (as ``path.cmd``) on Windows. Returns its path."""
    path.parent.mkdir(parents=True, exist_ok=True)
    if WINDOWS:
        path = path.with_name(path.name + ".cmd")
        path.write_text("@echo off\r\n" + cmd.replace("\n", "\r\n") + "\r\n", encoding="utf-8", newline="")
    else:
        path.write_text("#!/bin/sh\n" + sh + "\n", encoding="utf-8")
        path.chmod(path.stat().st_mode | stat.S_IXUSR)
    return path
