#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:46:29.017547
Revised: 2026/12/10 05:50:17.581149

Item 64: a title's countries, original language, studios and networks.

Read from the TMDB details payload that sync_title_details already receives,
so no request is added. Lists follow the genre rule: a non-empty list replaces
the stored links, an empty or missing one leaves them. Companies and networks
are upserted by TMDB id (so two syncs at once don't fail and a renamed one
follows TMDB), and the links use ON CONFLICT too.
"""

import logging
from typing import NamedTuple

from sqlalchemy import delete
from sqlalchemy.dialects.postgresql import insert as pg_insert
from sqlalchemy.orm import Session

from ..models import Company, MediaType, Network, Title, title_companies, title_countries, title_networks

_log = logging.getLogger(__name__)

LANGUAGE_MAX = 10
NAME_MAX = 200
COUNTRY_CODE_LENGTH = 2


class _Organisations(NamedTuple):
    """One kind of linked organisation: its table, its link table and the link's column."""

    model: type[Company] | type[Network]
    link: object
    link_column: str


_COMPANIES = _Organisations(Company, title_companies, "company_id")
_NETWORKS = _Organisations(Network, title_networks, "network_id")


def _is_tmdb_id(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value > 0


def _named_entries(raw: object, label: str) -> list[tuple[int, str]]:
    """(tmdb id, name) of each well-formed entry, first one per id. Anything else
    is skipped and logged at DEBUG."""
    if not isinstance(raw, list):
        return []
    found: dict[int, str] = {}
    for item in raw:
        if isinstance(item, dict) and _is_tmdb_id(item.get("id")) and isinstance(item.get("name"), str):
            found.setdefault(item["id"], item["name"].strip()[:NAME_MAX] or "?")
        else:
            _log.debug("skipping malformed %s entry: %.120r", label, item)
    return list(found.items())


def _language(data: dict) -> str | None:
    value = data.get("original_language")
    if isinstance(value, str) and value.strip():
        return value.strip()[:LANGUAGE_MAX]
    return None


def _country_codes(media_type: MediaType, data: dict) -> list[str]:
    """Films list production_countries (objects); shows list origin_country (codes)."""
    match media_type:
        case MediaType.film:
            raw = data.get("production_countries")
            codes = [item.get("iso_3166_1") for item in raw if isinstance(item, dict)] if isinstance(raw, list) else []
        case MediaType.tv_show:
            raw = data.get("origin_country")
            codes = raw if isinstance(raw, list) else []
        case _:  # a book never reaches TMDB's facts (item 74)
            raise ValueError(f"no TMDB countries for media type {media_type!r}")
    valid: list[str] = []
    for code in codes:
        if isinstance(code, str) and len(code) == COUNTRY_CODE_LENGTH and code.isalpha():
            normalized = code.upper()
            if normalized not in valid:
                valid.append(normalized)
        else:
            _log.debug("skipping malformed country code: %.40r", code)
    return valid


def _replace_countries(db: Session, title_id: int, codes: list[str]) -> None:
    db.execute(delete(title_countries).where(title_countries.c.title_id == title_id))
    db.execute(
        pg_insert(title_countries)
        .values([{"title_id": title_id, "country_code": code} for code in codes])
        .on_conflict_do_nothing()
    )


def _replace_organisations(db: Session, title_id: int, spec: _Organisations, *, entries: list[tuple[int, str]]) -> None:
    rows = [{"tmdb_id": tmdb_id, "name": name} for tmdb_id, name in entries]
    upsert = pg_insert(spec.model).values(rows)
    upsert = upsert.on_conflict_do_update(index_elements=["tmdb_id"], set_={"name": upsert.excluded.name})
    ids = db.execute(upsert.returning(spec.model.id)).scalars().all()
    db.execute(delete(spec.link).where(spec.link.c.title_id == title_id))
    db.execute(
        pg_insert(spec.link)
        .values([{"title_id": title_id, spec.link_column: row_id} for row_id in ids])
        .on_conflict_do_nothing()
    )


def sync_title_facts(db: Session, title: Title, data: dict) -> None:
    """Copy countries, original language, studios and networks from a TMDB details payload."""
    if title.id is None:
        db.flush()
    language = _language(data)
    if language:
        title.original_language = language
    codes = _country_codes(title.media_type, data)
    if codes:
        _replace_countries(db, title.id, codes)
    companies = _named_entries(data.get("production_companies"), "production company")
    if companies:
        _replace_organisations(db, title.id, _COMPANIES, entries=companies)
    networks = _named_entries(data.get("networks"), "network")
    if networks:
        _replace_organisations(db, title.id, _NETWORKS, entries=networks)
