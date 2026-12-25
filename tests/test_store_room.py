#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 19:42:35.494703
Revised: 2026/12/25 19:50:21.214589

What the public picture routes keep on the disk: at most so many bytes an hour
for one address, so many in all, and never the disk's last free bytes. Past any
of them a picture is still shown, only not stored.
"""

import shutil
from types import SimpleNamespace

import pytest

from renar_backend.database import SessionLocal
from renar_backend.image_urls import artwork_id_for
from renar_backend.media import store_room
from renar_backend.media.fetch_budget import FetchBudget
from renar_backend.media.image_service import image_row_for
from renar_backend.models import ExternalImage
from renar_backend.routers import catalog_images

pytestmark = pytest.mark.regression

PICTURE = b"\xff\xd8\xff\xe0" + b"p" * 996  # 1000 bytes


@pytest.fixture
def show(client, fake_tmdb):
    """Ask for the picture ``name``; whether it is in the store afterwards."""

    def _show(name: str) -> bool:
        fake_tmdb.bytes[f"/t/p/w342/{name}.jpg"] = PICTURE + name.encode()
        r = client.get(f"/images/artwork/{artwork_id_for(f'/{name}.jpg')}?size=w342")
        assert (r.status_code, r.content) == (200, PICTURE + name.encode())
        with SessionLocal() as db:
            return db.query(ExternalImage).filter_by(key=f"w342/{name}.jpg").count() == 1

    return _show


def test_a_budget_can_count_bytes():
    budget = FetchBudget(limit=100, window=10)
    assert budget.take("a", now=0, cost=60)
    assert not budget.take("a", now=1, cost=41)  # refused whole: nothing spent
    assert budget.take("a", now=1, cost=40)
    assert not budget.take("a", now=2, cost=1)
    assert budget.take("a", now=10, cost=60)  # the first 60 left the window


def test_past_its_bytes_an_address_still_sees_pictures_that_are_not_kept(show, monkeypatch):
    monkeypatch.setattr(catalog_images, "_stored", FetchBudget(limit=2500, window=3600))
    assert [show("a"), show("b"), show("c")] == [True, True, False]


def test_exempt_addresses_have_no_byte_budget(show, monkeypatch):
    monkeypatch.setattr(catalog_images, "_stored", FetchBudget(limit=0, window=3600))
    exempt = SimpleNamespace(exempt_ips=["testclient"], trust_proxy_headers=False)
    monkeypatch.setattr(catalog_images.site_settings, "snapshot", lambda: exempt)
    assert show("a")


def test_a_full_store_keeps_no_more_pictures(show, monkeypatch):
    monkeypatch.setattr(store_room, "MAX_CATALOG_BYTES", 2500)
    assert [show("a"), show("b"), show("c")] == [True, True, False]


def test_what_was_stored_before_a_restart_counts_and_uploads_do_not(show, monkeypatch):
    monkeypatch.setattr(store_room, "MAX_CATALOG_BYTES", 2500)
    with SessionLocal() as db:
        image_row_for(b"u" * 5000, db)  # an upload
        db.commit()
    assert show("a") and show("b")
    catalog_images._room.clear()
    assert not show("c")


def test_the_disks_last_free_bytes_are_left_alone(show, monkeypatch, caplog):
    monkeypatch.setattr(store_room, "MIN_FREE_BYTES", shutil.disk_usage(store_room.storage.IMAGES_ROOT.anchor).total)
    assert not show("a")
    assert "catalog pictures are not kept" in caplog.text


def test_the_count_is_read_again_after_a_minute(monkeypatch):
    clock = [1000.0]
    counts = []
    monkeypatch.setattr(store_room.time, "monotonic", lambda: clock[0])
    monkeypatch.setattr(store_room, "_stored_bytes", lambda db: counts.append(db) or 0)
    monkeypatch.setattr(store_room, "_free_bytes", lambda: 10 * store_room.MIN_FREE_BYTES)
    room = store_room.StoreRoom()
    for now in (1000.0, 1059.0, 1061.0):
        clock[0] = now
        assert room.take(None, 1)
    assert len(counts) == 2
