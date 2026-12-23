"""Plain-language text for the page: step names, error messages, time in words.

The engine's own names (``tone_15k``) and messages stay in the log and the report; the page says
what is happening in words a person who is not an engineer can follow.
"""

import re

#: what each test does, in plain words (the ids are the engine's ``--only`` names)
STEP_NAMES = {
    "reference_floor": "Checking how quiet the measurement itself is",
    "levels": "Measuring output level and gain",
    "thdn_freq": "Measuring distortion at several pitches",
    "frequency_response": "Measuring how evenly it reproduces low and high pitches",
    "impulse": "Measuring how it handles a sharp click",
    "noise": "Measuring background noise",
    "imd": "Measuring distortion when two tones play together",
    "multitone": "Measuring many tones at once",
    "tone_15k": "Playing a high tone and checking it",
    "jtest": "Measuring timing wobble (jitter)",
    "polarity": "Checking that the sound is not turned upside down",
    "stability": "Checking that it stays steady over time",
    "crosstalk": "Measuring leakage between the left and right channels",
    "imd_sweep": "Measuring distortion across a range of pitches",
    "alias_tones": "Checking for false tones from very high frequencies",
    "image_rejection": "Checking for mirror-image tones",
    "overload": "Checking how it behaves when pushed too loud",
    "rate_table": "Measuring at other DSD speeds",
}

TIME_WORDS = {
    "quick": "A quick check usually takes a few minutes.",
    "full": "A full analysis takes much longer, often an hour or more. You can leave it running and come back.",
}

_STEP_ID = re.compile(r"\b([a-z][a-z0-9_]+)\b")

#: (pattern in the engine's message, plain sentence); the first match wins
_ERRORS = [
    (r"interrupted", "This measurement was cut short because dsd-measure was closed while it was running. "
                     "Press Run again to start it once more."),
    (r"longer than the time limit", "This measurement was stopped because it took longer than the time limit. "
                                    "A Quick check is faster; or try a different converter."),
    (r"no report was written", "The measurement ended without producing a report. Press Run again; "
                               "if it happens again, open Details to see what the converter said."),
    (r"no result was written", "The file could not be analysed and no result was written. "
                               "Check that it plays in another program, then try again."),
    (r"not enough free disk|no space", "There is not enough free space on this computer's disk. "
                                       "Free about 1 GB, or delete some saved results below, then try again."),
    (r"internal error", "Something went wrong inside dsd-measure. Press Run again; "
                        "if it keeps happening, report it with the Details text."),
    (r"exit code", "The converter program stopped part way through. Open Details to see what it said, "
                   "and check that it can read DSD files."),
    (r"not found|no such file|not installed|cannot be run", "A program this measurement needs was not found. "
                                                            "Install it, or choose another converter."),
]


def step_name(message):
    """Plain name for a progress line or log line that mentions a test id, or ``""``."""
    for m in _STEP_ID.finditer(message or ""):
        if m.group(1) in STEP_NAMES:
            return STEP_NAMES[m.group(1)]
    return ""


def plain_error(error):
    """One or two plain sentences for an engine error text; the original stays in the details.

    A message the engine wrote for people (it says what to do) is kept after a short lead-in.
    """
    if not error:
        return ""
    for pat, text in _ERRORS:
        if re.search(pat, error, re.I):
            return text
    return f"The measurement stopped. The program said: {error.rstrip('.')}. Open Details for more."


#: the API's refusals, in plain words
API_ERRORS = {
    "a measurement is already running": "Another measurement is still running. Wait for it to finish, or press Cancel on it first.",
    "not enough free disk space": "There is not enough free space on this computer's disk. Free about 1 GB, or delete some saved results, then try again.",
    "unknown profile or converter": "That converter is no longer available. Reload the page and choose again.",
    "no such run": "That saved result no longer exists. It may have been deleted.",
}


def plain_api_error(msg):
    return API_ERRORS.get(msg, msg)
