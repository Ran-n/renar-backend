#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 15:36:24.784311
Revised: 2026/12/28 06:30:08.722511

What the Python server says of a field, for fields of every shape its bodies have: contract/vectors/fields.json,
which the rules of ``crates/api/shared`` must say word for word.
"""

import datetime as clock
import enum
from typing import Literal

from fastapi.encoders import jsonable_encoder
from pydantic import BaseModel, EmailStr, Field, TypeAdapter, ValidationError


class _Kind(enum.Enum):
    film = "film"
    series = "series"
    book = "book"


_NUMBERS = [True, 1.0, 1.5, "5", " 5 ", "5.0", "5.5", "x", "", None, [], 2**62, "1_000", "+5", "-0", 0, 9]
# Texts that are read as floats and are no number to count with.
_ENDLESS = ["nan", "-nan", "inf", "-inf", "1e999"]
_DAYS = [
    "2020-01-02", "2020-13-02", "x", "", 5, "2020-01-02T00:00:00", "2020-01-02T01:00:00", 1577923200, None, "2020-1-2",
    "0000-01-01", "2020-02-30", "2020-01-02x", " 2020-01-02", True, [],
]  # fmt: skip
_MOMENTS = [
    *_DAYS, "2020-01-02T03:04", "2020-01-02 03:04:05.1234567Z", "2020-01-02T03:04:05+02:00", "2020-01-02T25:00:00",
    "2020-01-02T03:60", "2020-01-02T03:04:61", "2020-01-02T03:04:05+25:00", "2020-01-02T03:04:05-00:00",
    1577923200000, "1577923200.5", "2020-01-02T03", "2020-01-02t03:04:05z", "2020-01-02T03:04:05,5",
]  # fmt: skip


def _shapes() -> dict[str, tuple[object, object, list]]:
    """Name -> the type, what ``Field`` adds, and what is given."""
    from renar_backend.schemas.common import SafeStr, TrimmedStr, Username

    short, name = Field(min_length=2, max_length=3), Field(min_length=3, max_length=50)
    texts = ["a", "ab", "abcd", 5, None, "", "a\0", "\0", "ééé"]
    spaced = [" a ", " abcd ", " ab ", " a\0 ", "\0", "\u2003ab\u3000"]
    names = [" ab ", "a@", "a@b", "x" * 51, "@" * 51, "a\0bc", "abc", "a\u200bbc"]
    return {
        "text": (str, short, texts),
        "text or null": (str | None, short, texts),
        "storable": (SafeStr, short, texts),
        "storable or null": (SafeStr | None, short, texts),
        "trimmed": (TrimmedStr, short, spaced),
        "trimmed or null": (TrimmedStr | None, short, spaced),
        "one character": (TrimmedStr | None, Field(max_length=1), ["ab"]),
        "name": (Username, name, names),
        "name or null": (Username | None, name, names),
        "code": (str, Field(pattern=r"^[a-z]{2,10}$", max_length=10), ["en", "E", "a" * 11, "en\n"]),
        "whole": (int, Field(), _NUMBERS),
        "whole 1 to 5": (int, Field(ge=1, le=5), _NUMBERS),
        "number 0.5 to 10": (float, Field(ge=0.5, le=10), [0.3, 11, "0.7", "x", True, None, [], 3, *_ENDLESS]),
        "steps of 0.5": (float, Field(ge=0.5, le=10, multiple_of=0.5), [0.7, 1.5, 3, *_ENDLESS]),
        "flag": (bool, Field(), [1, 0, 2, 1.0, "yes", "maybe", "", None, [], "TRUE", " true", "off", "t"]),
        "kind": (_Kind, Field(), ["film", "x", 1, None, "Film"]),
        "side": (Literal["a", "b"], Field(), ["a", "x", 1, None]),
        "day": (clock.date, Field(), _DAYS),
        "moment": (clock.datetime, Field(), _MOMENTS),
        "address": (EmailStr, Field(), ["x", 5, None, "a@example.org", "a@b"]),
        "wholes": (list[int], Field(min_length=1, max_length=2), [[], [1, 2, 3], ["x", 2], 5, None, {}, [1, "x", 3]]),
        "storables": (list[SafeStr], Field(max_length=1), [["\0", "a"], ["\0"], ["a"]]),
    }


def _said(reader: TypeAdapter, given: object) -> list:
    try:
        reader.validate_python({"field": given}, from_attributes=True)
    except ValidationError as refused:
        told = [{**error, "loc": error["loc"][1:]} for error in refused.errors(include_url=False)]
        return jsonable_encoder(told, custom_encoder={ValueError: lambda _: {}})
    return []


def cases() -> dict[str, list]:
    """Name of a shape -> each value given and the problems told of it, none when it is taken."""
    made = {}
    for name, (kind, limits, given) in _shapes().items():
        # Assigned, not in Annotated: pydantic puts the limits elsewhere then, and the bodies are written so.
        body = type("Body", (BaseModel,), {"__annotations__": {"field": kind}, "field": limits})
        reader = TypeAdapter(body)
        made[name] = [[value, _said(reader, value)] for value in given]
    return made
