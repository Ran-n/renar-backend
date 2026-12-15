#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:46:46.787123
Revised: 2026/12/10 20:02:10.973496

Shared media test helpers: the library POST helper, a sample film, a premium switch and a PNG.
"""

import base64
import io
from datetime import timedelta

from PIL import Image as PILImage

from renar_backend.database import SessionLocal
from renar_backend.models import User, utcnow


def _create(client, headers, **overrides) -> dict:
    payload = {"media_type": "film", "title": "Heat"}
    payload.update(overrides)
    r = client.post("/media", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _set_premium(user_id: int, days: int = 30) -> None:
    db = SessionLocal()
    try:
        db.get(User, user_id).premium_until = utcnow() + timedelta(days=days)
        db.commit()
    finally:
        db.close()


def _png_b64(color: tuple[int, int, int] = (200, 30, 30)) -> str:
    img = PILImage.new("RGB", (20, 30), color)
    out = io.BytesIO()
    img.save(out, format="PNG")
    return base64.b64encode(out.getvalue()).decode()
