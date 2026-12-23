#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:12:07.128466
Revised: 2026/12/23 13:25:45.747089

The library part of a personal-data export (users/export.py): the tracked
titles with their watches, ratings and custom images. See export_data.py for
the rest and for why the rows are read field by field.
"""

from collections.abc import Iterable

from sqlalchemy.orm import Session, joinedload, selectinload

from ..models import EpisodeCustomStill, EpisodeWatch, LibraryEntry, Title, TitleAuthor, User, WatchEvent
from .export_format import image_ref, iso, title_ref


def _place_fields(watch) -> dict:
    """Where a watch happened (item 66): the screen, and the platform's id and name."""
    provider = watch.provider
    return {
        "screen": watch.screen,
        "provider_id": watch.provider_id,
        "provider_name": provider.name if provider is not None else None,
    }


def _watches(item: LibraryEntry) -> dict:
    return {
        "episode_watches": [
            {
                "season": w.season,
                "episode": w.episode,
                "rating": w.rating,
                "watched_at": iso(w.watched_at),
                "utc_offset_minutes": w.utc_offset_minutes,
                "date_origin": w.date_origin,
                **_place_fields(w),
            }
            for w in item.episode_watches
        ],
        "watch_events": [
            {
                "season": e.season,
                "episode": e.episode,
                "rating": e.rating,
                "watched_at": iso(e.watched_at),
                "is_first_watch": bool(e.is_initial),
                "utc_offset_minutes": e.utc_offset_minutes,
                "date_origin": e.date_origin,
                **_place_fields(e),
            }
            for e in item.watch_events
        ],
        "season_ratings": [{"season": r.season, "rating": r.rating} for r in item.season_ratings],
        # newest first, as GET /media/{id}/status-history answers; the dateless row is last
        "status_history": [
            {"status": c.status.value, "changed_at": iso(c.changed_at)}
            for c in sorted(item.status_changes, key=lambda c: c.id, reverse=True)
        ],
        "episode_stills": [
            {"season": s.season, "episode": s.episode, "image": image_ref(s.still_image)}
            for s in item.episode_custom_stills
        ],
    }


def _book_fields(item: LibraryEntry) -> dict:
    """A book's authors and progress (item 72); its work id is the title's ref. Empty values for a film or show."""
    return {
        "page_count": item.page_count,
        "authors": [{"source": "authors", "ref": a.openlibrary_author_id, "name": a.name} for a in item.authors],
        "pages_read": item.pages_read,
        "edition_pages": item.edition_pages,
        "edition": _edition(item),
        "edition_source": item.edition_source.value if item.edition_source else None,
    }


def _edition(item: LibraryEntry) -> dict | None:
    """The reader's edition (item 76): enough to find it again, its ref being its Open Library id.
    One an import left waiting for Open Library is named too."""
    if item.edition is None:
        waiting = item.wanted_edition_id
        return {"source": "editions", "ref": waiting, "isbn_13": None} if waiting else None
    return {"source": "editions", "ref": item.edition.openlibrary_edition_id, "isbn_13": item.edition.isbn_13}


def _library_entry(item: LibraryEntry) -> dict:
    return {
        **title_ref(item.title_ref),
        "original_title": item.original_title,
        "status": item.status.value,
        "rating": item.rating,
        "notes": item.notes,
        "url": item.url,
        "is_favorite": item.is_favorite,
        "current_season": item.current_season,
        "current_episode": item.current_episode,
        "episodes_watched": item.episodes_watched,
        **_book_fields(item),
        "poster": image_ref(item.custom_poster_image),
        "backdrop": image_ref(item.custom_backdrop_image),
        "added_at": iso(item.created_at),
        "updated_at": iso(item.updated_at),
        "last_watched_at": iso(item.last_watched_at),
        **_watches(item),
    }


def library_entries(user: User, db: Session) -> list[LibraryEntry]:
    """Every entry with what the export reads from it, in a fixed number of
    queries regardless of library size."""
    return (
        db.query(LibraryEntry)
        .options(
            joinedload(LibraryEntry.title_ref).selectinload(Title.author_links).selectinload(TitleAuthor.author),
            selectinload(LibraryEntry.episode_watches).selectinload(EpisodeWatch.provider),
            selectinload(LibraryEntry.season_ratings),
            selectinload(LibraryEntry.status_changes),
            selectinload(LibraryEntry.watch_events).selectinload(WatchEvent.provider),
            selectinload(LibraryEntry.custom_poster_image),
            selectinload(LibraryEntry.custom_backdrop_image),
            selectinload(LibraryEntry.edition),
            selectinload(LibraryEntry.episode_custom_stills).selectinload(EpisodeCustomStill.still_image),
        )
        .filter(LibraryEntry.user_id == user.id)
        .all()
    )


def library(entries: Iterable[LibraryEntry]) -> list[dict]:
    return [_library_entry(item) for item in entries]


def uploaded_images(user: User, entries: Iterable[LibraryEntry]) -> set[str]:
    """Hashes of the images the user uploaded, for the archive to carry. The
    ones picked from TMDB's alternates are named by their address instead."""
    images = [user.avatar_image, user.background_image]
    for item in entries:
        images += [item.custom_poster_image, item.custom_backdrop_image]
        images += [still.still_image for still in item.episode_custom_stills]
    return {image.hash for image in images if image is not None and image.source_url is None}
