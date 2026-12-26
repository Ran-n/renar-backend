#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:51:46.203523
Revised: 2026/12/26 00:42:09.453859

Shared helpers for the paired-phone tests: a phone's key pair, the pairing
round trip and the phone's sign-in.
"""

import base64
from typing import NamedTuple

import pyotp
import pytest
from _admin_account_helpers import enrol
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

from renar_backend.users import admin_devices

HOST = "testserver"  # what TestClient sends as Host


def b64(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).decode().rstrip("=")


class Phone:
    """A phone's key pair, kept in its secure hardware on the real thing."""

    def __init__(self, curve: ec.EllipticCurve | None = None):
        self.key = ec.generate_private_key(curve or ec.SECP256R1())
        self.device_id: int | None = None

    def public_key(self) -> str:
        der = self.key.public_key().public_bytes(
            serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo
        )
        return b64(der)

    def sign(self, challenge: str, host: str = HOST, device_id: int | None = None) -> str:
        message = admin_devices.signed_message(host, device_id or self.device_id, challenge)
        return b64(self.key.sign(message, ec.ECDSA(hashes.SHA256())))


@pytest.fixture
def enrolled(client, ada, clock):
    """ada, signed in with password + code; returns her authenticator."""
    totp, _codes = enrol(client, clock)
    return totp


@pytest.fixture
def issued(monkeypatch):
    """The pairing codes the panel put in its QR codes, newest last."""
    codes: list[str] = []
    original = admin_devices.new_pairing_code

    def spy(db, user_id: int) -> str:
        codes.append(original(db, user_id))
        return codes[-1]

    monkeypatch.setattr(admin_devices, "new_pairing_code", spy)
    return codes


def pair_code(client, totp, clock, *, issued) -> str:
    clock.tick()
    r = client.post("/admin/devices/pair-code", data={"code": totp.at(clock.now)})
    assert r.status_code == 200 and "<svg" in r.text
    return issued[-1]


def pair(client, phone: Phone, code: str, *, name: str = "Pixel"):
    return client.post("/admin/devices/pair", json={"code": code, "name": name, "public_key": phone.public_key()})


class Pairing(NamedTuple):
    """What pairing a phone needs: ada's authenticator, the clock and the issued-codes spy."""

    totp: pyotp.TOTP
    clock: object
    issued: list[str]


@pytest.fixture
def pairing(enrolled, clock, issued) -> Pairing:
    return Pairing(enrolled, clock, issued)


def paired(client, setup: Pairing, *, name: str = "Pixel") -> Phone:
    phone = Phone()
    r = pair(client, phone, pair_code(client, setup.totp, setup.clock, issued=setup.issued), name=name)
    assert r.status_code == 200
    phone.device_id = r.json()["device_id"]
    return phone


def phone_sign_in(client, phone: Phone, **sign):
    client.cookies.clear()
    r = client.post("/admin/devices/challenge", json={"device_id": phone.device_id})
    if r.status_code != 200:
        return r
    challenge = r.json()["challenge"]
    body = {"device_id": phone.device_id, "challenge": challenge, "signature": phone.sign(challenge, **sign)}
    return client.post("/admin/devices/session", json=body)


def refused(r) -> bool:
    return r.status_code == 401 and r.json() == {"detail": "Refused"}
