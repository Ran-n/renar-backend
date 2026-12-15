#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:47:57.665849
Revised: 2026/12/14 04:36:22.345518

The backend's version: the installed package's, or pyproject.toml's in a
source checkout. Its own small module, so the User-Agent and the admin pages
can read it without importing main, which builds the whole app.
"""

import logging
import tomllib
from importlib.metadata import PackageNotFoundError
from importlib.metadata import version as _pkg_version
from pathlib import Path

_log = logging.getLogger(__name__)


def backend_version() -> str:
    """Installed package version; falls back to pyproject.toml for source checkouts."""
    try:
        return _pkg_version("renar-backend")
    except PackageNotFoundError:
        _log.debug("renar-backend is not installed; reading its version from pyproject.toml")
    pyproject = Path(__file__).resolve().parents[2] / "pyproject.toml"
    try:
        with pyproject.open("rb") as f:
            return tomllib.load(f)["project"]["version"]
    except (OSError, KeyError):
        _log.warning("backend version unknown: no dist metadata or pyproject.toml")
        return "unknown"
