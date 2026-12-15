#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:46:46.875395
Revised: 2026/12/10 19:55:07.034562

Media library listing: filters, search, pagination, plan caps and order_by=last_watched.
"""

import pytest
from _catalog_helpers import catalog_title_id
from _media_helpers import _create, _set_premium

from renar_backend.config import settings

pytestmark = pytest.mark.regression


# ---------- list / filters ----------


def test_list_only_own_items(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    _create(client, alice_headers)
    _create(client, bob_headers, title="Alien")
    titles = [i["title"] for i in client.get("/media", headers=alice_headers).json()]
    assert titles == ["Heat"]


def test_list_filters(client, alice):
    _, headers = alice
    _create(client, headers, title="Heat", status="completed")
    _create(client, headers, media_type="tv_show", title="Dark", status="watching")

    by_type = client.get("/media", params={"media_type": "tv_show"}, headers=headers).json()
    assert [i["title"] for i in by_type] == ["Dark"]

    by_status = client.get("/media", params={"status_filter": "completed"}, headers=headers).json()
    assert [i["title"] for i in by_status] == ["Heat"]

    by_search = client.get("/media", params={"search": "ark"}, headers=headers).json()
    assert [i["title"] for i in by_search] == ["Dark"]


def test_search_wildcard_characters_are_treated_literally(client, alice):
    """A search containing SQL LIKE wildcards (%, _) must not expand to a pattern.

    Before the escape_like fix, searching '100%' would match any title containing
    '100' followed by anything; '1_0' would match any three-character string
    starting with '1' and ending with '0'. Both must now match only literally.
    """
    _, headers = alice
    _create(client, headers, title="100%")
    _create(client, headers, title="1_0")
    _create(client, headers, title="Heat")

    # '%' must be treated as a literal character — should only match '100%', not 'Heat'
    pct = client.get("/media", params={"search": "100%"}, headers=headers).json()
    assert [i["title"] for i in pct] == ["100%"]

    # '_' must be treated as a literal character — should not match 'Heat' (len-4 no match anyway)
    # and must not match '100%' (3 chars followed by '%' ≠ literal '1_0')
    und = client.get("/media", params={"search": "1_0"}, headers=headers).json()
    assert [i["title"] for i in und] == ["1_0"]

    # A bare '%' must not return every title
    bare_pct = client.get("/media", params={"search": "%"}, headers=headers).json()
    assert [i["title"] for i in bare_pct] == ["100%"]


def test_list_pagination(client, alice):
    _, headers = alice
    for i in range(5):
        _create(client, headers, title=f"Title {i}")

    page1 = client.get("/media", params={"limit": 2, "offset": 0}, headers=headers).json()
    page2 = client.get("/media", params={"limit": 2, "offset": 2}, headers=headers).json()
    page3 = client.get("/media", params={"limit": 2, "offset": 4}, headers=headers).json()

    assert [i["title"] for i in page1] == ["Title 4", "Title 3"]
    assert [i["title"] for i in page2] == ["Title 2", "Title 1"]
    assert [i["title"] for i in page3] == ["Title 0"]

    no_limit_given = client.get("/media", headers=headers).json()
    assert len(no_limit_given) == 5


def test_list_default_limit(client, alice):
    _, headers = alice
    for i in range(65):
        _create(client, headers, title=f"Title {i}")

    capped = client.get("/media", headers=headers).json()
    assert len(capped) == 60  # default page size when `limit` is omitted

    page2 = client.get("/media", params={"offset": 60}, headers=headers).json()
    assert len(page2) == 5


def test_list_limit_bounds(client, alice):
    """limit must be 1..2000; out-of-range values are rejected with 422 (the
    plan cap only shrinks valid requests, see the cap tests above)."""
    _, headers = alice
    # zero is below ge=1
    assert client.get("/media", params={"limit": 0}, headers=headers).status_code == 422
    # 2001 is above le=2000
    assert client.get("/media", params={"limit": 2001}, headers=headers).status_code == 422
    # negative offset is below ge=0
    assert client.get("/media", params={"offset": -1}, headers=headers).status_code == 422
    # boundary values are accepted
    assert client.get("/media", params={"limit": 1}, headers=headers).status_code == 200
    assert client.get("/media", params={"limit": 2000}, headers=headers).status_code == 200


def _titles_paged(client, headers, asked: int) -> list[str]:
    """Every title in the library, paging the way the app does: by the
    entries received, until a page is shorter than X-Page-Size."""
    titles, offset = [], 0
    while True:
        r = client.get("/media", params={"limit": asked, "offset": offset}, headers=headers)
        page = r.json()
        titles += [i["title"] for i in page]
        offset += len(page)
        if len(page) < int(r.headers["X-Page-Size"]):
            return titles


def test_list_free_account_is_capped_at_60(client, alice):
    _, headers = alice
    for i in range(65):
        _create(client, headers, title=f"Title {i}")

    for asked in (61, 240, 2000):
        r = client.get("/media", params={"limit": asked}, headers=headers)
        assert r.status_code == 200
        assert len(r.json()) == 60
        assert r.headers["X-Page-Size"] == "60"

    small = client.get("/media", params={"limit": 10}, headers=headers)
    assert len(small.json()) == 10 and small.headers["X-Page-Size"] == "10"
    assert client.get("/media", headers=headers).headers["X-Page-Size"] == "60"


def test_list_premium_account_is_capped_at_240(client, alice):
    user, headers = alice
    _set_premium(user["id"])
    for i in range(65):
        _create(client, headers, title=f"Title {i}")

    full = client.get("/media", params={"limit": 240}, headers=headers)
    assert len(full.json()) == 65 and full.headers["X-Page-Size"] == "240"
    over = client.get("/media", params={"limit": 2000}, headers=headers)
    assert len(over.json()) == 65 and over.headers["X-Page-Size"] == "240"


def test_list_lapsed_premium_is_capped_like_free(client, alice):
    user, headers = alice
    _set_premium(user["id"], days=-1)
    r = client.get("/media", params={"limit": 240}, headers=headers)
    assert r.headers["X-Page-Size"] == "60"


def test_list_capped_pages_return_every_entry_once(client, alice):
    _, headers = alice
    for i in range(65):
        _create(client, headers, title=f"Title {i}")

    titles = _titles_paged(client, headers, asked=240)

    assert sorted(titles) == sorted(f"Title {i}" for i in range(65))


def test_list_page_size_header_is_readable_cross_origin(client, alice):
    _, headers = alice
    origin = settings.cors_origins[0]
    r = client.get("/media", headers={**headers, "Origin": origin})
    assert "x-page-size" in r.headers.get("access-control-expose-headers", "").lower()


def test_list_keys(client, alice, bob):
    _, headers = alice
    _, bob_headers = bob
    _create(client, headers, title="Heat", title_id=catalog_title_id("film", 101, "Heat"))
    _create(client, headers, media_type="tv_show", title="Some Show", url="https://example.com/show")
    _create(client, bob_headers, title="Alien", title_id=catalog_title_id("film", 202, "Alien"))  # not leaked

    keys = client.get("/media/keys", headers=headers).json()
    assert {(k["media_type"], k["title"]) for k in keys} == {("film", "Heat"), ("tv_show", "Some Show")}
    assert next(k for k in keys if k["title"] == "Heat")["title_id"] == catalog_title_id("film", 101)
    assert next(k for k in keys if k["title"] == "Some Show")["url"] == "https://example.com/show"


def test_get_media_by_title(client, alice):
    _, headers = alice
    created = _create(client, headers, title="Heat", title_id=catalog_title_id("film", 101, "Heat"))

    found = client.get(f"/media/by-title/{catalog_title_id('film', 101)}", headers=headers)
    assert found.status_code == 200
    assert found.json()["id"] == created["id"]

    missing = client.get(f"/media/by-title/{catalog_title_id('film', 999, 'Other')}", headers=headers)
    assert missing.status_code == 404
    assert missing.json()["detail"] == "Not found"


def test_get_media_by_title_not_other_users(client, alice, bob):
    _, headers = alice
    _, bob_headers = bob
    _create(client, bob_headers, title="Alien", title_id=catalog_title_id("film", 202, "Alien"))

    r = client.get(f"/media/by-title/{catalog_title_id('film', 202)}", headers=headers)
    assert r.status_code == 404


def test_list_favorites_only_paginated(client, alice):
    _, headers = alice
    _create(client, headers, title="Heat", is_favorite=True)
    _create(client, headers, title="Alien", is_favorite=False)
    _create(client, headers, title="Dark", media_type="tv_show", is_favorite=True)

    favorites = client.get("/media", params={"favorites_only": True}, headers=headers).json()
    assert {i["title"] for i in favorites} == {"Heat", "Dark"}

    favorites_page1 = client.get(
        "/media", params={"favorites_only": True, "limit": 1, "offset": 0}, headers=headers
    ).json()
    favorites_page2 = client.get(
        "/media", params={"favorites_only": True, "limit": 1, "offset": 1}, headers=headers
    ).json()
    assert [i["title"] for i in favorites_page1] == ["Dark"]
    assert [i["title"] for i in favorites_page2] == ["Heat"]


# ---------- order_by=last_watched ----------


def test_order_by_last_watched_ignores_non_watch_edits(client, alice):
    """Only genuine watch activity should move an item under
    order_by=last_watched; a favorite toggle still bumps updated_at (the
    default order) but must not touch last_watched_at."""
    _, headers = alice
    a = _create(client, headers, media_type="tv_show", title="A")
    b = _create(client, headers, media_type="tv_show", title="B")
    _create(client, headers, media_type="tv_show", title="C")  # never watched

    client.put(f"/media/{a['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.put(f"/media/{b['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    # touches updated_at only — must not count as watch activity
    client.patch(f"/media/{a['id']}", json={"is_favorite": True}, headers=headers)

    default_order = [i["title"] for i in client.get("/media", headers=headers).json()]
    assert default_order == ["A", "B", "C"]  # updated_at desc: the favorite edit put A back on top

    watched_order = [
        i["title"] for i in client.get("/media", params={"order_by": "last_watched"}, headers=headers).json()
    ]
    assert watched_order == ["B", "A", "C"]  # B's episode watch is more recent than A's; C never watched sorts last


def test_order_by_last_watched_status_to_watching_counts(client, alice):
    """Manually marking a show 'watching' (no episodes marked yet) must
    outrank an item with no watch activity at all — the whole point is
    surfacing it on Home without the user having to also find and mark an
    episode."""
    _, headers = alice
    _create(client, headers, media_type="tv_show", title="Untouched")
    marked = _create(client, headers, media_type="tv_show", title="Marked", status="want_to_watch")
    client.patch(f"/media/{marked['id']}", json={"status": "watching"}, headers=headers)

    order = [i["title"] for i in client.get("/media", params={"order_by": "last_watched"}, headers=headers).json()]
    assert order == ["Marked", "Untouched"]


def test_order_by_last_watched_status_to_completed_counts_for_films(client, alice):
    """Films have no episode rows at all, so marking one 'completed' IS the
    watch signal — it must count the same as an episode watch would for a
    show."""
    _, headers = alice
    _create(client, headers, title="Untouched")
    watched_film = _create(client, headers, title="Watched Film", status="want_to_watch")
    client.patch(f"/media/{watched_film['id']}", json={"status": "completed"}, headers=headers)

    order = [i["title"] for i in client.get("/media", params={"order_by": "last_watched"}, headers=headers).json()]
    assert order == ["Watched Film", "Untouched"]


def test_order_by_last_watched_create_with_watching_status_counts(client, alice):
    _, headers = alice
    _create(client, headers, title="Untouched", status="want_to_watch")
    _create(client, headers, title="Fresh Watch", status="watching")

    order = [i["title"] for i in client.get("/media", params={"order_by": "last_watched"}, headers=headers).json()]
    assert order == ["Fresh Watch", "Untouched"]


# ---------- list_media with lang param (lines 235-244) ----------


def test_list_media_lang_param_triggers_background_warmup(client, alice):
    """When lang!=en and a title has no cached translation, list_media adds a
    background warmup task. This exercises lines 235-244 in media.py."""
    _, headers = alice
    _create(client, headers, title="Dark", media_type="tv_show")
    # No TmdbCache rows exist → every entry is in missing_ids → warmup task added.
    r = client.get("/media", params={"lang": "es"}, headers=headers)
    assert r.status_code == 200
    assert len(r.json()) == 1


def test_list_media_lang_en_skips_translation_path(client, alice):
    """lang=en short-circuits the translation block entirely."""
    _, headers = alice
    _create(client, headers, title="Dark", media_type="tv_show")
    r = client.get("/media", params={"lang": "en"}, headers=headers)
    assert r.status_code == 200
