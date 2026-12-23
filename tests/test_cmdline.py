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


@pytest.fixture
def windows(monkeypatch):
    """The running system answers as Windows, so the callers use the Windows rules (the split itself is tested above)."""
    monkeypatch.setattr(cmdline, "is_windows", lambda windows=None: True if windows is None else bool(windows))


EXE = r"C:\Program Files\Decoder\dec.exe"


def test_the_null_test_and_modcheck_keep_a_windows_path_whole(windows, tmp_path, monkeypatch):
    """Both split their template with shlex once, which ate the backslashes: no full path could be started (issue 475)."""
    from types import SimpleNamespace

    from dsd_measure import adapters, modcheck
    from dsd_measure.nulltest import devices
    seen = []

    def record(cmd, **_):
        seen.append(cmd)
        raise RuntimeError("stop here")

    monkeypatch.setattr(devices, "run_checked", record)
    monkeypatch.setattr(devices, "check_program", lambda *_: None)
    exe = r"C:\Tools\dec.exe"
    dev = devices.FileDevice("t", f"{exe} {{input}} {{output}}")
    with pytest.raises(RuntimeError):
        dev.prepare(SimpleNamespace(kind="dsf", path=tmp_path / "a.dsf"), tmp_path / "w")
    monkeypatch.setattr(adapters, "run_checked", record)
    with pytest.raises(RuntimeError):
        modcheck.Command(f"{exe} {{input}} {{output}} {{rate}}").run(tmp_path / "a.wav", tmp_path / "b.dsf", 2822400)
    assert [c[0] for c in seen] == [exe, exe]
    assert seen[1][3] == "2822400"


def test_a_preset_with_a_full_windows_path_is_not_looked_up_on_path(windows, monkeypatch):
    from dsd_measure.nulltest import devices
    monkeypatch.setattr(devices, "check_program", lambda *_: None)
    monkeypatch.setenv("PATH", "")
    d = devices.from_suite_spec({"adapter": "ffmpeg", "name": "f", "command": f'"{EXE}" -i {{input}} {{output}}'})
    assert cmdline.split(d.command)[0] == EXE


def test_the_plan_shows_a_command_that_has_other_braces(tmp_path):
    from dsd_measure import adapters, plan
    a = adapters.Cli("t", "sh -c 'echo {0} ${x}' {input} {output}")  # str.format raised on these; the run itself never did
    f = plan.device_facts(a)
    assert "echo {0} ${x}" in f["command"] and "{input}" not in f["command"]
