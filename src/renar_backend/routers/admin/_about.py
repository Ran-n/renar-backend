#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 17:19:06.270614
Revised: 2026/12/01 10:28:40.908305

The About card at the bottom of the admin panel's Site Settings page: what
this server is, which version and build, who made it, the publisher
(Breren, with its original logo), the licence, the third-party packages it
runs on, and where to report a problem.

The repositories are private, so no source, release or changelog link is
shown; a public one gets its row when a repository goes public. Third-party
packages are installed from PyPI on the server, not bundled in a release, so
their names, versions and licences are listed rather than their full texts.
"""

import html
import logging
import re
from dataclasses import dataclass
from functools import cache
from importlib.metadata import PackageNotFoundError, distribution, requires
from pathlib import Path
from urllib.parse import quote

from ... import update_check
from ._html import _LOGO_MARK_SVG

APP_NAME = "Renar Backend"
DESCRIPTION = "The server behind the Renar app: accounts, libraries, social and the admin panel."
AUTHOR = "Ran#"
AUTHOR_EMAIL = "ran.hash@proton.me"
COMPANY = "Breren"
COMPANY_URL = "https://breren.com"
# Served by main.py, same origin: the admin CSP allows only 'self' images.
LOGO_URL = "/breren-logo.svg"
LOGO_PX = 48  # the About rule's 40-56 px: the original logo needs the room
_log = logging.getLogger(__name__)
PBL_NAME = "PayBack License (PBL)"  # the licence's name when its LICENSE file can't be read
_LICENSE_FILE = Path(__file__).resolve().parents[4] / "LICENSE"
_PACKAGE = "renar-backend"
_REQUIREMENT_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*")
_BUILDS = {update_check.MODE_GIT: "Git checkout", update_check.MODE_TARBALL: "Release"}


@dataclass(frozen=True)
class Package:
    name: str
    version: str
    license: str


@cache
def license_name() -> str:
    """'PayBack License (PBL) v2.0', read from LICENSE's first two lines; the
    plain PBL name when the file can't be read or its first line is empty."""
    head = [line.strip() for line in license_text().splitlines()[:2]]
    if not head or not head[0]:
        return PBL_NAME
    version = re.match(r"Version\s+(\S+)", head[1]) if len(head) > 1 else None
    return f"{head[0]} v{version.group(1)}" if version else head[0]


@cache
def license_text() -> str:
    """LICENSE's text, or "" when it can't be read (logged once, at WARNING):
    the About card then shows the licence name without the full text."""
    try:
        return _LICENSE_FILE.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        _log.warning("LICENSE can't be read at %s; the About card shows its name only", _LICENSE_FILE, exc_info=True)
        return ""


def _license_details() -> str:
    text = license_text()
    if not text:
        return ""
    return (
        f"<details><summary>Read the license</summary>\n"
        f'          <pre class="about-license">{html.escape(text)}</pre></details>'
    )


def _license_of(meta) -> str:
    """The package's own licence statement: its SPDX expression, else its
    licence classifiers, else the first line of its License field."""
    if expression := meta.get("License-Expression"):
        return expression
    classifiers = [c.rsplit(" :: ", 1)[-1] for c in meta.get_all("Classifier") or [] if c.startswith("License ::")]
    if classifiers:
        return ", ".join(classifiers)
    field = (meta.get("License") or "").strip()
    return field.splitlines()[0] if field else "not stated; see its project page"


def _runtime_requirements(lines: list[str] | None) -> list[str]:
    """Names of the requirements that aren't behind an extra."""
    return [_REQUIREMENT_NAME.match(line).group(0) for line in lines or [] if "extra ==" not in line]


@cache
def runtime_packages() -> tuple[Package, ...]:
    """Every package the server runs on (the runtime dependency closure, no
    dev tools), sorted by name, with its version and licence."""
    seen: dict[str, Package] = {}
    pending = _runtime_requirements(requires(_PACKAGE))
    while pending:
        name = pending.pop()
        key = name.lower().replace("_", "-")
        if key in seen:
            continue
        try:
            dist = distribution(name)
        except PackageNotFoundError:
            continue  # a marker-excluded dependency (another platform): not installed, not run
        seen[key] = Package(dist.metadata["Name"], dist.version, _license_of(dist.metadata))
        pending += _runtime_requirements(dist.requires)
    return tuple(sorted(seen.values(), key=lambda p: p.name.lower()))


def _row(label: str, value: str) -> str:
    return f'<div class="about-row"><span class="about-label">{label}</span><span>{value}</span></div>'


def _packages_html() -> str:
    rows = "".join(
        f"<tr><td>{html.escape(p.name)}</td><td>{html.escape(p.version)}</td><td>{html.escape(p.license)}</td></tr>"
        for p in runtime_packages()
    )
    return (
        f"<details><summary>Third-party packages ({len(runtime_packages())})</summary>"
        f"<table><thead><tr><th>Package</th><th>Version</th><th>License</th></tr></thead>"
        f"<tbody>{rows}</tbody></table></details>"
    )


def about_card() -> str:
    from ...main import backend_version  # main imports the admin routers: resolve at call time

    version = backend_version()
    build = _BUILDS.get(update_check.mode_of(), "Unknown")
    report = f"mailto:{AUTHOR_EMAIL}?subject={quote(f'{APP_NAME} {version} problem')}"
    return f"""
    <section class="card about-card" aria-labelledby="about-title">
      <div class="card-header"><span class="card-title" id="about-title">About</span></div>
      <div class="about-body">
        <div class="about-app">
          <div class="logo mark" aria-hidden="true">{_LOGO_MARK_SVG}</div>
          <p class="about-lead"><strong>{APP_NAME}</strong> &middot; {html.escape(DESCRIPTION)}</p>
        </div>
        {_row("Version", f"{html.escape(version)} &middot; {build}")}
        {_row("Author", f'{AUTHOR} &middot; <a href="mailto:{AUTHOR_EMAIL}">{AUTHOR_EMAIL}</a>')}
        <a class="about-company" href="{COMPANY_URL}" rel="noopener">
          <img src="{LOGO_URL}" width="{LOGO_PX}" height="{LOGO_PX}" alt="{COMPANY} logo">
          <span>Made by <strong>{COMPANY}</strong><br><span class="about-sub">breren.com</span></span>
        </a>
        {_row("License", html.escape(license_name()))}
        {_license_details()}
        {_row("Problems", f'<a href="{report}">Report a problem</a>')}
        {_packages_html()}
      </div>
    </section>"""


ABOUT_CSS = """
    .about-body { padding: 1rem 1.5rem; display: grid; gap: .55rem; }
    .about-app { display: flex; align-items: center; gap: .8rem; margin-bottom: .25rem; }
    .about-lead { margin: 0; color: var(--text-2); }
    .about-card a { color: var(--accent); }
    .about-card a.about-company { color: var(--text); }
    .about-row { display: flex; gap: .75rem; flex-wrap: wrap; }
    .about-label { min-width: 6rem; color: var(--text-3); font-size: .8rem; text-transform: uppercase;
                   letter-spacing: .06em; padding-top: .1rem; }
    .about-company { display: flex; align-items: center; gap: .8rem; color: var(--text);
                     text-decoration: none; margin: .35rem 0; }
    .about-sub { color: var(--text-3); font-size: .82rem; }
    .about-card details summary { cursor: pointer; color: var(--text-2); margin-top: .35rem; }
    .about-card details table { margin-top: .5rem; }
    .about-license { white-space: pre-wrap; max-height: 24rem; overflow: auto; font-size: .78rem;
                     color: var(--text-2); background: var(--surface-hi); padding: .75rem; border-radius: 8px; }
"""
