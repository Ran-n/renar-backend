#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:51:51.479870
Revised: 2026/12/26 00:42:09.283447

Phones paired with admin accounts: a phone proves it is the paired one by
signing a fresh challenge with its own P-256 key, made inside its secure
hardware, so the panel's sign-in can be kept on the phone without a saved
password, and each phone can be cut off alone.

- Pairing: a signed-in admin (password + code) asks for a pairing code (128
  random bits, 5 minutes, one use); the phone sends it with its name and its
  public key. At most ``MAX_DEVICES`` phones per account.
- Sign-in: the phone asks for a challenge (32 random bytes, 60 seconds, one
  use) and signs ``renar-admin-phone``, the host name, its device id and the
  challenge; a valid signature gets a panel session. The host is signed so a
  fake server can't relay the challenge to the real one.

Pairing codes and challenges live in memory (one uvicorn worker; a restart
only means scanning or asking again), bounded in number and age. A pairing code
is held with the fingerprint of the password, role and authenticator it was made
under, and dies when any of them changes: the commands that change one run in
another process, so they can't reach the codes themselves. Every
failure raises ``DeviceRefused`` with one answer whatever was wrong.
"""

import base64
import binascii
import logging
import secrets
import threading
import time
from dataclasses import dataclass

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.serialization import load_der_public_key
from sqlalchemy import delete, func, select, update
from sqlalchemy.orm import Session

from ..models import AdminAccount, AdminDevice, User, utcnow
from .admin_session import account_fingerprint, same_secret

_log = logging.getLogger(__name__)

MAX_DEVICES = 5
PAIRING_SECONDS = 5 * 60
CHALLENGE_SECONDS = 60
CHALLENGES_PER_PHONE = 5  # the newest pending ones a phone may hold; older ones are dropped
NAME_MAX = 60
_MAX_PENDING = 1000  # codes or challenges held at once, so a flood can't grow memory
_SIGNED_PREFIX = b"renar-admin-phone"


class DeviceRefused(Exception):
    """A pairing or phone sign-in that didn't pass; the reason is logged, never answered."""


class UnknownPhone(DeviceRefused):
    """No usable phone has the id: it is unknown, or its account can't sign in."""


@dataclass(frozen=True)
class _Pending:
    owner: int  # the account (pairing code) or the device (challenge)
    expires: float
    credentials: str = ""  # what a pairing code was made under (account_fingerprint)


def _drop_oldest(items: dict[str, _Pending], owner: int, keep: int) -> None:
    """Drop ``owner``'s oldest tokens (dict order is issue order) until it holds
    at most ``keep``."""
    mine = [token for token, pending in items.items() if pending.owner == owner]
    for token in mine[: max(0, len(mine) - keep)]:
        del items[token]


class _OneUseStore:
    """Random tokens mapped to an owner, each valid once until it expires."""

    def __init__(self, lifetime: float):
        self._lifetime = lifetime
        self._items: dict[str, _Pending] = {}
        self._lock = threading.Lock()

    def issue(self, owner: int, token: str, *, keep: int | None = None, credentials: str = "") -> str:
        """Hold ``token`` for ``owner``. ``keep`` caps how many tokens the owner
        holds, the newest ones: the oldest beyond it are dropped."""
        now = time.monotonic()
        with self._lock:
            live = {k: v for k, v in self._items.items() if v.expires > now}
            if keep is not None:
                _drop_oldest(live, owner, keep - 1)  # room for the new token
            if len(live) >= _MAX_PENDING:
                raise DeviceRefused("too many pending codes")
            live[token] = _Pending(owner, now + self._lifetime, credentials)
            self._items = live
        return token

    def take(self, token: str) -> _Pending:
        with self._lock:
            pending = self._items.pop(token, None)
        if pending is None or pending.expires <= time.monotonic():
            raise DeviceRefused("unknown, used or expired")
        return pending

    def clear(self) -> None:
        with self._lock:
            self._items.clear()


_pairing_codes = _OneUseStore(PAIRING_SECONDS)
_challenges = _OneUseStore(CHALLENGE_SECONDS)


def reset() -> None:
    """Tests only: forget every pending pairing code and challenge."""
    _pairing_codes.clear()
    _challenges.clear()


def _b64(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).decode().rstrip("=")


def _unb64(text: str, limit: int) -> bytes:
    if len(text) > limit:
        raise DeviceRefused("malformed field")
    try:
        return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))
    except (binascii.Error, ValueError) as exc:
        raise DeviceRefused("malformed field") from exc


def new_pairing_code(db: Session, user_id: int) -> str:
    """A pairing code for the next phone of ``user_id``, who has a role (shown once, in the QR)."""
    credentials = account_fingerprint(db.get_one(AdminAccount, user_id), db.get_one(User, user_id))
    return _pairing_codes.issue(user_id, _b64(secrets.token_bytes(16)), credentials=credentials)


def _public_key(der: bytes) -> ec.EllipticCurvePublicKey:
    try:
        key = load_der_public_key(der)
    except ValueError as exc:
        raise DeviceRefused("public key doesn't load") from exc
    if not isinstance(key, ec.EllipticCurvePublicKey) or not isinstance(key.curve, ec.SECP256R1):
        raise DeviceRefused("public key isn't P-256")
    return key


def _device_count(db: Session, user_id: int) -> int:
    return db.scalar(select(func.count()).where(AdminDevice.user_id == user_id)) or 0


def pair(db: Session, code: str, name: str, *, public_key_b64: str) -> AdminDevice:
    """Pair the phone holding ``public_key_b64`` with the account ``code`` was
    made for. The account's row is held (FOR SHARE) until then: a password change
    waits and finds the new phone to remove, or came first and ended the code. Commits."""
    pending = _pairing_codes.take(code)
    user_id = pending.owner
    der = _unb64(public_key_b64, 512)
    _public_key(der)
    name = (name or "").strip()[:NAME_MAX] or "Phone"
    account = db.get(AdminAccount, user_id, with_for_update=True)  # one pairing at a time per account
    user = db.get(User, user_id, with_for_update={"read": True}, populate_existing=True)
    if account is None or user is None or user.banned or user.deletion_requested_at is not None:
        # the role was revoked (or the account closed) after the code was made
        db.rollback()
        raise DeviceRefused(f"user id={user_id} can no longer pair a phone")
    if not same_secret(pending.credentials, account_fingerprint(account, user)):
        db.rollback()
        raise DeviceRefused(f"user id={user_id}: the password, role or authenticator changed after the code was made")
    if _device_count(db, user_id) >= MAX_DEVICES:
        db.rollback()
        raise DeviceRefused(f"user id={user_id} already has {MAX_DEVICES} phones")
    device = AdminDevice(user_id=user_id, name=name, public_key=der)
    db.add(device)
    db.commit()
    _log.warning("admin user id=%s paired a phone: %r (device id=%s)", user_id, name, device.id)
    return device


def _usable_device(db: Session, device_id: int) -> AdminDevice:
    row = db.execute(
        select(AdminDevice, User).join(User, User.id == AdminDevice.user_id).where(AdminDevice.id == device_id)
    ).first()
    if row is None:
        raise UnknownPhone(f"no device id={device_id}")
    device, user = row
    if user.banned or user.deletion_requested_at is not None:
        raise UnknownPhone(f"device id={device_id}: its account can't sign in")
    return device


def _new_token() -> str:
    return _b64(secrets.token_bytes(32))


def new_challenge(db: Session, device_id: int) -> str:
    """A challenge for ``device_id``. A phone holds its newest
    ``CHALLENGES_PER_PHONE``, so asking again doesn't cancel the one it is
    using. Raises UnknownPhone for an id with no usable phone."""
    _usable_device(db, device_id)
    return _challenges.issue(device_id, _new_token(), keep=CHALLENGES_PER_PHONE)


def decoy_challenge() -> str:
    """A random challenge for an id with no usable phone. It is never held, so
    it can never verify; the route answers it like a real one, so ids can't be
    told apart."""
    return _new_token()


def signed_message(host: str, device_id: int, challenge: str) -> bytes:
    """What the phone signs: the prefix, the host it talks to, its id and the challenge."""
    return b"\0".join((_SIGNED_PREFIX, host.encode(), str(device_id).encode(), challenge.encode()))


@dataclass(frozen=True)
class SignedChallenge:
    """A phone's answer: its device id, the challenge it was given, and its
    signature of it (base64url)."""

    device_id: int
    challenge: str
    signature_b64: str


def check_signature(db: Session, host: str, answer: SignedChallenge) -> AdminDevice:
    """The device whose key signed this one-use challenge for ``host``. Commits
    its last use."""
    device_id, challenge, signature_b64 = answer.device_id, answer.challenge, answer.signature_b64
    owner = _challenges.take(challenge).owner
    if owner != device_id:
        raise DeviceRefused(f"challenge was for device id={owner}, not {device_id}")
    device = _usable_device(db, device_id)
    try:
        _public_key(device.public_key).verify(
            _unb64(signature_b64, 256), signed_message(host, device_id, challenge), ec.ECDSA(hashes.SHA256())
        )
    except InvalidSignature as exc:
        raise DeviceRefused(f"device id={device_id}: wrong signature") from exc
    device.last_used_at = utcnow()
    db.commit()
    _log.warning("admin user id=%s signed in with phone %r (device id=%s)", device.user_id, device.name, device.id)
    return device


def remove(db: Session, user_id: int, device_id: int) -> bool:
    """Remove one of ``user_id``'s phones (no commit)."""
    stmt = delete(AdminDevice).where(AdminDevice.id == device_id, AdminDevice.user_id == user_id)
    return db.execute(stmt).rowcount == 1


def acknowledge(db: Session, user_id: int, device_id: int) -> bool:
    """Mark one of ``user_id``'s phones as paired by its admin (no commit): the
    dashboard stops naming it as a new phone. False when it isn't theirs."""
    stmt = (
        update(AdminDevice)
        .where(AdminDevice.id == device_id, AdminDevice.user_id == user_id, AdminDevice.acknowledged_at.is_(None))
        .values(acknowledged_at=utcnow())
    )
    return db.execute(stmt).rowcount == 1


def forget_all(db: Session, user_id: int) -> int:
    """Remove every phone of ``user_id`` (no commit) and say how many: after a ban, a new
    password or a lost phone. The caller's own change to the account is written first, so it
    waits for a pairing in progress (see ``pair``) and the phone that one adds goes too."""
    db.flush()
    return db.execute(delete(AdminDevice).where(AdminDevice.user_id == user_id)).rowcount


def devices_of(db: Session, user_id: int) -> list[AdminDevice]:
    return list(db.scalars(select(AdminDevice).where(AdminDevice.user_id == user_id).order_by(AdminDevice.id)))
