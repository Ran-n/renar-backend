#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:20:51.574454
Revised: 2026/12/07 15:39:09.727990

Release signatures in minisign's format, as the updater standard asks:
anyone can check a release tarball with ``minisign -Vm <file> -P <key>``.

A ``.minisig`` holds four lines:

    untrusted comment: signature from renar-backend-sign
    base64("ED" + key id + Ed25519 signature over the file's BLAKE2b-512 hash)
    trusted comment: renar-backend-release-v2 version:<version> file:<name> blake3:<hash>
    base64(Ed25519 signature over the first signature + the trusted comment)

The one-click update (update_check.py) checks the second signature and the
trusted comment (built from the offered version, file name and the BLAKE3
sum in the release's ``.b3``) before downloading the tarball, and the first
signature against the BLAKE2b-512 hash of the bytes it received after. Only
the prehashed mode (``ED``) is read.
"""

import base64
import binascii
import hashlib
from dataclasses import dataclass

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey, Ed25519PublicKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

APP = "renar-backend"
COMMENT_TAG = f"{APP}-release-v2"
UNTRUSTED_COMMENT = f"untrusted comment: signature from {APP}-sign"
MAX_SIGNATURE_BYTES = 1024
_TRUSTED_PREFIX = "trusted comment: "
_UNTRUSTED_PREFIX = "untrusted comment: "
_PREHASHED = b"ED"
_KEY_ALGORITHM = b"Ed"
KEY_ID_BYTES = 8
SIGNATURE_BYTES = 64


@dataclass(frozen=True)
class ReleaseKey:
    """A trusted public key and its minisign key id (the first 8 bytes of the
    BLAKE3 hash of the key; tests/test_release_signature.py checks each one)."""

    public_hex: str
    key_id_hex: str

    @property
    def public(self) -> bytes:
        return bytes.fromhex(self.public_hex)

    @property
    def key_id(self) -> bytes:
        return bytes.fromhex(self.key_id_hex)

    def minisign_form(self) -> str:
        """The key as minisign prints it: base64 of "Ed" + key id + key."""
        return base64.b64encode(_KEY_ALGORITHM + self.key_id + self.public).decode("ascii")


# The signing key first; the second is the backup, kept only in the owner's
# KeePass, used only to sign a key rotation. README "Check a download" lists
# both in minisign's form (tests/test_release_signature.py keeps them equal).
RELEASE_KEYS: tuple[ReleaseKey, ...] = (
    ReleaseKey(
        public_hex="a66cdadfea741d1cfc80829c4b725541219aad37872db46e4dc05009414eb5f7",
        key_id_hex="c070e6440be86ec8",
    ),
    ReleaseKey(
        public_hex="dac8cf47cbe8ae450dbb60c330e636453f2651f78f7e53e108bec3f126b35203",
        key_id_hex="9d59df44bf1e89ec",
    ),
)


class SignatureError(Exception):
    """Why a release signature was refused, in words fit for the log and the Update page."""


@dataclass(frozen=True)
class Minisig:
    key_id: bytes
    file_signature: bytes
    trusted_comment: str
    comment_signature: bytes


def trusted_comment(version: str, file_name: str, blake3_hex: str) -> str:
    """The release statement a signature must carry for this version and file."""
    return f"{COMMENT_TAG} version:{version} file:{file_name} blake3:{blake3_hex.lower()}"


def _b64(text: str, what: str) -> bytes:
    try:
        return base64.b64decode(text.strip(), validate=True)
    except (binascii.Error, ValueError) as exc:
        raise SignatureError(f"unreadable signature: {what} is not base64") from exc


def parse(text: str) -> Minisig:
    """The parts of a ``.minisig``; SignatureError("unreadable …") otherwise."""
    lines = text.replace("\r\n", "\n").strip("\n").split("\n")
    if len(lines) != 4:
        raise SignatureError(f"unreadable signature: {len(lines)} lines instead of 4")
    untrusted, first, trusted, second = lines
    if not untrusted.startswith(_UNTRUSTED_PREFIX):
        raise SignatureError("unreadable signature: no untrusted comment line")
    if not trusted.startswith(_TRUSTED_PREFIX):
        raise SignatureError("unreadable signature: no trusted comment line")
    blob = _b64(first, "the signature line")
    if len(blob) != 2 + KEY_ID_BYTES + SIGNATURE_BYTES:
        raise SignatureError("unreadable signature: the signature line has the wrong length")
    if blob[:2] != _PREHASHED:
        raise SignatureError("unreadable signature: not a prehashed (ED) minisign signature")
    comment_signature = _b64(second, "the trusted comment's signature")
    if len(comment_signature) != SIGNATURE_BYTES:
        raise SignatureError("unreadable signature: the trusted comment's signature has the wrong length")
    return Minisig(
        key_id=blob[2 : 2 + KEY_ID_BYTES],
        file_signature=blob[2 + KEY_ID_BYTES :],
        trusted_comment=trusted[len(_TRUSTED_PREFIX) :],
        comment_signature=comment_signature,
    )


def _holds(public: bytes, signature: bytes, data: bytes) -> bool:
    try:
        Ed25519PublicKey.from_public_bytes(public).verify(signature, data)
    except InvalidSignature:
        return False
    return True


@dataclass(frozen=True)
class Statement:
    """What a release signature states: the version, the file and its BLAKE3 sum."""

    version: str
    file_name: str
    blake3_hex: str


def check_statement(
    text: str, statement: Statement, *, keys: tuple[ReleaseKey, ...] | None = None
) -> tuple[Minisig, ReleaseKey]:
    """Before the download: the signature is by a trusted key (``keys``, the
    built-in ones by default) and states this version, file and hash. Returns
    it with the key that signed it."""
    sig = parse(text)
    trusted = RELEASE_KEYS if keys is None else keys
    key = next((k for k in trusted if k.key_id == sig.key_id), None)
    if key is None:
        raise SignatureError("not signed with this server's release key: unknown key id")
    if not _holds(key.public, sig.comment_signature, sig.file_signature + sig.trusted_comment.encode("utf-8")):
        raise SignatureError("not signed with this server's release key: the trusted comment's signature doesn't hold")
    expected = trusted_comment(statement.version, statement.file_name, statement.blake3_hex)
    if sig.trusted_comment != expected:
        raise SignatureError(f"the signature is for another release: {sig.trusted_comment!r}")
    return sig, key


def check_file(sig: Minisig, key: ReleaseKey, blake2b_512: bytes) -> None:
    """After the download: the first signature holds for the bytes received."""
    if not _holds(key.public, sig.file_signature, blake2b_512):
        raise SignatureError("the downloaded file is not the signed one")


def new_blake2b() -> hashlib.blake2b:
    """The hash minisign's prehashed mode signs: BLAKE2b-512."""
    return hashlib.blake2b(digest_size=64)


def public_key(secret: bytes) -> bytes:
    """The raw Ed25519 public key of a 32-byte secret seed."""
    return Ed25519PrivateKey.from_private_bytes(secret).public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)


def sign(secret: bytes, key: ReleaseKey, blake2b_512: bytes, *, comment: str) -> str:
    """A ``.minisig`` text for a file whose BLAKE2b-512 hash is ``blake2b_512``."""
    if "\n" in comment or "\r" in comment:
        raise ValueError("a trusted comment is one line")
    private = Ed25519PrivateKey.from_private_bytes(secret)
    file_signature = private.sign(blake2b_512)
    comment_signature = private.sign(file_signature + comment.encode("utf-8"))
    first = base64.b64encode(_PREHASHED + key.key_id + file_signature).decode("ascii")
    second = base64.b64encode(comment_signature).decode("ascii")
    return f"{UNTRUSTED_COMMENT}\n{first}\n{_TRUSTED_PREFIX}{comment}\n{second}\n"
