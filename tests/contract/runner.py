#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.762273
Revised: 2026/12/25 13:56:21.762273

Runs scenarios against a server through an HTTP client, the same way for the recorder and the checker.

The recorder hands in a client that calls today's app inside the process; the checker one that calls an address.
Everything a scenario does is a request: the reset, the accounts, the test-only steps and the cases. So what was
recorded can be replayed against any server that offers the same routes.

Each case gives a `Result`: the request as the case file wrote it and the answer summed up by answers.py.

Not here: reading case files (cases.py), writing or comparing recorded files (record.py, check.py).
"""

import datetime
import logging
import re
import time
from dataclasses import dataclass, field
from http.cookies import CookieError, SimpleCookie

import answers
import cases
import fixtures
import httpx
import rules
import starting

_log = logging.getLogger(__name__)

_VARIABLE = re.compile(r"\{\{(\w+)\}\}")
# Keys of a step that drive the runner and say nothing about the request itself.
_ENGINE_KEYS = ("id", "note", "expect", "save", "volatile", "repeat", "until", "setup")
_DEFAULT_TRIES = 300
_DEFAULT_PAUSE_S = 0.2


class ScenarioStopped(Exception):
    """A step that prepares a state did not get its expected status, so the rest of the scenario means nothing."""


@dataclass
class Result:
    """One case as it went: its name, what was sent, what came back, and the status it was written to get."""

    case: str
    request: dict
    answer: dict | None
    expected: int
    problem: str | None = None

    @property
    def as_expected(self) -> bool:
        return self.answer is not None and self.answer["status"] == self.expected


@dataclass
class Session:
    """A scenario in progress: the client, the values saved so far and each account's cookies."""

    client: httpx.Client
    run: rules.Run
    values: dict[str, object] = field(default_factory=fixtures.variables)
    cookies: dict[str, dict[str, str]] = field(default_factory=dict)


def filled(value: object, values: dict[str, object]) -> object:
    """`value` with every `{{name}}` replaced. A text that is only `{{name}}` becomes the saved value itself,
    so a saved number stays a number in a JSON body."""
    if isinstance(value, dict):
        return {key: filled(inner, values) for key, inner in value.items()}
    if isinstance(value, list):
        return [filled(inner, values) for inner in value]
    if not isinstance(value, str):
        return value
    whole = _VARIABLE.fullmatch(value)
    if whole:
        return _value(whole[1], values)
    return _VARIABLE.sub(lambda found: str(_value(found[1], values)), value)


def _value(name: str, values: dict[str, object]) -> object:
    if name not in values:
        raise ScenarioStopped(f"nothing was saved as {{{{{name}}}}} before this step")
    return values[name]


def _auth_headers(session: Session, step: dict) -> dict[str, str]:
    headers: dict[str, str] = {}
    who = step.get("as")
    if "bearer" in step:
        headers["Authorization"] = f"Bearer {filled(step['bearer'], session.values)}"
    elif who and step.get("via") != "cookie":
        headers["Authorization"] = f"Bearer {_value(f'{who}_token', session.values)}"
    if who and step.get("via") == "cookie" and session.cookies.get(who):
        headers["Cookie"] = "; ".join(f"{name}={value}" for name, value in session.cookies[who].items())
    return headers


def _files(session: Session, wanted: dict) -> dict:
    """The `files` of a step as httpx takes them: a fixture by name, or bytes an earlier step saved."""
    built = {}
    for part, spec in wanted.items():
        content = fixtures.FILES[spec["fixture"]]() if "fixture" in spec else _value(spec["value"], session.values)
        built[part] = (
            spec.get("name", "upload.bin"),
            content,
            spec.get("type", "application/octet-stream"),
        )
    return built


def _send_once(session: Session, step: dict) -> httpx.Response:
    method, _, path = step["call"].partition(" ")
    headers = {
        **_auth_headers(session, step),
        **filled(step.get("headers", {}), session.values),
    }
    body: dict[str, object] = {}
    if "json" in step:
        body["json"] = filled(step["json"], session.values)
    if "form" in step:
        body["data"] = filled(step["form"], session.values)
    if "content" in step:
        body["content"] = str(filled(step["content"], session.values)).encode()
    if "files" in step:
        body["files"] = _files(session, step["files"])
    response = session.client.request(
        method, str(filled(path, session.values)), params=filled(step.get("query"), session.values),
        headers=headers, **body,
    )  # fmt: skip
    session.client.cookies.clear()  # each account's cookies are kept here, never shared through the client
    _keep_cookies(session, step, response)
    return response


def _keep_cookies(session: Session, step: dict, response: httpx.Response) -> None:
    who = step.get("as")
    if not who:
        return
    jar = session.cookies.setdefault(who, {})
    for header in response.headers.get_list("set-cookie"):
        try:
            cookie = SimpleCookie(header)
        except CookieError:
            _log.warning("a Set-Cookie header of %s could not be read", step["call"])
            continue
        for name, morsel in cookie.items():
            if morsel.value:
                jar[name] = morsel.value
            else:
                jar.pop(name, None)


def _found(body: object, path: str) -> object:
    """The value at a dotted path of a JSON body (`0.id`, `items.2.title_id`); None when it is not there."""
    for part in path.split("."):
        if isinstance(body, list) and part.isdigit() and int(part) < len(body):
            body = body[int(part)]
        elif isinstance(body, dict) and part in body:
            body = body[part]
        else:
            return None
    return body


def _done(response: httpx.Response, until: dict) -> bool:
    try:
        return _found(response.json(), until["path"]) in until["in"]
    except ValueError:
        return False


def _send(session: Session, step: dict) -> httpx.Response:
    """Send a step: once, `repeat` times (the last answer counts), or again and again `until` the answer says
    a background job is over."""
    until = step.get("until")
    if until is None:
        response = _send_once(session, step)
        for _ in range(step.get("repeat", 1) - 1):
            response = _send_once(session, step)
        return response
    for _ in range(until.get("tries", _DEFAULT_TRIES)):
        response = _send_once(session, step)
        if _done(response, until):
            return response
        time.sleep(until.get("pause_s", _DEFAULT_PAUSE_S))
    return response


def _save(session: Session, step: dict, response: httpx.Response) -> None:
    for name, source in step.get("save", {}).items():
        if source == "body":
            session.values[name] = response.content
        elif source.startswith("header:"):
            session.values[name] = response.headers.get(source.removeprefix("header:"))
        else:
            session.values[name] = _found(response.json(), source)
        if session.values[name] is None:
            raise ScenarioStopped(f"{step['call']}: nothing at {source!r} to save as {name}")


def _run_setup(session: Session, step: dict) -> None:
    response = _send(session, step)
    if response.status_code != step["expect"]:
        raise ScenarioStopped(
            f"{step['call']} answered {response.status_code}, not {step['expect']}: {response.text[:300]}"
        )
    _save(session, step, response)


def _run_case(session: Session, name: str, step: dict) -> Result:
    request = {key: value for key, value in step.items() if key not in _ENGINE_KEYS}
    response = _send(session, step)
    answer = answers.summed_up(response, session.run, step.get("volatile", {}))
    result = Result(name, request, answer, step["expect"])
    if result.as_expected:
        _save(session, step, response)
    return result


def _run_step(session: Session, name: str, step: dict) -> tuple[Result | None, str | None]:
    """Run one step. Gives its Result when it is a case, and why the scenario must stop, or None."""
    try:
        if cases.is_setup(step):
            _run_setup(session, step)
            return None, None
        result = _run_case(session, name, step)
    except (ScenarioStopped, httpx.HTTPError) as exc:
        failed = None if cases.is_setup(step) else Result(name, {}, None, step["expect"], f"not run: {exc}")
        return failed, str(exc)
    if not result.as_expected and step.get("save"):
        status = result.answer["status"]
        return result, f"{name} answered {status}, not {step['expect']}, and later steps need what it saves"
    return result, None


def run_scenario(client: httpx.Client, area: str, scenario: dict) -> list[Result]:
    """Run one scenario from an empty server. Every case gives a Result; after a step that stops the scenario,
    the cases left get one with the reason and no answer."""
    started = datetime.datetime.now(datetime.UTC)
    session = Session(client, rules.Run(started, str(client.base_url).rstrip("/")))
    session.values |= starting.variables(session.run.base)
    results: list[Result] = []
    stopped: str | None = None
    try:
        for step in starting.steps(scenario):
            _run_setup(session, step)
    except (ScenarioStopped, httpx.HTTPError) as exc:
        stopped = f"could not prepare: {exc}"
    for step in scenario["steps"]:
        name = f"{area}/{scenario['name']}/{step.get('id', '')}"
        if stopped is None:
            result, stopped = _run_step(session, name, step)
            if result is not None:
                results.append(result)
            if stopped is not None:
                _log.warning("%s/%s stopped: %s", area, scenario["name"], stopped)
        elif not cases.is_setup(step):
            results.append(Result(name, {}, None, step["expect"], f"not run: {stopped}"))
    return results
