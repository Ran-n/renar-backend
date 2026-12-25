#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.199429
Revised: 2026/12/25 13:56:21.199429

Turns one HTTP answer into what the contract keeps of it: the status, the headers that matter and the body.

A JSON body is kept whole, with the placeholders of rules.py. A page of the admin panel is summed up as its title
and its forms (where they post and which fields they send), because its markup is not part of the contract. A
picture or an archive is kept as its type and first bytes: the bytes themselves come from an image or archive
library and differ between two correct servers. A file served as stored is kept with its length and hash too.
README.md, "What is not compared", says the same for readers.
"""

import json
from html.parser import HTMLParser
from http.cookies import CookieError, SimpleCookie

import httpx
import rules
from blake3 import blake3

# The headers a client or a browser acts on. Anything else (date, server, content-length) is left out.
KEPT_HEADERS = (
    "content-type",
    "location",
    "x-page-size",
    "x-catalog-partial",
    "cache-control",
    "www-authenticate",
    "content-disposition",
    "content-security-policy",
    "referrer-policy",
    "x-content-type-options",
    "x-frame-options",
    "strict-transport-security",
    "access-control-allow-origin",
    "access-control-allow-credentials",
    "access-control-expose-headers",
    "access-control-allow-methods",
    "access-control-allow-headers",
)
_MAGIC_BYTES = 8
# Bodies an image or archive library writes anew: two correct servers differ in the bytes. Any other file (the
# icon, the logo, an uploaded app package) is served as stored and is compared by length and hash.
_REMADE = frozenset({"image/jpeg", "image/png", "image/webp", "application/x-7z-compressed"})
_COOKIE_FLAGS = ("path", "max-age", "samesite", "secure", "httponly", "domain")


class _Page(HTMLParser):
    """Collects a page's title and, for each form, its method, action and the names of its fields."""

    def __init__(self) -> None:
        super().__init__()
        self.title = ""
        self.forms: list[dict] = []
        self._in_title = False

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        found = dict(attrs)
        if tag == "title":
            self._in_title = True
        elif tag == "form":
            self.forms.append({
                "action": found.get("action") or "",
                "method": (found.get("method") or "get").lower(),
                "fields": [],
            })
        elif tag in ("input", "select", "textarea", "button") and self.forms and found.get("name"):
            self.forms[-1]["fields"].append(found["name"])

    def handle_endtag(self, tag: str) -> None:
        if tag == "title":
            self._in_title = False

    def handle_data(self, data: str) -> None:
        if self._in_title:
            self.title += data


def _page_summary(text: str) -> dict:
    page = _Page()
    page.feed(text)
    forms = [{**form, "fields": sorted(set(form["fields"]))} for form in page.forms]
    return {
        "title": page.title.strip(),
        "forms": sorted(forms, key=lambda form: (form["action"], form["method"])),
    }


def _cookie_summary(header: str) -> dict:
    """A Set-Cookie header as its name and flags. The value is a session and is never kept; whether it is empty
    (a sign-out) is."""
    try:
        cookie = SimpleCookie(header)
    except CookieError:
        return {"unreadable": header.split("=", 1)[0]}
    name, morsel = next(iter(cookie.items()))
    flags = {flag: morsel[flag] for flag in _COOKIE_FLAGS if morsel[flag] not in ("", False)}
    return {"name": name, "value": "<COOKIE>" if morsel.value else "", **flags}


def _headers(response: httpx.Response, run: rules.Run) -> dict:
    kept = {name: response.headers[name] for name in KEPT_HEADERS if name in response.headers}
    if "location" in kept:
        kept["location"] = rules.redirect_target(kept["location"], run)
    if "content-disposition" in kept:
        kept["content-disposition"] = rules.export_name(kept["content-disposition"])
    if "retry-after" in response.headers:
        kept["retry-after"] = rules.shaped_placeholder("SECONDS")(response.headers["retry-after"], run)
    cookies = [_cookie_summary(header) for header in response.headers.get_list("set-cookie")]
    if cookies:
        kept["set-cookie"] = sorted(cookies, key=lambda cookie: cookie.get("name", ""))
    return kept


def _body(response: httpx.Response, run: rules.Run, volatile: dict[str, str]) -> dict:
    """The body under the key of its kind: json, html, text, binary; nothing for an empty one."""
    kind = response.headers.get("content-type", "").split(";")[0].strip().lower()
    raw = response.content
    if not raw:
        return {}
    if kind == "application/json" or kind.endswith("+json"):
        try:
            return {"json": rules.normalised(json.loads(raw), run, volatile)}
        except ValueError:
            return {"text": response.text}
    if kind == "text/html":
        return {"html": _page_summary(response.text)}
    if kind.startswith("text/"):
        return {"text": response.text}
    binary = {"starts": raw[:_MAGIC_BYTES].hex(), "empty": False}
    if kind not in _REMADE:
        binary |= {"length": len(raw), "blake3": blake3(raw).hexdigest()}
    return {"binary": binary}


def summed_up(response: httpx.Response, run: rules.Run, volatile: dict[str, str]) -> dict:
    """What the contract keeps of `response`."""
    return {
        "status": response.status_code,
        "headers": _headers(response, run),
        **_body(response, run, volatile),
    }


def differences(recorded: object, got: object, path: str = "") -> list[str]:
    """Every place the two differ, one line each: `path: recorded X, got Y`. Lists are compared in order,
    because the order of an answer is part of it."""
    if isinstance(recorded, dict) and isinstance(got, dict):
        found: list[str] = []
        for key in sorted(recorded.keys() | got.keys()):
            where = f"{path}.{key}" if path else str(key)
            if key not in got:
                found.append(f"{where}: recorded {_short(recorded[key])}, missing in the answer")
            elif key not in recorded:
                found.append(f"{where}: not recorded, the answer has {_short(got[key])}")
            else:
                found += differences(recorded[key], got[key], where)
        return found
    if isinstance(recorded, list) and isinstance(got, list):
        found = [] if len(recorded) == len(got) else [f"{path}: recorded {len(recorded)} items, got {len(got)}"]
        for index, (left, right) in enumerate(zip(recorded, got, strict=False)):
            found += differences(left, right, f"{path}.{index}")
        return found
    # 1 and 1.0, or 1 and true, are different answers to a typed client.
    same = type(recorded) is type(got) and recorded == got
    return [] if same else [f"{path}: recorded {_short(recorded)}, got {_short(got)}"]


def _short(value: object, limit: int = 160) -> str:
    text = json.dumps(value, ensure_ascii=False, sort_keys=True)
    return text if len(text) <= limit else text[:limit] + "…"
