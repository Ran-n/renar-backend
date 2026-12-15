#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:22:06.600306
Revised: 2026/12/14 03:22:06.600306

An upload refused while it is being read answers with that refusal: a zip
with more entries than an import may read is 413 "This file is too large to
import.", and one packed in a way that can't be read safely is 422 "This file
is damaged and can't be read.", never a server error or "Unrecognized export
file".
"""

import io
import zipfile

from renar_backend.users import import_limits


def _zip(compression: int = zipfile.ZIP_DEFLATED) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression) as zf:
        zf.writestr("gdpr-data/user_tv_show_data.csv", "a,b\n")
        zf.writestr("gdpr-data/other.csv", "a,b\n")
    return buf.getvalue()


def _post(client, headers, data: bytes):
    return client.post("/import", files={"file": ("export.zip", data, "application/zip")}, headers=headers)


def test_a_zip_with_too_many_entries_is_refused_as_too_large(client, alice, monkeypatch):
    _, headers = alice
    monkeypatch.setattr(import_limits, "MAX_ARCHIVE_ENTRIES", 1)
    r = _post(client, headers, _zip())
    assert r.status_code == 413 and r.json()["detail"] == "This file is too large to import."


def test_a_zip_packed_with_an_unbounded_method_is_refused_as_damaged(client, alice):
    _, headers = alice
    r = _post(client, headers, _zip(zipfile.ZIP_BZIP2))
    assert r.status_code == 422 and r.json()["detail"] == "This file is damaged and can't be read."
