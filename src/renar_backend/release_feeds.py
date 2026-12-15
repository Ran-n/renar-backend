#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 00:49:54.197286
Revised: 2026/12/15 15:46:36.409261

The latest release, as the forges report it: GitHub's "latest release" JSON and
GitLab's "latest release permalink" JSON (`settings.update_feeds`, in that order), read
for the admin panel's Server Update page in both update modes.

Every feed is asked. A feed that can't be reached, or answers something unusable, is
logged at WARNING with its forge and left out; the others decide. When none answers,
the check fails and can be retried. When two answer with different newest tags, nothing
is offered ("the forges disagree"), so one forge being hijacked or lagging can't decide
the update alone while the other answers. With the other down, the one that answers
does decide: the release signature (checked before anything is installed) is what
stands between a hijacked forge and the server then. The release used is the first feed's in list order that answered:
its notes, page and asset links. GitHub's release JSON names no commit, so the forges
are compared by tag; what the tag holds is checked against the signed release tarball
before a git checkout moves to it (update_check.prepare()).
"""

import logging
from dataclasses import dataclass, field
from urllib.parse import urlparse

import httpx

_log = logging.getLogger(__name__)


class FeedError(Exception):
    """No usable answer: ``retryable`` when it's worth asking again later."""

    def __init__(self, message: str, *, retryable: bool) -> None:
        super().__init__(message)
        self.retryable = retryable


@dataclass
class Release:
    tag: str
    forge: str  # the host that answered, e.g. "api.github.com"
    page_url: str = ""
    notes: str = ""
    assets: dict[str, str] = field(default_factory=dict)  # download URL by file name


def forge_of(url: str) -> str:
    return urlparse(url).netloc or url


def latest(client: httpx.Client, feeds: list[str]) -> Release:
    """The newest release every answering feed agrees on; FeedError otherwise."""
    answers: list[Release] = []
    failures: list[str] = []
    for url in feeds:
        try:
            answers.append(_read(client, url))
        except (httpx.HTTPError, ValueError, KeyError, TypeError) as exc:
            _log.warning("release feed %s is unusable, the other forges decide: %s", forge_of(url), exc)
            failures.append(f"{forge_of(url)}: {exc}")
    if not answers:
        raise FeedError(f"Couldn't check for updates ({'; '.join(failures)}).", retryable=True)
    tags = {release.tag for release in answers}
    if len(tags) > 1:
        named = ", ".join(f"{release.forge} says {release.tag}" for release in answers)
        _log.warning("the forges disagree about the latest release: %s", named)
        raise FeedError(f"The forges disagree about the latest release ({named}); try again later.", retryable=True)
    _log.info("latest release %s, from %s", answers[0].tag, ", ".join(r.forge for r in answers))
    return answers[0]


def _read(client: httpx.Client, url: str) -> Release:
    response = client.get(url, headers={"Accept": "application/json"})
    response.raise_for_status()
    data = response.json()
    if not isinstance(data, dict) or not isinstance(data.get("tag_name"), str):
        raise ValueError("the answer has no tag_name")
    if "assets" in data and isinstance(data["assets"], dict):
        return _gitlab(data, forge_of(url))
    return _github(data, forge_of(url))


def _list_of(value: object) -> list:
    """``value`` when the answer holds a list there, else an empty one."""
    return value if isinstance(value, list) else []


def _texts(*values: object) -> bool:
    """Whether every value is non-empty text: an asset's name and address."""
    return all(isinstance(value, str) and value for value in values)


def _https(value: object) -> bool:
    """Whether ``value`` is an https address: a forge's answer is shown as a link in
    the admin panel and fetched by the updater, so a ``javascript:`` or plain-http
    address from a hijacked feed is dropped."""
    return isinstance(value, str) and urlparse(value).scheme == "https" and bool(urlparse(value).netloc)


def _page(value: object) -> str:
    """The release page's address, or "" when it isn't https."""
    return value if _https(value) else ""


def _github(data: dict, forge: str) -> Release:
    """GitHub's shape, which Forgejo/Codeberg share: assets is a list of {name, browser_download_url}."""
    assets = {
        a["name"]: a["browser_download_url"]
        for a in _list_of(data.get("assets"))
        if isinstance(a, dict) and _texts(a.get("name")) and _https(a.get("browser_download_url"))
    }
    return Release(data["tag_name"].strip(), forge, _page(data.get("html_url")), str(data.get("body") or ""), assets)


def _gitlab(data: dict, forge: str) -> Release:
    """GitLab's shape: assets.links is a list of {name, direct_asset_url or url}."""
    assets = {
        link["name"]: link.get("direct_asset_url") or link["url"]
        for link in _list_of(data["assets"].get("links"))
        if isinstance(link, dict)
        and _texts(link.get("name"))
        and _https(link.get("direct_asset_url") or link.get("url"))
    }
    links = data.get("_links")
    page = _page(links.get("self") if isinstance(links, dict) else None)
    return Release(data["tag_name"].strip(), forge, page, str(data.get("description") or ""), assets)
