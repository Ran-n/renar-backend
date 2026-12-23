#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:44.219045
Revised: 2026/12/23 14:19:50.295755

Pictures through a Renar import (users/renar_import_pictures.py): uploaded ones
from the archive, catalog ones downloaded again, the premium rules, and every
picture that can't be restored left out and counted.
"""

import io

import pytest
from _media_helpers import _create, _png_b64, _set_premium
from _renar_archive import FILM, SHOW, archive, film, jpeg, run_import
from PIL import Image as PILImage

from renar_backend.database import SessionLocal
from renar_backend.media.storage import image_path
from renar_backend.models import EpisodeCustomStill, LibraryEntry, User
from renar_backend.users import archive_reader, renar_import_pictures

pytestmark = pytest.mark.regression

_FILE = f"images/{'a' * 64}.jpg"
_OTHER = f"images/{'b' * 64}.jpg"
_PICKED = "https://image.tmdb.org/t/p/w500/alt1.jpg"
_PICKED_PATH = "/t/p/w500/alt1.jpg"


@pytest.fixture
def premium(alice) -> int:
    _set_premium(alice[0]["id"])
    return alice[0]["id"]


def _row(name: str = "Heat", **fields) -> dict:
    return film(name, status="watching", **fields)


def _entry(user_id: int) -> LibraryEntry:
    with SessionLocal() as db:
        entry = db.query(LibraryEntry).filter(LibraryEntry.user_id == user_id).order_by(LibraryEntry.id).first()
        _ = entry.custom_poster_image, entry.custom_backdrop_image
        return entry


def _counts(summary: dict) -> tuple[int, int]:
    return summary["pictures"], summary["pictures_skipped"]


def test_an_uploaded_picture_goes_through_the_store_at_its_largest_size(premium):
    big = jpeg(size=(2000, 3000))
    summary = run_import(premium, archive({_FILE: big}, library=[_row(poster=_FILE, backdrop=_FILE)]))
    entry = _entry(premium)
    sizes = [
        PILImage.open(io.BytesIO(image_path(image.hash).read_bytes())).size
        for image in (entry.custom_poster_image, entry.custom_backdrop_image)
    ]
    assert sizes == [(800, 1200), (480, 720)]
    assert _counts(summary) == (2, 0)


def test_an_account_without_premium_gets_only_its_avatar(alice):
    user_id = alice[0]["id"]
    stills = [{"season": 1, "episode": 1, "image": _FILE}]
    files = {
        "profile": {"avatar": _FILE, "background": _FILE},
        "library": [_row(poster=_FILE, backdrop=_FILE), {**SHOW, "status": "watching", "episode_stills": stills}],
    }
    data = archive({_FILE: jpeg()}, **files)
    assert _counts(run_import(user_id, data)) == (1, 4)
    with SessionLocal() as db:
        user = db.get(User, user_id)
        assert (user.avatar_id is None, user.background_id) == (False, None)
    _set_premium(user_id)  # subscribed: the same file brings the rest
    assert _counts(run_import(user_id, data)) == (4, 0)


def test_a_picture_already_there_is_kept(client, alice, premium):
    item = _create(client, alice[1], title="Heat")
    client.put(f"/media/{item['id']}/poster", json={"image_b64": _png_b64()}, headers=alice[1]).raise_for_status()
    before = _entry(premium).custom_poster_image_id
    assert _counts(run_import(premium, archive({_FILE: jpeg()}, library=[_row(poster=_FILE)]))) == (0, 0)
    assert _entry(premium).custom_poster_image_id == before


def test_stills_need_a_real_episode_of_a_show(premium):
    stills = [
        {"season": 1, "episode": 1, "image": _FILE},
        {"season": 1, "episode": 1, "image": _OTHER},
        {"season": -1, "episode": 1, "image": _FILE},
        {"season": 1, "episode": "2", "image": _FILE},
        {"season": 1, "episode": 3, "image": None},
        7,
    ]
    rows = [{**SHOW, "status": "watching", "episode_stills": stills}, _row(episode_stills=stills)]
    run_import(premium, archive({_FILE: jpeg(), _OTHER: jpeg((1, 1, 1))}, library=rows))
    with SessionLocal() as db:
        assert [(s.season, s.episode) for s in db.query(EpisodeCustomStill)] == [(1, 1)]


def test_a_picked_picture_is_downloaded_again_and_remembers_where_from(premium, fake_tmdb):
    fake_tmdb.record_film()
    fake_tmdb.bytes[_PICKED_PATH] = jpeg()
    summary = run_import(premium, archive(library=[{**FILM, "status": "watching", "poster": _PICKED}]))
    assert _counts(summary) == (1, 0)
    assert _entry(premium).custom_poster_image.source_url == _PICKED


@pytest.mark.parametrize(
    "ref",
    [
        "https://evil.example/t/p/w500/alt1.jpg",
        "https://image.tmdb.org/t/p/w500/../../secret.jpg",
        "file:///etc/passwd",
        "images/../library.json",
        "library.json",
        7,
        [_FILE],
    ],
)
def test_nothing_else_is_ever_read_or_fetched(premium, fake_tmdb, ref):
    assert _counts(run_import(premium, archive(library=[_row(poster=ref)]))) == (0, 1)
    assert fake_tmdb.image_calls == []


def test_the_catalog_is_not_asked_again_once_it_is_down(premium, fake_tmdb, monkeypatch):
    monkeypatch.setattr(renar_import_pictures, "_DOWNLOAD_BATCH", 1)
    asked = []
    real = renar_import_pictures.download_artwork
    monkeypatch.setattr(
        renar_import_pictures, "download_artwork", lambda *source: asked.append(source) or real(*source)
    )
    fake_tmdb.down = True
    rows = [_row(f"Film {n}", poster=f"https://image.tmdb.org/t/p/w500/alt{n}.jpg") for n in range(3)]
    assert _counts(run_import(premium, archive(library=rows))) == (0, 3)
    assert len(asked) == 1


def test_a_picture_the_catalog_lost_does_not_stop_the_others(premium, fake_tmdb):
    fake_tmdb.bytes[_PICKED_PATH] = jpeg()
    lost = "https://image.tmdb.org/t/p/w780/gone.jpg"
    assert _counts(run_import(premium, archive(library=[_row(poster=_PICKED, backdrop=lost)]))) == (1, 1)


def test_missing_and_damaged_files_are_counted(premium):
    rows = [_row(poster=_FILE, backdrop=_OTHER)]
    assert _counts(run_import(premium, archive({_FILE: b"not a picture"}, library=rows))) == (0, 2)


def test_a_file_many_episodes_share_is_decoded_once(premium, monkeypatch):
    sizes = []
    real = renar_import_pictures.normalize_jpeg
    monkeypatch.setattr(
        renar_import_pictures, "normalize_jpeg", lambda raw, size: sizes.append(size) or real(raw, size)
    )
    stills = [{"season": 1, "episode": n, "image": _FILE} for n in range(1, 6)]
    row = {**SHOW, "status": "watching", "episode_stills": stills, "poster": _FILE}
    assert _counts(run_import(premium, archive({_FILE: jpeg()}, library=[row]))) == (6, 0)
    assert sizes == [(800, 1200), (1280, 720)]


def test_an_archive_whose_pictures_are_refused_is_read_once(premium, monkeypatch):
    monkeypatch.setattr(renar_import_pictures, "_ARCHIVE_BATCH", 1)
    monkeypatch.setitem(archive_reader.LIMITS, "read_bytes", 5_000)
    reads = []
    real = archive_reader.read
    monkeypatch.setattr(archive_reader, "read", lambda data, names: reads.append(names) or real(data, names))
    pictures = {_FILE: b"x" * 6_000, _OTHER: jpeg()}
    summary = run_import(premium, archive(pictures, library=[_row(poster=_FILE, backdrop=_OTHER)]))
    assert _counts(summary) == (0, 2)
    assert summary["library_entries"] == 1
    assert len(reads) == 2  # the JSON files, then the first picture


def test_pictures_past_the_cap_are_counted(premium, monkeypatch):
    monkeypatch.setattr(renar_import_pictures, "MAX_IMPORT_PICTURES", 1)
    data = archive({_FILE: jpeg()}, library=[_row(poster=_FILE, backdrop=_FILE)])
    assert _counts(run_import(premium, data)) == (1, 1)


def _while_reading(monkeypatch, change) -> None:
    """Run ``change(db)`` in another session once the pictures are being read."""
    real = renar_import_pictures.normalize_jpeg

    def changed_first(raw, max_size):
        with SessionLocal() as db:
            change(db)
            db.commit()
        return real(raw, max_size)

    monkeypatch.setattr(renar_import_pictures, "normalize_jpeg", changed_first)


def test_a_title_removed_meanwhile_loses_only_its_pictures(premium, monkeypatch):
    def remove(db):
        for entry in db.query(LibraryEntry):
            db.delete(entry)

    _while_reading(monkeypatch, remove)
    assert _counts(run_import(premium, archive({_FILE: jpeg()}, library=[_row(poster=_FILE)]))) == (0, 1)


def test_an_account_deleted_before_its_pictures_ends_the_run(alice, monkeypatch):
    from renar_backend.users import renar_import

    real = renar_import.import_pictures

    def as_deleted(db, run, slots, *, archive):
        run.user_id = 2_000_000_000
        real(db, run, slots, archive=archive)

    monkeypatch.setattr(renar_import, "import_pictures", as_deleted)
    renar_import.run(alice[0]["id"], archive())
    assert renar_import.progress(alice[0]["id"])["error"] == "This account no longer exists."


def test_a_picture_set_meanwhile_in_the_app_is_kept(client, alice, premium, monkeypatch):
    def upload(_db):
        client.patch("/auth/profile", json={"avatar_b64": _png_b64((3, 3, 3))}, headers=alice[1]).raise_for_status()

    _while_reading(monkeypatch, upload)
    assert _counts(run_import(premium, archive({_FILE: jpeg()}, profile={"avatar": _FILE}))) == (0, 0)
