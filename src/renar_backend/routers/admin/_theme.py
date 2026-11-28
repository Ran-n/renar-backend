#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:29:07.373364
Revised: 2026/11/25 13:46:40.786053

The admin panel's two color schemes (dark and light) as CSS custom
properties. Dark is the app's Gruvbox theme, light its Gruvbox light
counterpart; the page follows the browser's preference
(``prefers-color-scheme``), there is no switch. Accents used as text are
lightened (dark) or darkened (light) from the app's values until every
pair below reads at WCAG AA contrast (tests/test_admin_theme.py).
"""

DARK = {
    "--bg": "#282828",
    "--surface": "#3c3836",
    "--surface-hi": "#433e3b",
    "--border": "#665c54",
    "--border-sub": "#504945",
    "--text": "#ebdbb2",
    "--text-2": "#d5c4a1",
    "--text-3": "#bdae93",
    "--accent": "#fabd2f",
    "--orange": "#feb67c",
    "--red": "#ffaa9e",
    "--green": "#c3c640",
    "--blue": "#b4d2c6",
    "--purple": "#eebfcc",
    "--off": "#a89984",
}

LIGHT = {
    "--bg": "#fbf1c7",
    "--surface": "#f9f5d7",
    "--surface-hi": "#ebdbb2",
    "--border": "#a89984",
    "--border-sub": "#ebdbb2",
    "--text": "#282828",
    "--text-2": "#3c3836",
    "--text-3": "#504945",
    "--accent": "#7a4d00",
    "--orange": "#8f2f02",
    "--red": "#9d0006",
    "--green": "#565300",
    "--blue": "#055061",
    "--purple": "#7a3560",
    "--off": "#7c6f64",
}


# Each accent's washes: the background of a pill or button, the same one
# hovered, and a border.
_ACCENTS = ("--accent", "--orange", "--red", "--green", "--blue", "--purple")
WASH_PERCENT = {"-bg": 8, "-bg-hi": 12, "-line": 40}


def _washes() -> str:
    lines = "".join(
        f"      {accent}{suffix}: color-mix(in srgb, var({accent}) {percent}%, transparent);\n"
        for accent in _ACCENTS
        for suffix, percent in WASH_PERCENT.items()
    )
    return f"    :root {{\n{lines}    }}\n"


def _root(scheme: str, tokens: dict[str, str]) -> str:
    lines = "".join(f"      {name}: {value};\n" for name, value in tokens.items())
    # color-scheme: native form chrome (date pickers, number spinners,
    # scrollbars) follows the same scheme as the page.
    return f"    :root {{\n      color-scheme: {scheme};\n{lines}    }}\n"


THEME_CSS = (
    f"{_root('dark', DARK)}    @media (prefers-color-scheme: light) {{\n{_root('light', LIGHT)}    }}\n{_washes()}"
)
