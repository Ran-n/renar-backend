#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 03:53:25.234387
Revised: 2026/12/23 12:38:11.742407

Authenticator schemas: the app's second sign-in step and the set-up and
management routes (routers/auth_authenticator.py).
"""

from pydantic import BaseModel, Field

# "123 456" or a recovery code "abcd-efgh-jkmn" with room for stray spaces.
AUTHENTICATOR_CODE_MAX = 32
# A challenge is a short JWT; anything much longer isn't one.
_CHALLENGE_MAX = 2048
# As long as a password may be (schemas/auth.py).
_PASSWORD_MAX = 128


class LoginCodeRequest(BaseModel):
    """POST /auth/login/code: the challenge /auth/login answered with, and an
    authenticator code or one recovery code."""

    challenge: str = Field(max_length=_CHALLENGE_MAX)
    code: str = Field(max_length=AUTHENTICATOR_CODE_MAX)


class SetUpBegin(BaseModel):
    """POST /auth/authenticator/begin: the account's password, needed with an
    access token and ignored with a sign-in's challenge (which already took it)."""

    current_password: str = Field(default="", max_length=_PASSWORD_MAX)


class AuthenticatorCode(BaseModel):
    """A current authenticator code confirming a change."""

    code: str = Field(max_length=AUTHENTICATOR_CODE_MAX)


class AuthenticatorSecret(BaseModel):
    """A new secret being set up: shown once, as text and as a QR code of the link."""

    secret: str
    otpauth_uri: str


class AuthenticatorConfirmed(BaseModel):
    """The set-up's end: the ten recovery codes, shown once, and the token
    when it finished a sign-in (called with a challenge)."""

    recovery_codes: list[str]
    access_token: str | None = None
    token_type: str | None = None


class AuthenticatorStatus(BaseModel):
    """GET /auth/authenticator. ``required``: the account has a role, so it
    can't turn the authenticator off."""

    enabled: bool
    required: bool
    recovery_codes_left: int


class RecoveryCodes(BaseModel):
    recovery_codes: list[str]
