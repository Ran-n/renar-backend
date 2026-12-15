#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:21:49.762596
Revised: 2026/12/15 15:47:32.871996

The one-click update installs only releases signed with a built-in release
key: a release without a ``.minisig`` is blocked at the check, and a bad
signature stops ``prepare`` before the tarball is requested.
"""

import httpx
import pytest
from _update_fixture import (
    FEED_URL,
    TEST_KEY,
    TEST_SECRET,
    FakeForge,
    make_project,
    minisig,
    trust_test_key,
    write_be_pid,
)

from renar_backend import release_signature, self_update, update_check

TARBALL = "https://cdn.forge.test/blob"


@pytest.fixture
def forge(tmp_path, monkeypatch):
    forge = FakeForge(tmp_path)
    trust_test_key(monkeypatch)
    monkeypatch.setattr(update_check, "_http", forge.client)
    monkeypatch.setattr(update_check.settings, "update_feeds", [FEED_URL])
    project = make_project(tmp_path)
    write_be_pid(project)
    monkeypatch.setattr(update_check, "REPO", project)
    forge.project = project
    return forge


def _refused(forge, match: str) -> None:
    with pytest.raises(update_check.UpdateError, match=match):
        update_check.prepare(update_check.check("0.1.0"))
    assert TARBALL not in forge.requests or match == "not the signed one"
    assert list((forge.project / self_update.WORK_DIR).iterdir()) == []


def test_a_signed_release_is_offered_with_its_signature(forge):
    st = update_check.check("0.1.0")
    assert st.available and st.signature_url.endswith("renar_backend-0.2.0.tar.gz.minisig")
    assert update_check.prepare(st).is_dir()


def test_a_release_without_a_signature_is_blocked(forge):
    forge.feed = forge.release()
    forge.feed["assets"] = [a for a in forge.feed["assets"] if not a["name"].endswith(".minisig")]
    st = update_check.check("0.1.0")
    assert not st.available and not st.retryable
    assert "isn't signed with this server's key" in st.blocked_reason


def test_a_release_signed_with_another_key_is_refused_before_the_download(forge):
    forge.signature = minisig(forge.tarball, "0.2.0", secret=bytes(32))
    _refused(forge, "isn't signed with this server's key")


def test_a_signature_for_another_version_is_refused(forge):
    forge.signature = minisig(forge.tarball, "0.1.9")
    _refused(forge, "for another release")


def test_a_tampered_signature_is_refused(forge):
    lines = minisig(forge.tarball, "0.2.0").splitlines()
    lines[2] = lines[2].replace("0.2.0", "0.2.1")
    forge.signature = "\n".join(lines) + "\n"
    _refused(forge, "trusted comment's signature doesn't hold")


def test_an_unreadable_signature_is_refused(forge):
    forge.signature = "not a signature"
    _refused(forge, "unreadable signature")


def test_an_oversized_signature_is_refused(forge):
    forge.signature = "x" * (release_signature.MAX_SIGNATURE_BYTES + 1)
    _refused(forge, "is over")


def test_an_oversized_checksum_file_is_refused_before_it_is_read_whole(forge):
    forge.checksum = forge.checksum + "x" * update_check.MAX_CHECKSUM_BYTES
    _refused(forge, ".b3 is over")


def test_bytes_the_signature_doesnt_cover_are_refused_after_the_download(forge):
    """A signer that stated the right sum but signed other bytes."""
    b2 = release_signature.new_blake2b()
    b2.update(b"other bytes")
    comment = release_signature.trusted_comment("0.2.0", "renar_backend-0.2.0.tar.gz", forge.checksum.split()[0])
    forge.signature = release_signature.sign(TEST_SECRET, TEST_KEY, b2.digest(), comment=comment)
    _refused(forge, "not the signed one")


def test_a_missing_signature_file_is_a_download_failure(forge):
    forge.signature = None
    real = forge.handler

    def handler(request):
        if str(request.url).endswith(".minisig"):
            return httpx.Response(404)
        return real(request)

    forge.handler = handler
    _refused(forge, "Couldn't download the release")
