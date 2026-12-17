"""Splitting, quoting and locating a converter command on POSIX and on Windows.

POSIX behaviour is ``shlex`` and is unchanged. On Windows a backslash is a path separator, not an escape, so
``shlex.split`` in POSIX mode would eat it (``C:\\Tools\\sox.exe`` becomes ``C:Toolssox.exe``). The Windows
rules here are those of the C runtime (``CommandLineToArgvW``): double quotes group, a backslash is literal unless it
precedes a double quote. Every function takes ``windows`` (default: the running system) so the Windows rules are
tested on Linux.
"""
import os
import shlex
import shutil
import subprocess
import sys


def is_windows(windows=None):
    return sys.platform == "win32" if windows is None else bool(windows)


def split(command, windows=None):
    """Split a command template into words; raises ``ValueError`` on an unclosed quote."""
    if not is_windows(windows):
        return shlex.split(command)
    words, cur, have, quoted, i, n = [], [], False, False, 0, len(command)
    while i < n:
        c = command[i]
        if c == "\\":
            j = i
            while j < n and command[j] == "\\":
                j += 1
            k = j - i
            if j < n and command[j] == '"':
                cur.append("\\" * (k // 2))
                if k % 2:
                    cur.append('"')
                    j += 1
                # an even run leaves the quote to be read as a delimiter next
            else:
                cur.append("\\" * k)
            have, i = True, j
        elif c == '"':
            quoted, have, i = not quoted, True, i + 1
        elif c in " \t\r\n" and not quoted:
            if have:
                words.append("".join(cur))
                cur, have = [], False
            i += 1
        else:
            cur.append(c)
            have, i = True, i + 1
    if quoted:
        raise ValueError("No closing quotation")
    if have:
        words.append("".join(cur))
    return words


def quote(word, windows=None):
    """Quote one word so that ``split`` reads it back as one word."""
    if not is_windows(windows):
        return shlex.quote(word)
    if word and not any(c in word for c in ' \t\r\n"&|<>^()%!'):
        return word
    out, k = [], 0
    for c in word:
        if c == "\\":
            k += 1
            continue
        if c == '"':
            out.append("\\" * (2 * k + 1) + '"')
        else:
            out.append("\\" * k + c)
        k = 0
    out.append("\\" * (2 * k))
    return '"' + "".join(out) + '"'


def has_dir(program, windows=None):
    """True when ``program`` names a path (it has a directory part) rather than a bare name for PATH."""
    return "/" in program or (
        is_windows(windows) and ("\\" in program or (len(program) > 1 and program[1] == ":")))


def find(program, windows=None):
    """The file ``program`` starts (a path, or a name looked up on PATH, with ``.exe`` by PATHEXT), or None."""
    if not program:
        return None
    if has_dir(program, windows):
        if os.path.isfile(program):
            return program
        if is_windows(windows) and not os.path.splitext(program)[1] and os.path.isfile(program + ".exe"):
            return program + ".exe"
        return None
    return shutil.which(program)


def popen_flags(windows=None):
    """Keyword arguments for ``subprocess.Popen`` that put the child in its own process group."""
    if is_windows(windows):
        return {"creationflags": getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0x200)}
    return {"start_new_session": True}
