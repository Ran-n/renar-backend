#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.701302
Revised: 2026/12/25 14:03:20.058011

The explicit rules that turn the values a server makes up (moments, tokens, secrets, stored-picture names) into
named placeholders, so two runs of the same case give the same file.

A value is replaced only when a rule names its field (or a case names its path) AND the value has the rule's
shape. A null, a missing field or a value of another shape stays as it is and so shows up as a difference: a
placeholder never hides that. There is no pattern run over a whole body.

Not here: which headers are kept and how a page or a file is summed up (answers.py).
"""

import datetime
import re
from collections.abc import Callable
from dataclasses import dataclass

# Fields holding a moment the server reads from its clock. A moment a case sent itself (a watch date in 2019)
# is far from the run and stays as written.
NOW_FIELDS = frozenset({
    "created_at",
    "updated_at",
    "watched_at",
    "last_watched_at",
    "changed_at",
    "uploaded_at",
    "earned_at",
    "deletion_requested_at",
    "last_used_at",
    "requested_at",
    "completed_at",
})
# Fields holding a moment a whole number of days after the server's clock (premium granted for 30 days).
LATER_FIELDS = frozenset({"premium_until", "expires_at"})
# Fields holding a secret or a random value, by the shape it must have.
SHAPED_FIELDS = {
    "access_token": "TOKEN",
    "challenge": "TOKEN",
    "secret": "B32",
    "otpauth_uri": "OTPAUTH",
    "session_id": "SESSION",
    "recovery_codes": "RECOVERY_CODE",
}
# Fields holding the address of a stored picture, named by the hash of bytes an image library wrote.
PICTURE_FIELDS = frozenset({
    "avatar",
    "background",
    "poster_url",
    "backdrop_url",
    "custom_poster_url",
    "custom_backdrop_url",
    "still_url",
})
SHAPES = {
    "TOKEN": re.compile(r"[\w-]+\.[\w-]+\.[\w-]+"),
    "B32": re.compile(r"[A-Z2-7]{16,64}"),
    "OTPAUTH": re.compile(r"otpauth://totp/\S+"),
    "SESSION": re.compile(r"[\w-]{16,128}"),
    "RECOVERY_CODE": re.compile(r"[a-z2-9]{4}-[a-z2-9]{4}-[a-z2-9]{4}"),
    "CODE": re.compile(r"\d{6}"),
    "INVITE": re.compile(r"[\w-]{8,64}"),
    "SECONDS": re.compile(r"\d{1,9}"),
    "VERSION": re.compile(r"\d+\.\d+\.\d+\S*"),
    "TEXT": re.compile(r"[\s\S]+"),
}
_STORED_PICTURE = re.compile(r"(?P<base>\S*/images/)[0-9a-f]{64}(?P<rest>(\?\S*)?)")
_MOMENT = re.compile(r"\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?P<fraction>\.\d+)?(?P<zone>Z|[+-]\d{2}:\d{2})?")
_DAY = re.compile(r"\d{4}-\d{2}-\d{2}")
_DAY_SECONDS = 86400
_MAX_DAYS_LATER = 3660
# A count of days no further than this from today was asked for as a count ("airs in 3 days") and stays a number.
_NEAR_DAYS = 400
# The panel's address of a page that shows a new secret once: `?shown=` and the random key of it.
_SHOWN_ONCE = re.compile(r"(?<=\?shown=)[\w-]{32}$")
_EXPORT_NAME = re.compile(r"renar-export-\d{8}-\d{6}\.7z")


@dataclass(frozen=True)
class Run:
    """What a rule needs to know about the run: when the scenario began, and the address the server was
    reached at (answers quote it back in links)."""

    started: datetime.datetime
    base: str
    slack_s: float = 120.0

    def near_now(self, moment: datetime.datetime) -> bool:
        """Whether `moment` was read from the server's clock during this scenario."""
        now = datetime.datetime.now(datetime.UTC)
        return (
            self.started - datetime.timedelta(seconds=self.slack_s)
            <= moment
            <= now + datetime.timedelta(seconds=self.slack_s)
        )


def _moment(value: str) -> tuple[datetime.datetime, str] | None:
    """A written moment and its spelling (zone style and digits of the fraction), or None for anything else."""
    found = _MOMENT.fullmatch(value)
    if found is None:
        return None
    try:
        moment = datetime.datetime.fromisoformat(value)
    except ValueError:
        return None
    zone = found["zone"] or "local"
    digits = len(found["fraction"] or ".") - 1
    if moment.tzinfo is None:
        moment = moment.replace(tzinfo=datetime.UTC)
    return moment, f"{zone},{digits}"


def now_placeholder(value: object, run: Run) -> object:
    """`<NOW zone,digits>` for a moment read during the run; the spelling stays, since a client parses it."""
    read = _moment(value) if isinstance(value, str) else None
    if read is None or not run.near_now(read[0]):
        return value
    return f"<NOW {read[1]}>"


def later_placeholder(value: object, run: Run) -> object:
    """`<NOW+30d zone,digits>` for a moment a whole number of days after the run."""
    read = _moment(value) if isinstance(value, str) else None
    if read is None:
        return value
    ahead = (read[0] - datetime.datetime.now(datetime.UTC)).total_seconds()
    days = round(ahead / _DAY_SECONDS)
    scenario_s = (datetime.datetime.now(datetime.UTC) - run.started).total_seconds()
    if not 0 <= days <= _MAX_DAYS_LATER or abs(ahead - days * _DAY_SECONDS) > run.slack_s + scenario_s:
        return value
    return f"<NOW+{days}d {read[1]}>" if days else f"<NOW {read[1]}>"


def day_placeholder(value: object, run: Run) -> object:
    """`<TODAY+3>` for a date counted from the server's UTC day (a case that asks for "in 3 days")."""
    if not isinstance(value, str) or not _DAY.fullmatch(value):
        return value
    try:
        day = datetime.date.fromisoformat(value)
    except ValueError:
        return value
    return f"<TODAY{(day - run.started.date()).days:+d}>"


def shaped_placeholder(kind: str) -> Callable[[object, Run], object]:
    """A rule replacing a text of `kind`'s shape (a list: each of its texts) by `<KIND>`."""
    shape = SHAPES[kind]

    def replace(value: object, run: Run) -> object:
        if isinstance(value, list):
            return [replace(each, run) for each in value]
        if isinstance(value, int) and not isinstance(value, bool) and kind == "SECONDS":
            return f"<{kind}>"
        return f"<{kind}>" if isinstance(value, str) and shape.fullmatch(value) else value

    return replace


def picture_placeholder(value: object, run: Run) -> object:
    """A stored picture's address with its hash replaced; a catalogue picture's address has none and stays."""
    if not isinstance(value, str):
        return value
    return _STORED_PICTURE.sub(lambda found: f"{found['base']}<PICTURE>{found['rest']}", value)


def days_placeholder(value: object, run: Run) -> object:
    """`<DAYS_TO 2001-03-04>` for a count of days between today and a fixed day far away (an episode that aired
    in 2001): the count changes every day, the day it points at does not, so that day is what gets compared."""
    if isinstance(value, bool) or not isinstance(value, int) or abs(value) <= _NEAR_DAYS:
        return value
    return f"<DAYS_TO {run.started.date() + datetime.timedelta(days=value)}>"


def export_name(value: str) -> str:
    """A download's file name with the moment the export was built replaced."""
    return _EXPORT_NAME.sub("renar-export-<NOW>.7z", value)


def redirect_target(value: str, run: Run) -> str:
    """A `Location` with the server's own address and the random key of a page shown once replaced."""
    return _SHOWN_ONCE.sub("<SHOWN_ONCE>", str(without_base(value, run)))


def epoch_placeholder(value: object, run: Run) -> object:
    """`<EPOCH_LATER>` for a number of seconds since 1970 that lies after the run began (when a ban ends)."""
    if isinstance(value, bool) or not isinstance(value, int | float) or value <= run.started.timestamp():
        return value
    return "<EPOCH_LATER>"


def rule_named(kind: str) -> Callable[[object, Run], object]:
    """The rule a case asks for by name in its `volatile` paths."""
    named = {
        "EPOCH_LATER": epoch_placeholder,
        "NOW": now_placeholder,
        "LATER": later_placeholder,
        "DAY": day_placeholder,
        "DAYS": days_placeholder,
        "PICTURE": picture_placeholder,
    }
    if kind in named:
        return named[kind]
    if kind in SHAPES:
        return shaped_placeholder(kind)
    raise ValueError(f"no rule is called {kind!r}: use one of {sorted([*named, *SHAPES])}")


def rule_for_field(field: str) -> Callable[[object, Run], object] | None:
    """The standing rule of a field name, or None: most fields are compared as they are."""
    if field in NOW_FIELDS:
        return now_placeholder
    if field in LATER_FIELDS:
        return later_placeholder
    if field in SHAPED_FIELDS:
        return shaped_placeholder(SHAPED_FIELDS[field])
    if field in PICTURE_FIELDS:
        return picture_placeholder
    if field == "days_until":
        return days_placeholder
    return None


def _matches(pattern: tuple[str, ...], path: tuple[str, ...]) -> bool:
    return len(pattern) == len(path) and all(want in ("*", have) for want, have in zip(pattern, path, strict=True))


def without_base(value: object, run: Run) -> object:
    """The server's own address at the start of a text, written `<BASE>`: a check runs against another one."""
    if isinstance(value, str) and run.base and value.startswith(run.base):
        return "<BASE>" + value[len(run.base) :]
    return value


def normalised(value: object, run: Run, volatile: dict[str, str], *, path: tuple[str, ...] = ()) -> object:
    """`value` (parsed JSON) with every rule applied. `volatile` are the case's own rules: a dotted path, where
    `*` stands for any one key or list position, and the name of the rule for the value found there."""
    for pattern, kind in volatile.items():
        if _matches(tuple(pattern.split(".")), path):
            return rule_named(kind)(value, run)
    standing = rule_for_field(path[-1]) if path and not path[-1].isdigit() else None
    if standing is None and path and path[-1].isdigit() and len(path) > 1:
        standing = shaped_placeholder(SHAPED_FIELDS[path[-2]]) if path[-2] in SHAPED_FIELDS else None
    if isinstance(value, dict):
        return {key: normalised(inner, run, volatile, path=(*path, key)) for key, inner in value.items()}
    if isinstance(value, list):
        return [normalised(inner, run, volatile, path=(*path, str(index))) for index, inner in enumerate(value)]
    if standing is not None:
        return standing(value, run)
    return without_base(value, run)
