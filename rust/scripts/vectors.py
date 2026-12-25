#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 14:35:57.178035
Revised: 2026/12/26 00:24:18.620100

Writes contract/vectors: values made by the Python server's code, which the Rust crates' tests must accept and
make again. ``uv run python rust/scripts/vectors.py``.
"""

import datetime as clock
import json
import os
import sys
import tempfile
from pathlib import Path

import address_vectors
import bcrypt
import blake3
import field_vectors
import jwt
import release_vectors
import settings_vectors
import title_vectors
from throwaway import RUST, SIGNING_VALUE, python_env

VECTORS = RUST / "contract/vectors"
_NOW = 1_790_000_000.654321
_BLOCK = 4096


class _Clock(clock.datetime):
    """The time PyJWT reads."""

    @classmethod
    def now(cls, tz: clock.tzinfo | None = None) -> clock.datetime:
        return clock.datetime.fromtimestamp(_NOW, tz)


def _write(name: str, value: object) -> None:
    text = json.dumps(value, ensure_ascii=False, indent=1) + "\n"
    (VECTORS / f"{name}.json").write_text(text, encoding="utf-8", newline="\n")
    print(f"wrote {name}")


def _made_access_token() -> dict:
    """create_access_token at _NOW: the Rust server must make the same bytes."""
    from renar_backend.users import auth

    auth.datetime = _Clock
    return {
        "user": 42,
        "minutes": auth.settings.access_token_expire_minutes,
        "parts": auth.create_access_token(42).split("."),
    }


def _sign(claims: dict, **how: object) -> str:
    return jwt.encode(claims, how.pop("key", SIGNING_VALUE), **{"algorithm": "HS256", **how})


def _token_texts() -> dict[str, str]:
    second = int(_NOW)
    good = {"sub": "42", "exp": second + 100, "iat": second, "iat_ts": _NOW}
    texts = {
        "good": _sign(good),
        "no iat_ts": _sign({"sub": "42", "exp": second + 100}),
        "without an end": _sign({"sub": "42"}),
        "ends this second": _sign({**good, "exp": second}),
        "ends the next second": _sign({**good, "exp": second + 1}),
        "ended": _sign({**good, "exp": second - 1}),
        "an end that is text": _sign({**good, "exp": "soon"}),
        "made later": _sign({**good, "iat": second + 1}),
        "not yet": _sign({**good, "nbf": second + 1}),
        "for the panel": _sign({**good, "aud": "renar-admin"}),
        "a challenge": _sign({**good, "aud": "renar-login-challenge", "jti": "a", "stage": "code", "fp": "b"}),
        "a challenge in a list": _sign({**good, "aud": ["x", "renar-login-challenge"], "jti": "a"}),
        "an empty audience": _sign({**good, "aud": ""}),
        "a number for sub": jwt.api_jws.encode(json.dumps({**good, "sub": 42}).encode(), SIGNING_VALUE, "HS256"),
        "a number for jti": jwt.api_jws.encode(json.dumps({**good, "jti": 1}).encode(), SIGNING_VALUE, "HS256"),
        "sub that isn't a number": _sign({**good, "sub": "me"}),
        "no sub": _sign({"exp": second + 100}),
        "another key": _sign(good, key="another-made-up-signing-value-for-tests"),
        "another algorithm": _sign(good, algorithm="HS512"),
        "unsigned": _sign(good, key="", algorithm="none"),
        "not claims": jwt.api_jws.encode(b"[1]", SIGNING_VALUE, "HS256"),
        "empty": "",
        "two parts": "a.b",
    }
    head, body, signature = texts["good"].split(".")
    changed = "A" if signature[5] != "A" else "B"
    return texts | {
        "another signature": f"{head}.{body}.{signature[:5]}{changed}{signature[6:]}",
        "four parts": f"{head}.{body}.{signature}.x",
        "padded": f"{texts['good']}=",
    }


def _read(token: str, audience: str | None) -> dict | None:
    required = {"require": ["exp", "sub", "aud", "jti"]} if audience else {}
    try:
        return jwt.decode(token, SIGNING_VALUE, algorithms=["HS256"], audience=audience, options=required)
    except jwt.PyJWTError:
        return None


def _accepted_user(token: str) -> int | None:
    from renar_backend.users import auth

    return auth.user_id_from_token(token)


def _tokens() -> dict:
    """Each token in the parts its dots make, so nothing in the file looks like someone's sign-in."""
    access, texts = _made_access_token(), _token_texts()
    jwt.api_jwt.datetime = _Clock  # only now: making a token compares its times with the real class
    cases = [
        {
            "name": name,
            "parts": token.split("."),
            "user": _accepted_user(token),
            "challenge": _read(token, "renar-login-challenge") is not None,
        }
        for name, token in texts.items()
    ]
    return {"key": SIGNING_VALUE, "now": _NOW, "access": access, "cases": cases}


def _panel_sessions() -> dict:
    """Sessions of the admin panel, by the code that signs its cookie."""
    from renar_backend.users import admin_session

    account = {"role": "admin", "version": 3, "password_hash": "a made-up hash"}
    cred = admin_session._fingerprint(account["role"], str(account["version"]), account["password_hash"], SIGNING_VALUE)
    stages = [("full", None), ("full", 7), ("code", None), ("enrol", None)]
    cases = []
    for stage, device in stages:
        claims = {"sub": "acct:42", "cred": cred, "stage": stage} | ({} if device is None else {"dev": device})
        cases.append({"stage": stage, "device": device, "parts": admin_session._encode(claims, _NOW).split(".")})
    return {"key": SIGNING_VALUE, "now": int(_NOW), "account": account, "cases": cases}


def _passwords() -> list[dict]:
    from renar_backend.users.auth import hash_password, verify_password

    words = ["correct horse 1", "contrasinal ñ €", "x" * 72, "", "a\0b"]
    hashes = {word: hash_password(word) for word in words}
    tried = [(word, made) for word, made in hashes.items()]
    tried += [("wrong", hashes[words[0]]), ("x" * 73, hashes["x" * 72]), ("a", hashes["a\0b"])]
    tried += [(words[0], bad) for bad in ("", "not a hash", hashes[words[0]][:-1], hashes[words[0]] + "x")]
    old = bcrypt.hashpw(words[0].encode(), bcrypt.gensalt(4, prefix=b"2a")).decode()
    tried += [(words[0], old), (words[0], old.replace("$2a$", "$2y$")), (words[0], old.replace("$2a$", "$2x$"))]
    return [{"typed": word, "hash": made, "fits": verify_password(word, made)} for word, made in tried]


def _digests(make: object) -> list[str]:
    """One digest per block of code points, of what ``make`` gives for each."""
    points = [point for point in range(sys.maxunicode + 1) if not 0xD800 <= point <= 0xDFFF]
    blocks = [points[start : start + _BLOCK] for start in range(0, len(points), _BLOCK)]
    return [blake3.blake3("\n".join(make(chr(point)) for point in block).encode()).hexdigest()[:16] for block in blocks]


def _names() -> dict:
    from renar_backend.users.credentials import normalize_email
    from renar_backend.users.username_key import username_key

    names = [
        "Alice", " alice ", "аlice", "ALICE", "Straße", "ﬁn", "0scar", "rn", "m", "İstanbul", "ΣΊΣΥΦΟΣ", "a\u200bb",
        "한글", "日本", "e\u0301", "é", "", "\u200b", "l1I|", "ǆ", "\x1fname\x1c", "ⅷ",
    ]  # fmt: skip
    emails = [" A@Example.COM\t", "ΣΑΣ@example.com", "\x1cİ@example.com\x85", "a b@example.com"]
    emails += ["ΑΣ.Σ@example.com", "ΑΣ", "Σ", "ΑΣ\u0301 Β", "Α\u0301Σ-Σ", "ΑΣΑ", "\u2003a\u3000", "\u200bA"]
    return {
        "keys": {name: username_key(name) for name in names},
        "key_digests": _digests(username_key),
        "key_digests_between_letters": _digests(lambda char: username_key(f"a{char}b")),
        "emails": {email: normalize_email(email) for email in emails},
        "addresses": address_vectors.addresses(),
        "problems": address_vectors.names(),
        "email_digests": _digests(lambda char: normalize_email(f"A{char}")),
        "block": _BLOCK,
    }


def _secrets() -> dict:
    """Fingerprints, a sealed authenticator secret and its codes, a recovery code's hash."""
    import contract_seed
    import pyotp

    from renar_backend.users import admin_crypto, admin_session, authenticator, recovery_codes

    totp = pyotp.TOTP(contract_seed.AUTHENTICATOR)
    step = int(_NOW // 30)
    tried = [totp.at((step + shift) * 30) for shift in range(-2, 3)]
    tried += [f" {tried[2][:3]} {tried[2][3:]}", tried[2][:5], tried[2] + "0", "abcdef", "١٢٣٤٥٦", ""]
    codes = ["abcd-efgh-jkmn", "ABCD EFGH JKMN", "abcdefghjkm", "123456789012", "abcd-efgh-jkmñ"]
    return {
        "fingerprint_parts": ["a hash", "3", SIGNING_VALUE],
        "fingerprint": admin_session._fingerprint("a hash", "3", SIGNING_VALUE),
        "sealing_key": contract_seed.SEALING_KEY.hex(),
        "sealed_for": 9,
        "sealed": admin_crypto.encrypt(contract_seed.SEALING_KEY, 9, contract_seed.AUTHENTICATOR).hex(),
        "authenticator": contract_seed.AUTHENTICATOR,
        "now": _NOW,
        "codes": [[code, authenticator.matching_step(contract_seed.AUTHENTICATOR, code, _NOW)] for code in tried],
        "recovery": [
            [code, recovery_codes.looks_like_recovery_code(code), recovery_codes._hash(code)] for code in codes
        ],
    }


def main() -> None:
    VECTORS.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        # The modules read their settings when they are imported; no database is reached.
        os.environ.update(python_env("postgresql+psycopg://nobody@127.0.0.1:1/none", Path(folder)))
        _write("tokens", _tokens())
        _write("panel_sessions", _panel_sessions())
        _write("passwords", _passwords())
        _write("names", _names())
        _write("secrets", _secrets())
        _write("settings", settings_vectors.cases())
        _write("fields", field_vectors.cases())
        _write("titles", title_vectors.cases())
        _write("release", release_vectors.signature())


if __name__ == "__main__":
    main()
