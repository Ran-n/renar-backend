#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:18:22.260713
Revised: 2026/12/20 17:56:50.790536

Item 66: the streaming services TMDB lists, for the watch place picker.

TMDB's movie and TV lists are merged by provider id (the lower display priority
wins, overall and per country) and kept in memory for 24 hours; in_countries puts the
services of the reader's countries first. The media servers and "Pirated" TMDB doesn't list are in
own_services.py, always known, TMDB up or not. A service the server doesn't know yet is
added by store_provider (an import's watch, with TMDB's name) or ensure_provider (with
the name the caller has), when TMDB lists its id; a service picked from the list for a
watch is added by ensure_listed_provider, with TMDB's name. store_provider raises
ProviderListUnavailable when TMDB can't be asked, the one case a caller may need to tell
apart from "not listed". An id TMDB doesn't list is never stored, so no caller can add
rows of its own.
"""

import logging
import threading
import time
from collections.abc import Collection
from dataclasses import dataclass, field, replace

from fastapi import HTTPException
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.orm import Session

from ..models import StreamingProvider
from .own_services import own_service
from .tmdb_http import IMAGE_BASE, tmdb_get

_log = logging.getLogger(__name__)

CACHE_SECONDS = 24 * 60 * 60
LOGO_BASE = f"{IMAGE_BASE}/w92"
LIST_PATHS = ("/watch/providers/movie", "/watch/providers/tv")
NAME_MAX = 100
_NO_PRIORITY = 10**9


@dataclass(frozen=True)
class Provider:
    id: int
    name: str
    logo_path: str | None
    display_priority: int
    country_priorities: dict[str, int] = field(default_factory=dict)  # by two-letter country code


_lock = threading.Lock()  # guards _cached
_fetch_lock = threading.Lock()  # one fetch at a time: callers finding the cache expired wait for it
_cached: tuple[float, list[Provider]] | None = None


def logo_url(logo_path: str | None) -> str | None:
    return f"{LOGO_BASE}{logo_path.strip()}" if logo_path and logo_path.strip() else None


def _is_rank(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _country_priorities(item: dict) -> dict[str, int]:
    raw = item.get("display_priorities")
    return {code: rank for code, rank in raw.items() if _is_rank(rank)} if isinstance(raw, dict) else {}


def _entries(data: dict) -> list[Provider]:
    found: list[Provider] = []
    results = data.get("results")
    for item in results if isinstance(results, list) else []:
        provider_id = item.get("provider_id") if isinstance(item, dict) else None
        name = item.get("provider_name") if isinstance(item, dict) else None
        if not (isinstance(provider_id, int) and not isinstance(provider_id, bool) and isinstance(name, str)):
            _log.debug("skipping malformed watch provider entry: %.120r", item)
            continue
        priority = item.get("display_priority")
        logo = item.get("logo_path") if isinstance(item.get("logo_path"), str) else None
        found.append(
            Provider(
                provider_id,
                name.strip()[:NAME_MAX] or "?",
                logo,
                priority if _is_rank(priority) else _NO_PRIORITY,
                _country_priorities(item),
            )
        )
    return found


def _merge(one: Provider, other: Provider) -> Provider:
    """The entry with the lower display priority, with each country's lower priority of the two."""
    best = other if other.display_priority < one.display_priority else one
    ranks = dict(one.country_priorities)
    for code, rank in other.country_priorities.items():
        ranks[code] = min(rank, ranks.get(code, rank))
    return replace(best, country_priorities=ranks)


def _fetch() -> list[Provider]:
    """Both lists merged by id. A TMDB failure raises its HTTPException."""
    merged: dict[int, Provider] = {}
    for path in LIST_PATHS:
        for provider in _entries(tmdb_get(path)):
            current = merged.get(provider.id)
            merged[provider.id] = provider if current is None else _merge(current, provider)
    return sorted(merged.values(), key=lambda p: (p.display_priority, p.name))


def _fresh() -> list[Provider] | None:
    with _lock:
        if _cached is not None and time.monotonic() - _cached[0] < CACHE_SECONDS:
            return list(_cached[1])
    return None


def all_providers() -> list[Provider]:
    """The merged services, ordered by TMDB's display priority, for 24 hours.
    On expiry one caller fetches; the others wait and take its result."""
    global _cached
    if (fresh := _fresh()) is not None:
        return fresh
    with _fetch_lock:
        if (fresh := _fresh()) is not None:  # another caller fetched while this one waited
            return fresh
        providers = _fetch()
        with _lock:
            _cached = (time.monotonic(), providers)
    return list(providers)


def in_countries(providers: list[Provider], countries: Collection[str]) -> list[Provider]:
    """The same services, the ones offered in any of `countries` first, by their best priority there; the
    others keep their order after them. None is left out: people watch abroad, and the search must find it."""

    def rank(provider: Provider) -> int:
        return min((provider.country_priorities.get(code, _NO_PRIORITY) for code in countries), default=_NO_PRIORITY)

    return sorted(providers, key=rank)


class ProviderListUnavailable(Exception):
    """TMDB could not be asked whether it lists a service (it is down or refused the request)."""


def _row_to_store(provider_id: int, name: str) -> dict[str, str | None] | None:
    """The name and logo a service is first stored with; None when neither we nor TMDB list it."""
    own = own_service(provider_id)
    if own is not None:
        return {"name": own.name, "logo_path": None}
    try:
        listed = next((p for p in all_providers() if p.id == provider_id), None)
    except HTTPException as exc:
        raise ProviderListUnavailable(str(exc.detail)) from exc
    if listed is None:
        return None
    return {"name": name.strip()[:NAME_MAX] or listed.name, "logo_path": listed.logo_path}


def store_provider(db: Session, provider_id: int, name: str) -> StreamingProvider | None:
    """The stored service with this id, stored first with `name` (TMDB's name when empty) if TMDB
    lists it; None when TMDB doesn't list it. Raises ProviderListUnavailable when TMDB can't be
    asked, the one case that differs from "not listed" and that a caller may need to tell apart."""
    stored = db.get(StreamingProvider, provider_id)
    if stored is not None:
        return stored
    values = _row_to_store(provider_id, name)
    if values is None:
        return None
    db.execute(insert(StreamingProvider).values(id=provider_id, **values).on_conflict_do_nothing(index_elements=["id"]))
    return db.get(StreamingProvider, provider_id)


def ensure_provider(db: Session, provider_id: int, name: str) -> StreamingProvider | None:
    """The stored service with this id, stored first with `name` (TMDB's name when empty)
    if TMDB lists it. One TMDB doesn't list, or any id while TMDB is down, is not added:
    None, logged. Two callers storing the same service at once both get the one row."""
    try:
        stored = store_provider(db, provider_id, name)
    except ProviderListUnavailable as exc:
        _log.warning("streaming service %s not stored and TMDB is unavailable: %s", provider_id, exc)
        return None
    if stored is None:
        _log.warning("streaming service %s is not listed by TMDB", provider_id)
    return stored


def ensure_listed_provider(db: Session, provider_id: int) -> StreamingProvider | None:
    """A service picked from GET /streaming/providers, stored with TMDB's own name the
    first time a watch names it; None when TMDB doesn't list the id (or is down)."""
    return ensure_provider(db, provider_id, "")
