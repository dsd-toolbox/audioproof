"""Windows and POSIX rules for splitting, quoting and finding a converter command (run on any system)."""
import os
import subprocess

import pytest

from dsd_measure import cmdline


def test_posix_unchanged():
    assert cmdline.split("sox 'a b' -t dsd", windows=False) == ["sox", "a b", "-t", "dsd"]
    assert cmdline.quote("a b", windows=False) == "'a b'"
    assert cmdline.popen_flags(windows=False) == {"start_new_session": True}


def test_windows_backslashes_survive():
    assert cmdline.split(r"C:\Tools\sox.exe {input} {output}", windows=True) == [
        r"C:\Tools\sox.exe", "{input}", "{output}"]


def test_windows_quoted_path_with_spaces():
    assert cmdline.split(r'"C:\Program Files\SoX\sox.exe" -V {input}', windows=True) == [
        r"C:\Program Files\SoX\sox.exe", "-V", "{input}"]


def test_windows_backslash_before_quote():
    assert cmdline.split(r'a "b\"c" d', windows=True) == ["a", 'b"c', "d"]
    assert cmdline.split(r'"C:\dir\\" x', windows=True) == ["C:\\dir\\", "x"]


def test_windows_unclosed_quote_and_empty():
    with pytest.raises(ValueError):
        cmdline.split('sox "a b', windows=True)
    assert cmdline.split("", windows=True) == []
    assert cmdline.split('""', windows=True) == [""]


@pytest.mark.parametrize("word", [
    r"C:\Program Files\x y.dsf", r"C:\dir\\", 'a"b', r"a\"b", "", "plain", r"C:\plain\file.dsf", "a&b|c"])
def test_windows_quote_round_trip(word):
    assert cmdline.split(cmdline.quote(word, windows=True), windows=True) == [word]


def test_has_dir():
    assert cmdline.has_dir(r"C:\Tools\sox.exe", windows=True)
    assert cmdline.has_dir(r"tools\sox", windows=True)
    assert cmdline.has_dir("C:sox", windows=True)
    assert not cmdline.has_dir("sox.exe", windows=True)
    assert not cmdline.has_dir(r"a\b", windows=False)
    assert cmdline.has_dir("/usr/bin/sox", windows=False)


def test_find_adds_exe(tmp_path):
    exe = tmp_path / "tool.exe"
    exe.write_bytes(b"x")
    assert cmdline.find(str(tmp_path / "tool"), windows=True) == str(exe)
    if os.name != "nt":  # on real Windows shutil.which adds .exe by itself, whatever `windows` says
        assert cmdline.find(str(tmp_path / "tool"), windows=False) is None
    assert cmdline.find(str(exe), windows=False) == str(exe)
    assert cmdline.find("", windows=True) is None


def test_windows_process_group_flag():
    flags = cmdline.popen_flags(windows=True)
    assert set(flags) == {"creationflags"} and flags["creationflags"] == getattr(
        subprocess, "CREATE_NEW_PROCESS_GROUP", 0x200)
