#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:29:08.683865
Revised: 2026/12/01 10:28:32.264129

The admin panel's light and dark palettes: both define every token, every
text/background pair the pages use reads at WCAG AA contrast in both, and no
page brings a color of its own that only fits one of them.
"""

import re
from datetime import datetime
from pathlib import Path

import pytest

from renar_backend.routers.admin import _html, _theme, login, settings

SCHEMES = {"dark": _theme.DARK, "light": _theme.LIGHT}
TEXT = ("--text", "--text-2", "--accent", "--orange", "--red", "--green", "--blue", "--purple")
BACKGROUNDS = ("--bg", "--surface")
WASHED = ("--accent", "--orange", "--red", "--green", "--blue", "--purple")


def _rgb(value: str) -> tuple[float, ...]:
    return tuple(int(value[i : i + 2], 16) / 255 for i in (1, 3, 5))


def _luminance(rgb: tuple[float, ...]) -> float:
    r, g, b = (c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4 for c in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def _contrast(fg: tuple[float, ...], bg: tuple[float, ...]) -> float:
    high, low = sorted((_luminance(fg), _luminance(bg)), reverse=True)
    return (high + 0.05) / (low + 0.05)


def _over(top: tuple[float, ...], bottom: tuple[float, ...], percent: int) -> tuple[float, ...]:
    return tuple((t * percent + b * (100 - percent)) / 100 for t, b in zip(top, bottom, strict=True))


@pytest.fixture(params=sorted(SCHEMES))
def palette(request):
    return {name: _rgb(value) for name, value in SCHEMES[request.param].items()}


def test_both_schemes_define_the_same_tokens():
    assert set(_theme.DARK) == set(_theme.LIGHT)


@pytest.mark.parametrize("background", BACKGROUNDS)
@pytest.mark.parametrize("text", TEXT)
def test_text_reads_at_aa_on_every_card(palette, text, background):
    assert _contrast(palette[text], palette[background]) >= 4.5


@pytest.mark.parametrize("background", BACKGROUNDS)
def test_muted_text_reads_at_aa(palette, background):
    assert _contrast(palette["--text-3"], palette[background]) >= 4.5


@pytest.mark.parametrize("text", ["--text", "--text-2", "--accent"])
def test_text_reads_at_aa_on_hovered_rows_and_pills(palette, text):
    assert _contrast(palette[text], palette["--surface-hi"]) >= 4.5
    assert _contrast(palette[text], palette["--border-sub"]) >= 4.5


@pytest.mark.parametrize("row", ["--surface", "--surface-hi"])  # a row, and one hovered
@pytest.mark.parametrize("accent", WASHED)
def test_pills_and_tinted_buttons_read_at_aa(palette, accent, row):
    assert _contrast(palette[accent], palette[row]) >= 4.5
    for suffix in ("-bg", "-bg-hi"):
        wash = _over(palette[accent], palette[row], _theme.WASH_PERCENT[suffix])
        assert _contrast(palette[accent], wash) >= 4.5


def test_no_text_is_faded_below_its_palette():
    """Opacity undoes the contrast checked above."""
    assert _html._fmt_ts(datetime(2026, 11, 25, 9, 30)) == "25 Nov 2026 09:30"
    rule = settings._SETTINGS_CSS.split(".tag-remove {", 1)[1].split("}", 1)[0]
    assert "opacity" not in rule


def test_solid_buttons_read_at_aa(palette):
    assert _contrast(palette["--bg"], palette["--accent"]) >= 4.5


def test_status_dots_stand_out(palette):
    assert _contrast(palette["--off"], palette["--surface"]) >= 3


def test_the_page_follows_the_browser():
    css = _html._BASE_CSS
    assert "color-scheme: dark;" in css
    light = css.split("@media (prefers-color-scheme: light)", 1)[1]
    assert "color-scheme: light;" in light and f"--bg: {_theme.LIGHT['--bg']};" in light


def test_no_page_has_a_color_outside_the_palettes():
    """A literal color fits one scheme only. The renar mark's own tile, the
    brand badges (users.py) and the enrolment QR code (black on white in both
    schemes, which scanners need; enrol.py) are the exceptions."""
    admin = Path(login.__file__).parent
    stray = []
    for path in admin.glob("*.py"):
        if path.name in {"_theme.py", "users.py"}:
            continue
        source = path.read_text(encoding="utf-8").replace("#17191a", "")
        stray += [(path.name, color) for color in re.findall(r"#[0-9a-fA-F]{6}\b|rgba\((?!0, ?0, ?0)[^)]*\)", source)]
    assert stray == []


def test_sign_in_page_shows_the_mark_on_its_own_tile(client, admin_enabled):
    assert ".logo.mark { background: #17191a; }" in client.get("/admin/login").text


def test_enrolment_page_follows_the_browser_and_keeps_its_qr_scannable():
    """Both schemes come from the shared CSS; the QR code is black on white in
    either, since an authenticator app needs that contrast to read it."""
    from renar_backend.routers.admin import enrol

    page = enrol._page("ada", "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP")
    assert "@media (prefers-color-scheme: light)" in page and "color-scheme: dark;" in page
    assert ".qr { align-self: center; background: #fff;" in page
    assert 'fill="#000"' in page or "#000" in page.split('<div class="qr">', 1)[1]
