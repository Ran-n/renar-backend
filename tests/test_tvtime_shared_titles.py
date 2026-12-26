#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/26 00:48:13.711991
Revised: 2026/12/26 03:41:44.979071

A TV Time file and the titles other accounts use (catalog/title_claims.py). A
title without a number is shared by its name, and a file may pair that name with
any series' number: it numbers the title only when nobody but the importing account
uses it. Otherwise only that account's own things move to the numbered title.
Numbers another title already holds: test_tvtime_numbers_taken.py.
"""

import pytest
from test_tvtime_import_gaps import _build_zip, _patch_tmdb, _run

from renar_backend.badge_models import UserBadge
from renar_backend.catalog.title_claims import numbered_for_importer
from renar_backend.catalog.titles import TitleSpec, title_key_of
from renar_backend.database import SessionLocal
from renar_backend.models import (
    Comment,
    Episode,
    EpisodeWatch,
    LibraryEntry,
    List,
    ListItem,
    MediaType,
    Review,
    Title,
    TitleRedirect,
    utcnow,
)

pytestmark = pytest.mark.regression

_ROW = {"tv_show_id": "100", "tv_show_name": "Dark", "is_favorited": "0"}
_TMDB = {"100": ({"id": 555, "name": "Another Series"}, {})}
_TVDB = {
    "100": (None, {}, {"name": "Another Series", "episodes": [{"season": 1, "episode_number": 1, "name": "Pilot"}]})
}
MATCHES = pytest.mark.parametrize("matches", [_TMDB, _TVDB], ids=["tmdb", "tvdb"])


def _add(*rows) -> list[int]:
    with SessionLocal() as db:
        db.add_all(rows)
        db.commit()
        return [row.id for row in rows]


def _title(name: str = "Dark", **ids) -> int:
    return _add(Title(media_type=MediaType.tv_show, title=name, title_key=None if ids else title_key_of(name), **ids))[
        0
    ]


def _track(title_id: int, *users: tuple[dict, dict]) -> None:
    _add(*(LibraryEntry(user_id=user["id"], title_id=title_id) for user, _ in users))


def _import(user: tuple[dict, dict], monkeypatch, matches: dict, *, rows: list[dict] | None = None) -> dict:
    _patch_tmdb(monkeypatch, show_matches=matches)
    summary = _run(user[0]["id"], _build_zip(shows=rows or [_ROW]))
    assert summary["errors"] == 0
    return summary


def _shared_title(title_id: int) -> tuple:
    with SessionLocal() as db:
        title = db.get(Title, title_id)
        return title.title, title.title_key, title.tmdb_id, title.tvdb_id


def _titles_of(user: tuple[dict, dict]) -> list[Title]:
    with SessionLocal() as db:
        return db.query(Title).join(LibraryEntry).filter(LibraryEntry.user_id == user[0]["id"]).all()


def _is_numbered(title: Title) -> bool:
    return (title.tmdb_id, title.tvdb_id) in {(555, None), (None, 100)}


# ---------- a shared title ----------


@MATCHES
@pytest.mark.parametrize("number_is_taken", [False, True])
def test_a_file_cannot_turn_a_shared_title_into_another(client, alice, bob, monkeypatch, matches, number_is_taken):
    shared = _title()
    _track(shared, alice, bob)
    if number_is_taken:
        _title("Another Series", **({"tmdb_id": 555} if matches is _TMDB else {"tvdb_id": 100}))

    _import(alice, monkeypatch, matches)

    assert _shared_title(shared) == ("Dark", "dark", None, None)
    assert [title.id for title in _titles_of(bob)] == [shared]
    (mine,) = _titles_of(alice)
    assert mine.title == "Another Series" and _is_numbered(mine)
    with SessionLocal() as db:
        assert db.query(Title).count() == 2 and db.query(TitleRedirect).count() == 0
        assert {episode.title_id for episode in db.query(Episode)} <= {mine.id}


def _use(kind: str, title_id: int, *, owner: int, other: int) -> object:
    """Something of ``other``'s on the title: only a reply hangs from the owner's own comment."""
    if kind == "comment":
        return Comment(user_id=other, title_id=title_id, text="theirs")
    if kind == "placeholder":
        return Comment(user_id=None, title_id=title_id, text="")
    if kind == "reply":
        (root,) = _add(Comment(user_id=owner, title_id=title_id, text="mine"))
        (answer,) = _add(Comment(user_id=owner, parent_id=root, text="mine too"))
        return Comment(user_id=other, parent_id=answer, text="theirs")
    if kind == "review":
        return Review(user_id=other, title_id=title_id, text="theirs", rating=50)
    (list_id,) = _add(List(user_id=other, name="Theirs"))
    return ListItem(list_id=list_id, title_id=title_id)


@pytest.mark.parametrize("kind", ["comment", "placeholder", "reply", "review", "list item"])
def test_anything_of_somebody_elses_keeps_the_title(client, alice, bob, monkeypatch, kind):
    shared = _title()
    _track(shared, alice)
    _add(_use(kind, shared, owner=alice[0]["id"], other=bob[0]["id"]))

    _import(alice, monkeypatch, _TMDB)

    assert _shared_title(shared) == ("Dark", "dark", None, None)
    assert _is_numbered(_titles_of(alice)[0])


def _own_things(user_id: int, title_id: int) -> None:
    (list_id, root) = _add(
        List(user_id=user_id, name="Mine"), Comment(user_id=user_id, title_id=title_id, text="moves")
    )
    _add(
        Comment(user_id=user_id, parent_id=root, text="reply"),
        Review(user_id=user_id, title_id=title_id, text="mine", rating=70),
        ListItem(list_id=list_id, title_id=title_id),
        UserBadge(user_id=user_id, title_id=title_id, badge_code="test", tier=1, earned_at=utcnow()),
    )


def test_the_importers_own_things_move_and_the_rest_stays(client, alice, bob, monkeypatch):
    shared = _title()
    _track(shared, alice, bob)
    for user in (alice, bob):
        _own_things(user[0]["id"], shared)
    (answered,) = _add(Comment(user_id=alice[0]["id"], title_id=shared, text="stays"))
    _add(Comment(user_id=bob[0]["id"], parent_id=answered, text="an answer"))

    _import(alice, monkeypatch, _TMDB)

    mine = _titles_of(alice)[0].id
    with SessionLocal() as db:
        owners = {model: {row.user_id: row.title_id for row in db.query(model)} for model in (Review, UserBadge)}
        items = {item.list.user_id: item.title_id for item in db.query(ListItem)}
        threads = {(c.user_id, c.text): c.title_id for c in db.query(Comment).filter(Comment.parent_id.is_(None))}
    ada, ben = alice[0]["id"], bob[0]["id"]
    assert owners[Review] == owners[UserBadge] == items == {ada: mine, ben: shared}
    assert threads == {(ada, "moves"): mine, (ben, "moves"): shared, (ada, "stays"): shared}


def test_an_entry_the_importer_already_has_on_the_numbered_title_is_the_one_kept(client, alice, bob, monkeypatch):
    shared, numbered = _title(), _title("Another Series", tmdb_id=555)
    _track(shared, bob)
    _track(shared, alice)
    # tracked through the app after the run read the library: the row still leads to the first entry
    _patch_tmdb(monkeypatch, show_matches=_TMDB)
    import renar_backend.users.tvtime_import as tvtime

    real = tvtime._process_show
    monkeypatch.setattr(tvtime, "_process_show", lambda *a, **kw: (_track(numbered, alice), real(*a, **kw))[1])

    watched = [{"s_id": "100", "s_no": "1", "ep_no": "1", "created_at": "2026-01-02 00:00:00"}]
    summary = _run(alice[0]["id"], _build_zip(shows=[_ROW], episode_events=watched))

    assert summary["errors"] == 0
    assert [title.id for title in _titles_of(alice)] == [numbered]
    with SessionLocal() as db:
        assert [(watch.season, watch.episode) for watch in db.query(EpisodeWatch)] == [(1, 1)]  # the file's own
    assert [title.id for title in _titles_of(bob)] == [shared]


def test_a_title_numbered_meanwhile_keeps_everything_where_it_is(client, alice, bob):
    """The daily match numbered it between the row's read and its lock."""
    shared = _title()
    _track(shared, alice, bob)
    with SessionLocal() as db:
        title = db.get(Title, shared)
        with SessionLocal() as daily:
            daily.get(Title, shared).tmdb_id = 555
            daily.commit()
        spec = TitleSpec(MediaType.tv_show, tmdb_id=555, title="Dark")
        assert numbered_for_importer(db, title, spec, user_id=alice[0]["id"]).id == shared
        db.commit()
    assert [title.id for title in _titles_of(alice)] == [shared]


# ---------- a series known by its TVDB number alone ----------


@pytest.mark.parametrize("tracked", [True, False])
def test_a_shared_tvdb_title_does_not_take_the_tmdb_number_a_row_leads_to(client, alice, bob, monkeypatch, tracked):
    """TMDB may have found that number by the row's name, which the file chose."""
    shared = _title("Real Series", tvdb_id=100)
    _track(shared, bob, *([alice] if tracked else []))

    _import(alice, monkeypatch, _TMDB)

    assert _shared_title(shared) == ("Real Series", None, None, 100)
    assert [title.tmdb_id for title in _titles_of(alice)] == [555]


@pytest.mark.parametrize("tracked", [True, False])
def test_a_tvdb_title_only_the_importer_uses_takes_the_tmdb_number(client, alice, monkeypatch, tracked):
    title_id = _title("Real Series", tvdb_id=100)
    if tracked:
        _track(title_id, alice)

    _import(alice, monkeypatch, _TMDB)

    assert _shared_title(title_id) == ("Another Series", None, 555, 100)


def test_one_name_with_two_numbers_does_not_mix_two_series(client, alice, bob, monkeypatch):
    """The second row reaches the entry by its name after the first gave it a number."""
    _track(_title(), alice, bob)
    other = {**_ROW, "tv_show_id": "200"}
    episodes = {
        number: (None, {}, {"name": name, "episodes": [{"season": 1, "episode_number": 1, "name": name}]})
        for number, name in (("100", "First"), ("200", "Second"))
    }

    _import(alice, monkeypatch, episodes, rows=[_ROW, other])

    with SessionLocal() as db:
        names = {db.get(Title, episode.title_id).title: episode.name for episode in db.query(Episode)}
    assert names and all(title == episode for title, episode in names.items())


# ---------- honest use ----------


@MATCHES
def test_a_re_import_still_numbers_the_importers_own_title(client, alice, monkeypatch, matches):
    title_id = _title()
    _track(title_id, alice)
    _own_things(alice[0]["id"], title_id)

    _import(alice, monkeypatch, matches)

    (mine,) = _titles_of(alice)
    assert mine.id == title_id and mine.title == "Another Series" and _is_numbered(mine)


def test_two_people_importing_one_series_end_on_the_same_title(client, alice, bob, monkeypatch):
    shared = _title()
    _track(shared, alice, bob)

    for user in (alice, bob):
        _import(user, monkeypatch, _TMDB)

    (first,), (second,) = _titles_of(alice), _titles_of(bob)
    assert first.id == second.id and first.tmdb_id == 555
