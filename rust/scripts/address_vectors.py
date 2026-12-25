#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 15:36:24.720095
Revised: 2026/12/25 15:44:34.573463

What the Python server says of e-mail addresses and new usernames, right ones and wrong ones.
"""

from pydantic import EmailStr, TypeAdapter, ValidationError

_LONG = "x" * 64
_ADDRESSES = [
    "ana@example.com", "Ana.B+tag@Example.COM", " ana@example.com ", "Ana <ana@example.com>",
    '"Ana B." <ana@example.com>', "<ana@example.com>", "Ana@B <ana@example.com>", "ana@example.com>",
    "INFO@example.com", "PostMaster@example.com", "", " ", "ana", "ana@", "@example.com", "ana@example",
    "ana@@example.com", "ana@b@example.com", ".ana@example.com", "ana.@example.com", "a..na@example.com",
    "a na@example.com", "a(na)@example.com", "ana,b@example.com", '"ana b"@example.com', '"ana"x@example.com',
    '"ana@example.com', "ana@.example.com", "ana@example.com.", "ana@example..com", "noreply@-example.com",
    "ana@example.com-", "noreply@example-.com", "ana@exam_ple.com", "ana@exam ple.com", "noreply@ab--cd.com",
    "ana@xn--bcher-kva.example", "ana@bücher.example", "ana@BÜCHER.example", "ana@日本.example", "noreply@xn--a.com",
    "ñandú@example.com", "nandu\u0301@example.com", "\u0301ana@example.com", "a\u200bna@example.com",
    "ana@exam\u200bple.com", "ana@exam\u00adple.com", "ana@example。com", "ana@exa\u2100mple.com", "ana＠example.com",
    "ana﹫example.com", "ana@[127.0.0.1]", "ana@127.0.0.1", "ana@example.c0m", "ana@example.1com", "ana@localhost",
    "noreply@some.localhost", "ana@example.test", "ana@example.invalid", "noreply@some.local", "noreply@example.arpa",
    "noreply@example.onion", "ana@latest", "noreply@my.contest", "ana\r@example.com", "ana@example.com\n",
    "ana\x00@example.com",
    "ana\t@example.com", f"{_LONG}@example.com", f"{_LONG}x@example.com", f"noreply@{_LONG[:63]}.com",
    f"noreply@{_LONG}.com",
    f"noreply@{'xy.' * 85}com", f"{'x' * 243}@example.com", f"{'x' * 242}@example.com", f"{'ñ' * 125}@example.com",
    f"{'ñ' * 200}@example.com", "x" * 2049, "ana@ex\u0301ample.com", "ana@I♥NY.com", "ana@ß.example",
    "'ana'@example.com",
    "ana<ana@example.com>", "(Ana) <ana@example.com>", "Ana <ana@example.com> x", "Ana <ana>", "Ana <>",
    "ana\\@example.com",
]  # fmt: skip
_NAMES = [
    "ana", "an@", "a\u200bna", "\u200b", "an\x07a", "аna", "ana日本", "ана", "日本ひらカナab", "日本ㄅa", "한글a",
    "한글ひ",
    "αna", "a1-_.", "\ue000ab", "an\u2028a", "a\u0378b", "①②③",
]  # fmt: skip


def _read(address: str) -> dict:
    try:
        return {"typed": address, "stored": TypeAdapter(EmailStr).validate_python(address)}
    except ValidationError as error:
        return {"typed": address, "reason": error.errors()[0]["ctx"]["reason"]}


def addresses() -> list[dict]:
    return [_read(address) for address in _ADDRESSES]


def names() -> dict[str, str | None]:
    from renar_backend.schemas.common import Username

    def problem(name: str) -> str | None:
        try:
            TypeAdapter(Username).validate_python(name)
        except ValidationError as error:
            return error.errors()[0]["msg"].removeprefix("Value error, ")
        return None

    return {name: problem(name) for name in _NAMES}
