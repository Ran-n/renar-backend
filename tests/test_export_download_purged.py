#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 22:59:18.457676
Revised: 2026/12/14 22:59:18.679683

Regression test for the export download racing the purge: a file the purge
deletes after the readiness check is the same answer as no export (404), not a
server error from the file's stat.
"""

import pytest

pytestmark = pytest.mark.regression


def test_a_download_whose_file_is_purged_after_the_check_answers_404(client, alice, monkeypatch, tmp_path):
    _, headers = alice
    monkeypatch.setattr("renar_backend.routers.export.export_is_ready", lambda job, user: True)
    monkeypatch.setattr("renar_backend.routers.export.export_path", lambda user_id: tmp_path / "purged.7z")
    response = client.get("/export/data/download", headers=headers)
    assert response.status_code == 404
    assert response.json()["detail"] == "No export ready for this account"
