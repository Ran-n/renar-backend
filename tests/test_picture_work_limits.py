#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 19:42:35.541739
Revised: 2026/12/25 19:50:21.180282

Pictures are decoded at most two at a time and never while the request holds a
database connection; unused images are collected one at a time.
"""

import base64
import io
import threading
import time
from concurrent.futures import ThreadPoolExecutor

import pytest
from PIL import Image as PILImage

from renar_backend.database import SessionLocal, engine
from renar_backend.media import image_service, image_utils
from renar_backend.models import MediaType, User, utcnow
from renar_backend.routers import auth, media

pytestmark = pytest.mark.regression


def _jpeg() -> bytes:
    out = io.BytesIO()
    PILImage.new("RGB", (8, 8)).save(out, format="JPEG")
    return out.getvalue()


class _Busiest:
    """Stands in for a function; ``most`` is how many calls ever ran at once."""

    def __init__(self, answer):
        self.answer, self.now, self.most, self._lock = answer, 0, 0, threading.Lock()

    def __call__(self, *_args):
        with self._lock:
            self.now += 1
            self.most = max(self.most, self.now)
        time.sleep(0.05)
        with self._lock:
            self.now -= 1
        return self.answer


def test_at_most_two_pictures_are_decoded_at_once(monkeypatch):
    decode = _Busiest(b"jpeg")
    monkeypatch.setattr(image_utils, "_normalized", decode)
    with ThreadPoolExecutor(8) as pool:
        assert list(pool.map(lambda _: image_utils.normalize_jpeg(b"", (1, 1)), range(8))) == [b"jpeg"] * 8
    assert decode.most == 2


def test_a_refused_picture_frees_its_turn():
    for _ in range(3):
        with pytest.raises(image_utils.HTTPException):
            image_utils.normalize_jpeg(b"not a picture", (1, 1))
    assert image_utils.normalize_jpeg(_jpeg(), (4, 4))


def _premium(user_id: int) -> None:
    with SessionLocal() as db:
        db.get(User, user_id).premium_until = utcnow().replace(year=2100)
        db.commit()


@pytest.fixture
def held(monkeypatch) -> list[int]:
    """How many pooled connections were in use at each decode."""
    counts: list[int] = []
    for module in (auth, media):
        real = module.normalize_jpeg

        def counted(*args, _real=real):
            counts.append(engine.pool.checkedout())
            return _real(*args)

        monkeypatch.setattr(module, "normalize_jpeg", counted)
    return counts


def test_a_request_holds_no_connection_while_its_pictures_are_decoded(client, alice, held):
    user, headers = alice
    _premium(user["id"])
    show = client.post("/media", json={"title": "A show", "media_type": MediaType.tv_show}, headers=headers).json()[
        "id"
    ]
    encoded = base64.b64encode(_jpeg()).decode()
    baseline = engine.pool.checkedout()

    profile = {"username": "alicia", "avatar_b64": encoded, "background_b64": encoded}
    assert client.patch("/auth/profile", json=profile, headers=headers).json()["username"] == "alicia"
    for place in ("poster", "backdrop", "episodes/1/1/still"):
        r = client.put(f"/media/{show}/{place}", json={"image_b64": encoded}, headers=headers)
        assert r.status_code == 200, r.text

    assert held == [baseline] * 5


def test_unused_images_are_collected_one_at_a_time(client, monkeypatch):
    with SessionLocal() as db:
        ids = [image_service.image_row_for(f"unused {n}".encode(), db).id for n in range(6)]
        db.commit()
    delete = _Busiest(False)
    monkeypatch.setattr(image_service, "_delete_row_unless_referenced", delete)
    with ThreadPoolExecutor(6) as pool:
        list(pool.map(image_service._collect, ids))
    assert delete.most == 1
