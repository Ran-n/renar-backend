#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:26:37.017272
Revised: 2026/12/26 00:27:26.460823

Release signatures (release_signature.py) and the ``renar-backend-sign``
command (release_sign.py): a signature verifies; a changed byte, another key,
a truncated file and a tampered trusted comment each fail with their own
reason; the built-in keys match their ids and the README.
"""

import base64
import io
import os
import re
import stat
import tomllib
from pathlib import Path

import blake3
import pytest
from _update_fixture import TEST_KEY, TEST_SECRET, minisig

from renar_backend import release_sign, release_signature
from renar_backend.release_signature import SignatureError

README = Path(__file__).resolve().parents[1] / "README.md"
DATA = b"renar_backend release bytes"
NAME = "renar_backend-1.2.3.tar.gz"
ROOT = Path(__file__).resolve().parent.parent


def _b2(data: bytes) -> bytes:
    h = release_signature.new_blake2b()
    h.update(data)
    return h.digest()


def _statement(text: str):
    statement = release_signature.Statement("1.2.3", NAME, blake3.blake3(DATA).hexdigest())
    return release_signature.check_statement(text, statement, keys=(TEST_KEY,))


def test_a_good_signature_verifies():
    sig, key = _statement(minisig(DATA, "1.2.3"))
    release_signature.check_file(sig, key, _b2(DATA))
    assert key == TEST_KEY


def test_a_changed_byte_fails():
    sig, key = _statement(minisig(DATA, "1.2.3"))
    with pytest.raises(SignatureError, match="not the signed one"):
        release_signature.check_file(sig, key, _b2(DATA + b"!"))


def test_another_key_fails():
    with pytest.raises(SignatureError, match="unknown key id"):
        _statement(minisig(DATA, "1.2.3", secret=bytes(32)))


@pytest.mark.parametrize(
    ("mangle", "reason"),
    [
        (lambda lines: lines[:3], "3 lines instead of 4"),
        (lambda lines: ["nope", *lines[1:]], "no untrusted comment line"),
        (lambda lines: [lines[0], lines[1], "nope", lines[3]], "no trusted comment line"),
        (lambda lines: [lines[0], "!!", *lines[2:]], "signature line is not base64"),
        (lambda lines: [lines[0], lines[1][:-8], *lines[2:]], "wrong length"),
        (lambda lines: [lines[0], lines[1], lines[2], lines[3][:-8]], "trusted comment's signature has the wrong"),
    ],
)
def test_a_truncated_or_broken_file_fails(mangle, reason):
    text = "\n".join(mangle(minisig(DATA, "1.2.3").splitlines()))
    with pytest.raises(SignatureError, match=reason):
        _statement(text)


def test_a_legacy_signature_is_unreadable():
    lines = minisig(DATA, "1.2.3").splitlines()
    blob = base64.b64decode(lines[1])
    lines[1] = base64.b64encode(b"Ed" + blob[2:]).decode()
    with pytest.raises(SignatureError, match="not a prehashed"):
        _statement("\n".join(lines))


def test_a_tampered_trusted_comment_fails():
    lines = minisig(DATA, "1.2.3").splitlines()
    lines[2] = lines[2].replace("1.2.3", "9.9.9")
    with pytest.raises(SignatureError, match="doesn't hold"):
        _statement("\n".join(lines))


def test_a_comment_is_one_line():
    with pytest.raises(ValueError, match="one line"):
        release_signature.sign(TEST_SECRET, TEST_KEY, _b2(DATA), comment="a\nb")


# ---------- the built-in keys ----------


def test_each_built_in_key_id_is_its_blake3_prefix():
    assert len(release_signature.RELEASE_KEYS) == 2
    for key in release_signature.RELEASE_KEYS:
        assert release_sign.key_id(key.public) == key.key_id


def test_the_readme_publishes_the_built_in_keys_in_order(capsys):
    assert release_sign.main(["keys"]) == 0
    printed = capsys.readouterr().out.split()
    published = re.findall(r"^(RW[A-Za-z0-9+/]{54})$", README.read_text(encoding="utf-8"), re.MULTILINE)
    assert printed == published


# ---------- the command ----------


@pytest.fixture
def checkout(tmp_path, monkeypatch):
    """A release checkout at 1.2.3 whose built-in key is the test key."""
    (tmp_path / "pyproject.toml").write_text('[project]\nversion = "1.2.3"\n', encoding="utf-8")
    (tmp_path / NAME).write_bytes(DATA)
    (tmp_path / "secret.key").write_text(TEST_SECRET.hex() + "\n", encoding="ascii")
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr(release_sign, "CHECKOUT_PYPROJECT", tmp_path / "pyproject.toml")
    monkeypatch.setattr(release_signature, "RELEASE_KEYS", (TEST_KEY,))
    return tmp_path


def test_sign_then_verify(checkout, capsys):
    assert release_sign.main(["sign", "secret.key", NAME]) == 0
    assert release_sign.main(["verify", NAME]) == 0
    assert f"{NAME}: signed by a release key" in capsys.readouterr().out


def test_the_rust_servers_program_is_signed_as_the_tarball_is(checkout, capsys):
    program = "renar-server-1.2.3-linux-x86_64"
    (checkout / program).write_bytes(DATA)
    assert release_sign.main(["sign", "secret.key", program]) == 0
    assert release_sign.main(["verify", program]) == 0
    assert f"version:1.2.3 file:{program} blake3:" in (checkout / f"{program}.minisig").read_text(encoding="utf-8")


def test_sign_reads_the_key_from_standard_input(checkout, monkeypatch):
    monkeypatch.setattr("sys.stdin", io.StringIO(TEST_SECRET.hex()))
    assert release_sign.main(["sign", "-", NAME]) == 0
    assert (checkout / f"{NAME}.minisig").is_file()


def test_verify_reports_a_bad_or_missing_signature(checkout, capsys):
    (checkout / "renar_backend-1.2.3.tar.gz.minisig").write_text(minisig(b"else", "1.2.3"), encoding="utf-8")
    other = checkout / "missing.tar.gz"
    other.write_bytes(b"x")
    assert release_sign.main(["verify", NAME, str(other)]) == 1
    out = capsys.readouterr().out
    assert "for another release" in out and "missing.tar.gz:" in out


@pytest.mark.parametrize(
    ("argv", "message"),
    [
        (["sign", "secret.key", "renar_backend-9.9.9.tar.gz"], "named renar_backend-1.2.3.tar.gz and renar-server-"),
        (["sign", "other.key", NAME], "not one of the built-in release keys"),
        (["sign", "bad.key", NAME], "not hex"),
        (["sign", "short.key", NAME], "must be 32 bytes"),
    ],
)
def test_sign_refuses(checkout, argv, message):
    (checkout / "other.key").write_text(bytes(32).hex(), encoding="ascii")
    (checkout / "bad.key").write_text("zz", encoding="ascii")
    (checkout / "short.key").write_text("00ff", encoding="ascii")
    with pytest.raises(SystemExit, match=message):
        release_sign.main(argv)


def test_keygen_never_overwrites_and_public_matches(checkout, capsys):
    path = checkout / "keys" / "new.key"
    release_sign.main(["keygen", str(path)])
    made = capsys.readouterr().out
    release_sign.main(["public", str(path)])
    assert capsys.readouterr().out == made
    with pytest.raises(SystemExit, match="refusing to overwrite"):
        release_sign.main(["keygen", str(path)])


def test_keygen_refusing_an_existing_key_leaves_it_untouched(checkout):
    path = checkout / "keys" / "kept.key"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("existing secret\n", encoding="utf-8")
    with pytest.raises(SystemExit, match="refusing to overwrite"):
        release_sign.main(["keygen", str(path)])
    assert path.read_text(encoding="utf-8") == "existing secret\n"


@pytest.mark.skipif(os.name == "nt", reason="POSIX permission bits")
def test_keygen_writes_the_secret_owner_only(checkout):
    """Regression: the key was created with the default mode, so it was readable
    by other users on the machine. It is created 0600."""
    path = checkout / "keys" / "owner.key"
    release_sign.main(["keygen", str(path)])
    assert stat.S_IMODE(path.stat().st_mode) == 0o600


def test_the_version_comes_from_the_checkout_not_the_working_directory(tmp_path, monkeypatch):
    """Regression: the version was read from ./pyproject.toml, so `sign` run
    anywhere but the checkout died with a traceback."""
    monkeypatch.chdir(tmp_path)  # no pyproject.toml here
    declared = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))["project"]["version"]
    assert release_sign.checkout_version() == declared


def test_a_missing_checkout_is_a_clear_refusal(tmp_path, monkeypatch, capsys):
    monkeypatch.setattr(release_sign, "CHECKOUT_PYPROJECT", tmp_path / "nowhere" / "pyproject.toml")
    with pytest.raises(SystemExit, match="can't be read.*need a renar-backend checkout"):
        release_sign.main(["verify", NAME])


def test_a_checkout_without_a_version_is_a_clear_refusal(tmp_path):
    path = tmp_path / "pyproject.toml"
    path.write_text("[tool.x]\nvalue = 1\n", encoding="utf-8")
    with pytest.raises(SystemExit, match="has no project version"):
        release_sign.checkout_version(path)


def test_the_entry_point_exits_with_the_result(checkout, monkeypatch):
    monkeypatch.setattr("sys.argv", ["renar-backend-sign", "keys"])
    with pytest.raises(SystemExit) as exc:
        release_sign.cli()
    assert exc.value.code == 0
