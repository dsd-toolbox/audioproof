"""WCAG 2.x contrast of the UI palette (light and dark), read from style.css."""

import re
from pathlib import Path

import pytest

CSS = (Path(__file__).parents[1] / "src/dsd_measure/webui/static/style.css").read_text(encoding="utf-8")


def tokens(block):
    out = {}
    for name, h in re.findall(r"--([a-z-]+):(#[0-9a-fA-F]{3,6})", block):
        out[name] = "#" + "".join(c * 2 for c in h[1:]) if len(h) == 4 else h
    return out


def palettes():
    light = tokens(re.search(r":root\{([^}]*)\}", CSS).group(1))
    dark = {**light, **tokens(re.search(r"prefers-color-scheme:dark\)\{:root\{([^}]*)\}", CSS).group(1))}
    return {"light": light, "dark": dark}


def lum(h):
    c = [int(h[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    c = [v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4 for v in c]
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def ratio(a, b):
    la, lb = sorted((lum(a), lum(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


PAIRS = [("fg", "bg"), ("muted", "bg"), ("fg", "card"), ("muted", "card"), ("accent-fg", "accent"),
         ("accent", "bg"), ("bad", "bg"), ("best", "bg"), ("best", "card")]


@pytest.mark.parametrize("theme", ["light", "dark"])
@pytest.mark.parametrize("fg,bg", PAIRS)
def test_text_contrast_at_least_4_5(theme, fg, bg):
    p = palettes()[theme]
    assert ratio(p[fg], p[bg]) >= 4.5, (theme, fg, bg, round(ratio(p[fg], p[bg]), 2))


@pytest.mark.parametrize("theme", ["light", "dark"])
def test_borders_are_visible_3_to_1_for_controls(theme):
    p = palettes()[theme]
    assert ratio(p["accent"], p["bg"]) >= 3.0  # focus ring colour


def test_ratio_function_known_answers():
    assert ratio("#000000", "#ffffff") == pytest.approx(21.0)
    assert ratio("#777777", "#ffffff") < 4.5  # a failing pair is detected
    assert ratio("#ffffff", "#ffffff") == pytest.approx(1.0)
