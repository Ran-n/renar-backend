#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:08.990293
Revised: 2026/12/26 01:09:50.549656

Stub titles for catalog answers (item 84). Search, trending, popular and
details show films, shows and books that no one has added yet; each one
gets a ``titles`` row here, so the answer can name a Renar title id.

The row carries only what the supplier's answer already holds (title, year,
poster, type, supplier id), never a supplier call of its own. It is marked
``last_seen_at`` on every answer that shows it, and the title_gc task deletes
the stubs nobody references and nobody has seen for 30 days. The write goes
through ``INSERT ... ON CONFLICT`` on the partial unique index of the
supplier id, so two concurrent answers for one title make one row.
"""

from datetime import datetime

from sqlalchemy import func as db_func
from sqlalchemy.dialects.postgresql import insert as pg_insert
from sqlalchemy.orm import Session

from ..models import MediaType, Title, utcnow
from .title_ids import supplier_column

_TITLE_MAX = 300
_POSTER_MAX = 500


def _clip(value: str | None, limit: int) -> str | None:
    return value[:limit] if value else None


def _stub_rows(kind: MediaType, results: list[dict], now: datetime) -> list[dict]:
    """One insert row per supplier id, in id order (concurrent batches then
    lock rows in the same order), skipping results without a name or an id."""
    column = supplier_column(kind)
    rows: dict = {}
    for result in results:
        supplier_id = result.get(column)
        title = (result.get("title") or "").strip()
        if supplier_id is None or not title:
            continue
        rows[supplier_id] = {
            "media_type": kind,
            column: supplier_id,
            "title": title[:_TITLE_MAX],
            "year": result.get("year"),
            "poster_url": _clip(result.get("poster_url"), _POSTER_MAX),
            "last_seen_at": now,
            "created_at": now,
            "updated_at": now,
        }
    return [rows[key] for key in sorted(rows)]


def upsert_seen_titles(db: Session, kind: MediaType, results: list[dict]) -> dict:
    """Give every result of ``kind`` a titles row, and mark each one seen.

    ``results`` are answer dicts carrying the supplier id (``tmdb_id`` or
    ``openlibrary_work_id``), ``title``, and optionally ``year`` and
    ``poster_url``. Returns ``{supplier id: title id}`` for every result
    that had a usable name. Commits its own transaction: the caller is a read
    route whose session holds nothing else to save.

    An existing row keeps its name (a details sync sets it: tmdb/tmdb_store.py);
    a missing year or poster is filled from the answer (COALESCE), since no
    other source has it yet.
    """
    column = supplier_column(kind)
    now = utcnow()
    rows = _stub_rows(kind, results, now)
    if not rows:
        return {}
    stmt = pg_insert(Title).values(rows)
    stmt = stmt.on_conflict_do_update(
        index_elements=["media_type", column],
        index_where=getattr(Title, column).isnot(None),
        set_={
            "last_seen_at": now,
            "year": db_func.coalesce(Title.year, stmt.excluded.year),
            "poster_url": db_func.coalesce(Title.poster_url, stmt.excluded.poster_url),
        },
    )
    stmt = stmt.returning(Title.id, getattr(Title, column))
    ids = {supplier_id: title_id for title_id, supplier_id in db.execute(stmt)}
    db.commit()
    return ids
