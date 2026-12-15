#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.409449
Revised: 2026/12/15 02:17:06.353165

Renar title ids for every catalog result (item 84): answers upsert one stub
row per result (concurrent answers make one row), a merged id redirects to
the survivor, the daily cleanup deletes only old unreferenced stubs with
their own rows, and the answers of search, trending, popular, details and
the book routes name the title id.
"""

import asyncio
import logging
from concurrent.futures import ThreadPoolExecutor
from datetime import timedelta

import pytest
from _openlibrary_helpers import SEARCH_DOC, WORK
from fastapi import HTTPException
from sqlalchemy import select

from renar_backend.catalog import title_gc
from renar_backend.catalog.title_gc import purge_unreferenced_titles
from renar_backend.catalog.title_ids import resolve_title
from renar_backend.catalog.title_merge import merge_titles
from renar_backend.catalog.title_search import search_local_titles
from renar_backend.catalog.title_seen import upsert_seen_titles
from renar_backend.catalog.titles import TitleSpec, find_or_create_title
from renar_backend.database import SessionLocal
from renar_backend.models import (
    AdaptationMatch,
    Comment,
    Episode,
    Genre,
    LibraryEntry,
    List,
    ListItem,
    MediaType,
    Person,
    PersonRole,
    Review,
    TitleAdaptation,
    TitlePerson,
    TitleRedirect,
    TmdbCache,
    WatchStatus,
    title_countries,
    title_genres,
    utcnow,
)
from renar_backend.models import Title as TitleRow

pytestmark = pytest.mark.regression

LONG_AGO = timedelta(days=40)


def _film(tmdb_id: int, title: str = "Heat", **extra) -> dict:
    return {"tmdb_id": tmdb_id, "title": title, "year": 1995, "poster_url": None} | extra


def _stub(db, tmdb_id: int, *, seen_days_ago: int | None = 40, created_days_ago: int = 40) -> TitleRow:
    """A film row an answer showed long ago (or never, when seen_days_ago is None)."""
    created = utcnow() - timedelta(days=created_days_ago)
    seen = None if seen_days_ago is None else utcnow() - timedelta(days=seen_days_ago)
    row = TitleRow(
        media_type=MediaType.film,
        tmdb_id=tmdb_id,
        title=f"Stub {tmdb_id}",
        title_key=None,
        created_at=created,
        updated_at=created,
        last_seen_at=seen,
    )
    db.add(row)
    db.flush()
    return row


def _user_id(alice) -> int:
    return alice[0]["id"]


def _count(db, model) -> int:
    return db.query(model).count()


def test_upsert_creates_one_row_per_result_and_returns_its_id(client):
    db = SessionLocal()
    try:
        ids = upsert_seen_titles(db, MediaType.film, [_film(1), _film(2, "Ronin", year=None)])
        rows = {t.tmdb_id: t for t in db.query(TitleRow).all()}
        assert set(ids) == {1, 2} and ids[1] == rows[1].id
        assert rows[1].title == "Heat" and rows[1].year == 1995 and rows[1].last_seen_at is not None
        assert rows[2].year is None
    finally:
        db.close()


def test_a_repeat_sight_marks_the_row_seen_and_keeps_its_name(client):
    db = SessionLocal()
    try:
        first = upsert_seen_titles(db, MediaType.film, [_film(1, "Heat")])[1]
        db.query(TitleRow).filter(TitleRow.id == first).update({"last_seen_at": utcnow() - LONG_AGO, "year": None})
        db.commit()
        again = upsert_seen_titles(db, MediaType.film, [_film(1, "Heat (renamed)", year=1996)])
        row = db.get(TitleRow, first)
        assert again == {1: first} and row.title == "Heat" and row.year == 1996
        assert row.last_seen_at > utcnow() - timedelta(minutes=5)
    finally:
        db.close()


def test_nameless_results_are_skipped_and_repeats_make_one_row(client):
    db = SessionLocal()
    try:
        ids = upsert_seen_titles(db, MediaType.film, [_film(3, "  "), _film(4), _film(4, "Heat again")])
        assert set(ids) == {4}
        assert [t.tmdb_id for t in db.query(TitleRow).all()] == [4]
    finally:
        db.close()


def test_an_answer_with_only_nameless_results_writes_nothing(client):
    db = SessionLocal()
    try:
        assert upsert_seen_titles(db, MediaType.film, [_film(5, "")]) == {}
        assert _count(db, TitleRow) == 0
    finally:
        db.close()


def test_books_are_keyed_by_their_work_id(client):
    db = SessionLocal()
    try:
        book = {"openlibrary_work_id": "OL1W", "title": "Emma", "year": 1815, "poster_url": "/x"}
        ids = upsert_seen_titles(db, MediaType.book, [book])
        row = db.get(TitleRow, ids["OL1W"])
        assert row.media_type == MediaType.book and row.openlibrary_work_id == "OL1W" and row.tmdb_id is None
    finally:
        db.close()


def test_concurrent_answers_for_one_title_make_one_row(client):
    def answer(_):
        db = SessionLocal()
        try:
            return upsert_seen_titles(db, MediaType.film, [_film(9)])[9]
        finally:
            db.close()

    with ThreadPoolExecutor(max_workers=4) as pool:
        ids = set(pool.map(answer, range(8)))
    db = SessionLocal()
    try:
        assert len(ids) == 1 and _count(db, TitleRow) == 1
    finally:
        db.close()


def test_a_merged_title_redirects_to_the_survivor(client):
    db = SessionLocal()
    try:
        winner = TitleRow(media_type=MediaType.film, tmdb_id=949, title="Heat", title_key=None)
        loser = TitleRow(media_type=MediaType.film, title="Heat raw", title_key="heat-raw")
        db.add_all([winner, loser])
        db.flush()
        loser_id = loser.id
        merge_titles(db, loser=loser, winner=winner)
        db.commit()
        assert db.get(TitleRedirect, loser_id).new_id == winner.id
        assert resolve_title(db, loser_id).id == winner.id
    finally:
        db.close()


def test_a_live_title_id_resolves_to_itself(client):
    db = SessionLocal()
    try:
        title = TitleRow(media_type=MediaType.film, tmdb_id=950, title="Ronin", title_key=None)
        db.add(title)
        db.commit()
        assert resolve_title(db, title.id) is title
    finally:
        db.close()


def test_chained_merges_leave_flat_redirects(client):
    db = SessionLocal()
    try:
        a, b, c = (TitleRow(media_type=MediaType.film, title=n, title_key=n) for n in ("a", "b", "c"))
        db.add_all([a, b, c])
        db.flush()
        a_id, b_id, c_id = a.id, b.id, c.id
        merge_titles(db, loser=a, winner=b)
        merge_titles(db, loser=b, winner=c)
        db.commit()
        targets = dict(db.execute(select(TitleRedirect.old_id, TitleRedirect.new_id)).all())
        assert targets == {a_id: c_id, b_id: c_id}
    finally:
        db.close()


def test_an_unknown_title_id_is_404(client):
    db = SessionLocal()
    try:
        with pytest.raises(HTTPException) as caught:
            resolve_title(db, 987654)
        assert caught.value.status_code == 404 and caught.value.detail == "Not found"
    finally:
        db.close()


def test_gc_deletes_an_old_unseen_stub_and_the_rows_hanging_off_it(client):
    db = SessionLocal()
    try:
        stub = _stub(db, 500)
        person = Person(tmdb_id=7, name="Ann")
        db.add(person)
        db.flush()
        db.add(TmdbCache(title_id=stub.id, kind="details", season=-1, language="en", payload={}))
        db.add(Episode(title_id=stub.id, season=1, episode_number=1))
        db.add(TitlePerson(title_id=stub.id, person_id=person.id, role=PersonRole.cast, position=0))
        db.execute(title_genres.insert().values(title_id=stub.id, genre_id=_genre(db, "Drama").id))
        db.execute(title_countries.insert().values(title_id=stub.id, country_code="US"))
        db.commit()
        assert purge_unreferenced_titles(db) == (1, 1)
    finally:
        db.close()
    db = SessionLocal()
    try:
        assert _count(db, TitleRow) == 0 and _count(db, TmdbCache) == 0 and _count(db, Episode) == 0
        assert _count(db, TitlePerson) == 0 and _count(db, Person) == 0
        assert db.execute(select(title_genres)).all() == [] and db.execute(select(title_countries)).all() == []
        assert _count(db, Genre) == 1
    finally:
        db.close()


def _genre(db, name: str) -> Genre:
    genre = Genre(name=name)
    db.add(genre)
    db.flush()
    return genre


def _library_entry(db, user_id: int, title_id: int) -> None:
    db.add(LibraryEntry(user_id=user_id, title_id=title_id, status=WatchStatus.completed))


def _comment(db, user_id: int, title_id: int) -> None:
    db.add(Comment(user_id=user_id, title_id=title_id, text="Great film"))


def _review(db, user_id: int, title_id: int) -> None:
    db.add(Review(user_id=user_id, title_id=title_id, text="Good", rating=70))


def _list_item(db, user_id: int, title_id: int) -> None:
    lst = List(user_id=user_id, name="Best")
    lst.items = [ListItem(title_id=title_id, position=0)]
    db.add(lst)


def _redirect_into(db, user_id: int, title_id: int) -> None:
    db.add(TitleRedirect(old_id=999_999, new_id=title_id))


def _book_link_to_a_kept_title(db, user_id: int, title_id: int) -> None:
    other = TitleRow(media_type=MediaType.film, tmdb_id=77, title="Adapted", title_key=None)
    db.add(other)
    db.flush()
    _library_entry(db, user_id, other.id)
    db.add(TitleAdaptation(source_title_id=title_id, adaptation_title_id=other.id, match=AdaptationMatch.direct))


REFERENCES = {
    "library entry": _library_entry,
    "comment": _comment,
    "review": _review,
    "list item": _list_item,
    "redirect": _redirect_into,
    "adaptation of a kept title": _book_link_to_a_kept_title,
}


@pytest.mark.parametrize("reference", REFERENCES.values(), ids=REFERENCES.keys())
def test_gc_keeps_a_stub_that_something_references(client, alice, reference):
    db = SessionLocal()
    try:
        stub = _stub(db, 500)
        reference(db, _user_id(alice), stub.id)
        db.commit()
        stub_id = stub.id
    finally:
        db.close()
    db = SessionLocal()
    try:
        assert purge_unreferenced_titles(db) == (0, 0)
        assert db.get(TitleRow, stub_id) is not None
    finally:
        db.close()


def test_gc_keeps_a_recently_seen_or_recently_created_stub(client):
    db = SessionLocal()
    try:
        recent = _stub(db, 1, seen_days_ago=5)
        fresh_unseen = _stub(db, 2, seen_days_ago=None, created_days_ago=1)
        db.commit()
        assert purge_unreferenced_titles(db) == (0, 0)
        assert db.get(TitleRow, recent.id) is not None and db.get(TitleRow, fresh_unseen.id) is not None
    finally:
        db.close()


def test_gc_deletes_a_never_seen_stub_created_long_ago(client):
    db = SessionLocal()
    try:
        _stub(db, 3, seen_days_ago=None, created_days_ago=45)
        db.commit()
        assert purge_unreferenced_titles(db) == (1, 0)
    finally:
        db.close()


def test_gc_deletes_linked_stubs_together_and_runs_in_batches(client, monkeypatch):
    monkeypatch.setattr(title_gc, "BATCH", 2)
    db = SessionLocal()
    try:
        first, second = _stub(db, 10), _stub(db, 11)
        db.add(TitleAdaptation(source_title_id=first.id, adaptation_title_id=second.id, match=AdaptationMatch.part))
        for tmdb_id in range(12, 15):
            _stub(db, tmdb_id)
        db.commit()
        assert purge_unreferenced_titles(db) == (5, 0)
        assert _count(db, TitleAdaptation) == 0
    finally:
        db.close()


def test_gc_deletes_only_people_no_title_names(client, alice):
    db = SessionLocal()
    try:
        kept_title = TitleRow(media_type=MediaType.film, tmdb_id=8, title="Kept", title_key=None)
        db.add(kept_title)
        db.flush()
        _library_entry(db, _user_id(alice), kept_title.id)
        used, unused = Person(tmdb_id=20, name="Used"), Person(tmdb_id=21, name="Unused")
        db.add_all([used, unused])
        db.flush()
        db.add(TitlePerson(title_id=kept_title.id, person_id=used.id, role=PersonRole.director, position=0))
        db.commit()
        assert purge_unreferenced_titles(db) == (0, 1)
        assert [p.name for p in db.query(Person).all()] == ["Used"]
    finally:
        db.close()


def test_fallback_search_lists_only_titles_someone_has(client, alice):
    db = SessionLocal()
    try:
        stub = TitleRow(media_type=MediaType.film, tmdb_id=30, title="Heat stub", title_key=None)
        owned = TitleRow(media_type=MediaType.film, tmdb_id=31, title="Heat owned", title_key=None)
        db.add_all([stub, owned])
        db.flush()
        _library_entry(db, _user_id(alice), owned.id)
        db.commit()
        found = search_local_titles(db, MediaType.film, "heat")
        assert [t.title for t in found] == ["Heat owned"]
    finally:
        db.close()


def test_a_stub_gets_the_add_details_it_lacks(client):
    db = SessionLocal()
    try:
        stub = _stub(db, 40, seen_days_ago=0)
        genre_names = ["Crime"]
        spec = TitleSpec(MediaType.film, tmdb_id=40, title="Heat", runtime_minutes=170, genres=genre_names)
        found = find_or_create_title(db, spec)
        assert found.id == stub.id and found.runtime_minutes == 170 and found.genres == ["Crime"]
    finally:
        db.close()


RAW_FILM = {
    "id": 603,
    "title": "The Matrix",
    "release_date": "1999-03-31",
    "runtime": 136,
    "poster_path": "/m.jpg",
    "genres": [],
    "overview": "A hacker.",
    "vote_average": 8.2,
    "vote_count": 1000,
}
RAW_RESULT = {"id": 603, "title": "The Matrix", "release_date": "1999-03-31", "poster_path": "/m.jpg"}


def _id_of_film(tmdb_id: int) -> int:
    db = SessionLocal()
    try:
        return db.query(TitleRow.id).filter(TitleRow.tmdb_id == tmdb_id).scalar()
    finally:
        db.close()


@pytest.mark.parametrize("path", ["/catalog/trending", "/catalog/popular"])
def test_trending_and_popular_name_a_renar_title_id(client, alice, fake_tmdb, path):
    fake_tmdb.json["/trending/movie/week"] = {"results": [RAW_RESULT]}
    fake_tmdb.json["/movie/popular"] = {"results": [RAW_RESULT]}
    body = client.get(path, params={"type": "film"}, headers=alice[1]).json()
    assert body[0]["id"] == _id_of_film(603)


def test_catalog_search_names_a_renar_title_id(client, alice, fake_tmdb):
    fake_tmdb.json["/search/movie"] = {"results": [RAW_RESULT]}
    body = client.get("/catalog/search", params={"q": "matrix", "type": "film"}, headers=alice[1]).json()
    assert body[0]["id"] == _id_of_film(603)


def test_catalog_details_name_the_title_and_keep_its_stub(client, alice, fake_tmdb):
    fake_tmdb.json["/search/movie"] = {"results": [RAW_RESULT]}
    fake_tmdb.record_film(603, RAW_FILM)
    client.get("/catalog/search", params={"q": "matrix", "type": "film"}, headers=alice[1])
    body = client.get(f"/catalog/{_id_of_film(603)}", headers=alice[1]).json()
    assert body["id"] == _id_of_film(603) and body["title"] == "The Matrix"


def test_a_book_search_names_the_work_with_a_renar_id(client, alice, fake_openlibrary):
    fake_openlibrary.json["/search.json"] = {"docs": [SEARCH_DOC]}
    body = client.get("/catalog/search", params={"q": "pride", "type": "book"}, headers=alice[1]).json()
    db = SessionLocal()
    try:
        assert body[0]["id"] == db.query(TitleRow.id).filter(TitleRow.openlibrary_work_id == WORK).scalar()
    finally:
        db.close()


def _run_title_gc_loop_once(monkeypatch, *, enabled: bool, purge) -> list[tuple[str, str]]:
    from renar_backend import task_runs
    from renar_backend.social import notifier

    monkeypatch.setattr(task_runs, "is_enabled", lambda key: enabled)
    monkeypatch.setattr(task_runs, "get_interval_minutes", lambda key: 5)
    monkeypatch.setattr(notifier, "purge_titles_once", purge)
    recorded = []
    monkeypatch.setattr(task_runs, "record_run", lambda key, started, status, detail: recorded.append((status, detail)))
    sleeps = []

    class _Stop(Exception):
        pass

    async def fake_sleep(seconds):
        sleeps.append(seconds)
        if len(sleeps) >= 2:
            raise _Stop

    monkeypatch.setattr(notifier.asyncio, "sleep", fake_sleep)
    with pytest.raises(_Stop):
        asyncio.run(notifier._title_gc_loop())
    return recorded


def test_the_title_cleanup_task_records_what_it_deleted(monkeypatch):
    recorded = _run_title_gc_loop_once(monkeypatch, enabled=True, purge=lambda: (3, 2))
    assert recorded == [("ok", "3 titles and 2 people deleted")]


def test_a_disabled_title_cleanup_task_deletes_nothing(monkeypatch, caplog):
    def purge():
        raise AssertionError("ran while disabled")

    caplog.set_level(logging.INFO)
    assert _run_title_gc_loop_once(monkeypatch, enabled=False, purge=purge) == []
    assert "title cleanup skipped: disabled" in caplog.text


def test_a_failed_title_cleanup_is_logged_and_recorded(monkeypatch, caplog):
    def purge():
        raise RuntimeError("no database")

    recorded = _run_title_gc_loop_once(monkeypatch, enabled=True, purge=purge)
    assert recorded == [("error", "cleanup failed, see server logs")]
    assert "title cleanup failed" in caplog.text
