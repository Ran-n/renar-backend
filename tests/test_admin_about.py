#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 17:19:06.174370
Revised: 2026/12/14 03:00:18.640589

The About card on the admin Site Settings page: name, version and build,
author, the publisher Breren with its original logo, the licence with its
text, every runtime package with its licence, and a way to report a problem.
"""

import html
from pathlib import Path

import pytest

from renar_backend import update_check
from renar_backend.backend_version import backend_version
from renar_backend.routers.admin import _about

_ROOT = Path(__file__).resolve().parent.parent
_BRAND_ORIGINAL = _ROOT.parent.parent / "breren" / "public" / "icons" / "breren-logo.svg"


def _settings_page(client, admin) -> str:
    response = client.get("/admin/settings", headers=admin)
    assert response.status_code == 200
    return response.text


def test_the_settings_page_ends_with_the_about_card(client, admin_enabled):
    page = _settings_page(client, admin_enabled)
    card = page[page.index('class="card about-card"') :]
    assert page.index("</form>") < page.index('class="card about-card"')
    assert "Renar Backend" in card and backend_version() in card
    assert '<div class="logo mark" aria-hidden="true"><svg' in card  # the app's own icon
    assert "Ran#" in card and "mailto:ran.hash@proton.me" in card
    assert '<a class="about-company" href="https://breren.com"' in card
    assert '<img src="/breren-logo.svg" width="48" height="48" alt="Breren logo">' in card
    assert "PayBack License (PBL) v2.0" in card
    assert html.escape(_about.license_text()[:200]) in card
    assert "subject=Renar%20Backend%20" in card


def test_the_build_names_how_this_copy_was_installed(client, admin_enabled, monkeypatch):
    for mode, label in ((update_check.MODE_GIT, "Git checkout"), (update_check.MODE_TARBALL, "Release")):
        monkeypatch.setattr(update_check, "mode_of", lambda mode=mode: mode)
        assert f"{backend_version()} &middot; {label}" in _settings_page(client, admin_enabled)
    monkeypatch.setattr(update_check, "mode_of", lambda: "something else")
    assert "&middot; Unknown" in _settings_page(client, admin_enabled)


def test_the_logo_is_the_original_served_from_this_origin(client):
    response = client.get("/breren-logo.svg")
    assert response.status_code == 200
    assert response.headers["content-type"] == "image/svg+xml"
    assert response.content == (_ROOT / "src" / "renar_backend" / "static" / "breren-logo.svg").read_bytes()
    assert b"prefers-color-scheme: dark" in response.content  # the full logo, both palettes


@pytest.mark.skipif(not _BRAND_ORIGINAL.exists(), reason="the breren site repository isn't next to this one")
def test_the_logo_is_byte_identical_to_the_breren_site_s():
    assert (_ROOT / "src" / "renar_backend" / "static" / "breren-logo.svg").read_bytes() == _BRAND_ORIGINAL.read_bytes()


def test_the_license_name_is_read_from_the_license_file():
    assert _about.license_name() == "PayBack License (PBL) v2.0"


def test_runtime_packages_are_the_runtime_closure_with_licences():
    packages = {p.name.lower(): p for p in _about.runtime_packages()}
    assert {"fastapi", "sqlalchemy", "uvicorn", "starlette"} <= packages.keys()
    assert not {"pytest", "hypothesis", "bandit", "locust"} & packages.keys()  # dev tools aren't run on the server
    assert all(p.license for p in packages.values())
    names = [p.name.lower() for p in _about.runtime_packages()]
    assert names == sorted(names)


def test_a_dependency_not_installed_here_is_left_out(monkeypatch):
    real = _about.requires
    monkeypatch.setattr(_about, "requires", lambda name: [*real(name), 'not-a-real-package>=1; sys_platform == "x"'])
    _about.runtime_packages.cache_clear()
    try:
        assert "not-a-real-package" not in {p.name for p in _about.runtime_packages()}
    finally:
        _about.runtime_packages.cache_clear()


class _Meta(dict):
    def get_all(self, key):
        return self.get(key + "s")


@pytest.mark.parametrize(
    ("meta", "expected"),
    [
        ({"License-Expression": "MIT OR Apache-2.0"}, "MIT OR Apache-2.0"),
        ({"Classifiers": ["License :: OSI Approved :: BSD License", "Topic :: X"]}, "BSD License"),
        ({"License": "  The ISC License\nlong text"}, "The ISC License"),
        ({}, "not stated; see its project page"),
    ],
    ids=["spdx", "classifier", "field", "none"],
)
def test_a_package_s_licence_comes_from_what_it_states(meta, expected):
    assert _about._license_of(_Meta(meta)) == expected


def test_the_packages_list_is_collapsed_and_escaped(monkeypatch):
    monkeypatch.setattr(_about, "runtime_packages", lambda: (_about.Package("a<b", "1.0", "MIT & co"),))
    block = _about._packages_html()
    assert block.startswith("<details><summary>Third-party packages (1)</summary>")
    assert "a&lt;b" in block and "MIT &amp; co" in block


@pytest.fixture
def cleared_license_caches():
    """The license name and text are cached per process: clear both around a test."""
    _about.license_name.cache_clear()
    _about.license_text.cache_clear()
    yield
    _about.license_name.cache_clear()
    _about.license_text.cache_clear()


def test_a_missing_license_file_still_renders_the_card(monkeypatch, tmp_path, caplog, cleared_license_caches):
    """An installed copy has no LICENSE where the source tree keeps it: the
    About card must still render, with the licence name and no full text."""
    import logging

    monkeypatch.setattr(_about, "_LICENSE_FILE", tmp_path / "LICENSE")
    with caplog.at_level(logging.WARNING, logger=_about.__name__):
        card = _about.about_card()
        _about.about_card()  # the warning is logged once, not per render
    assert "PayBack License (PBL)" in card and "Read the license" not in card
    assert caplog.text.count("LICENSE can't be read") == 1
    assert _about.license_text() == ""


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("PayBack License\n", "PayBack License"),  # no version line at all
        ("\n", _about.PBL_NAME),  # an empty first line
        ("PayBack License\nnot a version line\n", "PayBack License"),
        ("PayBack License\nVersion 3.1\n", "PayBack License v3.1"),
    ],
)
def test_license_name_copes_with_a_short_or_odd_license_file(
    monkeypatch, tmp_path, text, expected, cleared_license_caches
):
    path = tmp_path / "LICENSE"
    path.write_text(text, encoding="utf-8")
    monkeypatch.setattr(_about, "_LICENSE_FILE", path)
    assert _about.license_name() == expected


def test_license_name_of_an_unreadable_file_is_the_plain_name(monkeypatch, tmp_path, cleared_license_caches):
    monkeypatch.setattr(_about, "_LICENSE_FILE", tmp_path / "missing")
    assert _about.license_name() == _about.PBL_NAME
