#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 14:35:56.664442
Revised: 2026/12/25 14:48:09.610514

What contract.py asks today's server, group by group: each starts from contract/seed.sql on a server of its own.

A step is a request (``ask``), a statement run on the database (``{"sql": …}``), a question to it whose answer is one
text per line (``{"query": …}``), a wait in seconds, or one for a new authenticator code (``new_code``). ``{name}`` in
a request stands for a value an earlier answer gave (``keep``); ``{code}`` for the authenticator code of the seed's
secret at that moment. ``retry_within`` is how far a Retry-After may be off, for a ban the seed itself made.
"""

import itertools
import json

PASSWORD = "correct horse 1"
_FORM = "application/x-www-form-urlencoded"
_client = itertools.count(1)


def ask(call: str, *, headers: dict | None = None, body: str | None = None, **more) -> dict:
    """One request; ``call`` is its method and path."""
    method, _, path = call.partition(" ")
    return {"method": method, "path": path, "headers": headers or {}, "body": body, **more}


def from_client(address: str, **headers: str) -> dict:
    return {"X-Forwarded-For": address, **headers}


def _own_client(**headers: str) -> dict:
    """An address no other step uses, so no budget is shared."""
    return from_client(f"198.51.100.{next(_client)}", **headers)


def form(body: str, address: str | None = None, **more) -> dict:
    """A sign-in form as the app sends it."""
    headers = from_client(address) if address else _own_client()
    return ask("POST /auth/login", headers={**headers, "Content-Type": _FORM}, body=body, **more)


def sign_in(name: str, password: str = "correct+horse+1", **more) -> dict:
    return form(f"username={name}&password={password}", **more)


def me(authorization: str | None) -> dict:
    return ask("GET /auth/me", headers={} if authorization is None else {"Authorization": authorization})


def code_step(body: object, **more) -> dict:
    text = body if isinstance(body, str) else json.dumps(body, ensure_ascii=False)
    return ask("POST /auth/login/code", headers=_own_client(**{"Content-Type": "application/json"}), body=text, **more)


_ALLOWED = "http://localhost:8550"
_FOREIGN = "https://elsewhere.example.com"

SERVICE = [
    *(ask(f"GET {path}") for path in ("/", "/health", "/favicon.ico", "/breren-logo.svg", "/robots.txt", "/nope")),
    *(ask(f"{method} /health") for method in ("HEAD", "POST", "OPTIONS", "DELETE")),
    *(ask(f"GET {path}") for path in ("/health/", "/health/?a=b%20c", "/healt%68", "/health%2F", "//health", "/docs")),
    *(ask(f"GET {path}") for path in ("/openapi.json", "/nope/", "/?x=1", "/auth/me/", "/auth", "/auth/login")),
    *(ask(f"GET {path}") for path in ("/%3Fx", "/health%23x", "/admin%3Fx", "/auth/me%3Fx/")),
    ask("PUT /auth/me"),
    ask("PUT /"),
    ask("GET /health", headers=from_client("203.0.113.1")),
    ask("GET /robots.txt", headers=from_client("203.0.113.1")),
    ask("HEAD /robots.txt", headers=from_client("203.0.113.1")),
    ask("POST /auth/login", headers={"Content-Length": "20971521", "Content-Type": _FORM}),
    ask("GET /health", headers={"Content-Length": "20971521"}),
]


def _preflight(origin: str, method: str, **more: str) -> dict:
    return ask("OPTIONS /auth/me", headers={"Origin": origin, "Access-Control-Request-Method": method, **more})


ORIGINS = [
    ask("GET /health", headers={"Origin": _ALLOWED}),
    ask("GET /health", headers={"Origin": _FOREIGN}),
    ask("GET /health", headers={"Origin": _ALLOWED, "Cookie": "a=b"}),
    ask("GET /nope", headers={"Origin": _ALLOWED}),
    _preflight(_ALLOWED, "GET"),
    _preflight(_ALLOWED, "DELETE", **{"Access-Control-Request-Headers": "authorization, X-UTC-Offset"}),
    _preflight(_FOREIGN, "GET"),
    _preflight(_ALLOWED, "HEAD"),
    _preflight(_ALLOWED, "GET", **{"Access-Control-Request-Headers": "x-other"}),
    _preflight(_FOREIGN, "TRACE", **{"Access-Control-Request-Headers": "x-other"}),
    _preflight(_ALLOWED, "GET", **{"Access-Control-Request-Private-Network": "true"}),
    ask("OPTIONS /health", headers={"Origin": _ALLOWED}),
    *(ask("POST /health", headers={"Origin": origin}) for origin in (_ALLOWED, _FOREIGN, "null", "http://renar.test")),
    ask("POST /health", headers={"Origin": "https://renar.test"}),
    ask("POST /health", headers={"Origin": "https://renar.test", "X-Forwarded-Proto": "https"}),
    ask("GET /health/", headers={"X-Forwarded-Proto": "https"}),
    ask("POST /admin/x", headers={"Origin": _ALLOWED}),
]

_BOUNDARY = "multipart/form-data; boundary=xyz"


def _multipart(*parts: tuple[str, str], content_type: str = _BOUNDARY) -> dict:
    body = "".join(f"--xyz\r\nContent-Disposition: form-data; {name}\r\n\r\n{value}\r\n" for name, value in parts)
    headers = {**_own_client(), "Content-Type": content_type}
    return ask("POST /auth/login", headers=headers, body=f"{body}--xyz--\r\n")


_LOGINS = (
    "SELECT u.username || ' ' || count(*) FROM login_events e JOIN users u ON u.id = e.user_id"
    " GROUP BY u.username ORDER BY u.username"
)

SIGN_IN = [
    sign_in("seed_plain"),
    sign_in("seed_long"),
    sign_in("++SEED_Plain%40Example.COM+%09"),
    sign_in("+Seed_Pl%D0%B0in+"),
    sign_in("seed_plain", "wrong"),
    sign_in("nobody_here"),
    sign_in("seed%00plain"),
    sign_in("seed_plain", "correct%00horse"),
    sign_in("seed_plain", "x" * 100),
    sign_in("seed_broken"),
    *(sign_in(name) for name in ("seed_banned", "seed_fresh", "seed_late", "seed_leaving", "seed_code", "seed_role")),
    sign_in("seed_banned", "wrong"),
    {"query": "SELECT coalesce(deletion_requested_at::text, 'kept') FROM users WHERE username = 'seed_leaving'"},
    {"query": _LOGINS},
    *(form(body) for body in ("", "username=seed_plain", "password=x", "username=&password=", "username&password")),
    form("grant_type=password&username=seed_plain&password=correct+horse+1&scope=a+b&client_id=c&client_secret=d"),
    form("grant_type=other&username=seed_plain&password=x"),
    form("grant_type=other"),
    form("grant_type=&username=seed_plain&password=correct+horse+1"),
    form("username=seed_plain;password=correct+horse+1"),
    form("username=nobody&username=seed_plain&password=x&password=correct+horse+1"),
    form("username=seed_plain&password=%zz%4"),
    form("username=seed_pl%FFain&password=x"),
    form("username=sëed&password=x", encoding="latin-1"),
    ask("POST /auth/login", headers=_own_client()),
    ask("POST /auth/login", headers=_own_client(), body="username=seed_plain&password=x"),
    ask("POST /auth/login", headers=_own_client(**{"Content-Type": "application/json"}), body='{"username": "a"}'),
    ask("POST /auth/login?username=seed_plain&password=x", headers=_own_client()),
    _multipart(('name="username"', "seed_plain"), ('name="password"', PASSWORD)),
    _multipart(('name="username"', "")),
    _multipart(('name="username"', "a"), content_type="multipart/form-data"),
]

_SEED_LEAVES = "UPDATE users SET deletion_requested_at = now() - interval '3 days 1 hour' WHERE username = 'seed_plain'"

SESSION = [
    *(me(value) for value in (None, "", "Basic YTpi", "Bearer", "Bearer ", "Bearer not.a.token", "Bearer x", "x")),
    *(sign_in(name, keep={name: "access_token"}) for name in ("seed_plain", "seed_full", "seed_fresh", "seed_gone")),
    sign_in("seed_code", keep={"challenge": "challenge"}),
    {"sql": "UPDATE users SET last_active_at = now() - interval '1 hour' WHERE id IN (1, 2)"},
    me("Bearer {seed_plain}"),
    me("bearer   {seed_full}  "),
    me("Bearer {seed_fresh}"),
    me("Bearer {seed_plain}x"),
    me("Bearer {challenge}"),
    me("{seed_plain}"),
    {"query": "SELECT username || ' ' || (last_active_at > now() - interval '1 minute') FROM users ORDER BY 1"},
    {"sql": _SEED_LEAVES},
    me("Bearer {seed_plain}"),
    {"sql": "UPDATE users SET banned = true WHERE username = 'seed_plain'"},
    me("Bearer {seed_plain}"),
    {"sql": "UPDATE users SET password_changed_at = now() WHERE username = 'seed_full'"},
    me("Bearer {seed_full}"),
    sign_in("seed_full", keep={"again": "access_token"}),
    me("Bearer {again}"),
    {"sql": "DELETE FROM login_events; DELETE FROM users WHERE username = 'seed_gone'"},
    me("Bearer {seed_gone}"),
]

_BROKEN_JSON = (
    "{", "}", "[1,]", '{"a":1,}', '{"a" 1}', "{'a':1}", '{"a":1 "b":2}', '{"a":1} x', '"abc', '"a\\qb"', '"a\nb"',
    "nul", "01", "-", "1.", '{"a":', "[1 2]", '"\\u12G4"', " ", "é", "{,}", "[", '{"a":1,', '{"a"', "\ufeff{}",
)  # fmt: skip
_NEW_CHALLENGE = sign_in("seed_code", keep={"challenge": "challenge"})
_FORGET_STEP = {"sql": "UPDATE user_authenticators SET last_step = NULL"}

CODE_STEP = [
    *(code_step(text) for text in _BROKEN_JSON),
    *(code_step(body) for body in ({}, [], [1], "null", "3", "true", '"text"', "1.50", {"challenge": "x"})),
    code_step({"challenge": 1, "code": None, "more": [1, {"a": 2.5}]}),
    code_step({"challenge": "é" * 2049, "code": "é" * 33}),
    code_step({"challenge": "é" * 2048, "code": "é" * 32}),
    code_step('{"challenge": "a", "challenge": "b", "code": ["\\u00e9", "\\ud83d\\ude00", 1e3]}'),
    ask("POST /auth/login/code", headers=_own_client()),
    ask("POST /auth/login/code", headers=_own_client(), body='{"challenge": "a"}'),
    *(
        ask("POST /auth/login/code", headers=_own_client(**{"Content-Type": kind}), body='{"challenge": "é"}')
        for kind in ("text/plain", "application/problem+json", "application/json; charset=latin-1", "json")
    ),
    code_step('{"challenge": "é"}', encoding="latin-1"),
    code_step({"challenge": "not.a.token", "code": "123456"}),
    sign_in("seed_plain", keep={"plain": "access_token"}),
    code_step({"challenge": "{plain}", "code": "123456"}),
    sign_in("seed_role", keep={"enrol": "challenge"}),
    code_step({"challenge": "{enrol}", "code": "123456"}),
    _NEW_CHALLENGE,
    {"new_code": True},
    code_step({"challenge": "{challenge}", "code": "12345"}),
    code_step({"challenge": "{challenge}", "code": "{code}"}),
    code_step({"challenge": "{challenge}", "code": "{code}"}),
    _NEW_CHALLENGE,
    code_step({"challenge": "{challenge}", "code": "{code}"}),
    _FORGET_STEP,
    code_step({"challenge": "{challenge}", "code": " {code} "}),
    _NEW_CHALLENGE,
    code_step({"challenge": "{challenge}", "code": "ABCD efgh-jkmn"}),
    _NEW_CHALLENGE,
    code_step({"challenge": "{challenge}", "code": "abcd-efgh-jkmn"}),
    {"query": "SELECT count(*)::text FROM authenticator_recovery_codes WHERE used_at IS NULL"},
    {"sql": "UPDATE users SET password_hash = replace(password_hash, '$2b$', '$2a$') WHERE username = 'seed_code'"},
    code_step({"challenge": "{challenge}", "code": "{code}"}),
    _NEW_CHALLENGE,
    {"sql": "UPDATE users SET banned = true WHERE username = 'seed_code'"},
    code_step({"challenge": "{challenge}", "code": "{code}"}),
    {"query": _LOGINS},
]


def _wrong(address: str, name: str = "seed_plain") -> dict:
    return sign_in(name, "wrong", address=address)


BUDGETS = [
    *(_wrong("203.0.113.1") for _ in range(6)),
    sign_in("SEED_PLAIN", address="203.0.113.1"),
    sign_in("seed_plain@example.com", address="203.0.113.1"),
    sign_in("seed_plain", address="203.0.113.2"),
    sign_in("seed_plain", address="203.0.113.1"),
    *(_wrong("203.0.113.3", "nobody_here") for _ in range(6)),
    *(_wrong("203.0.113.4") for _ in range(4)),
    sign_in("seed_plain", address="203.0.113.4"),
    _wrong("203.0.113.4"),
    _NEW_CHALLENGE,
    *(code_step({"challenge": "{challenge}", "code": "1"}) for _ in range(8)),
    code_step({"challenge": "{challenge}", "code": "{code}"}),
]
# The account's code budget is met first across addresses, so the code step's five come from one address.
for _step in BUDGETS[-6:]:
    _step["headers"]["X-Forwarded-For"] = "203.0.113.5"

LOW_LIMITS = """
INSERT INTO site_settings (id, auth_rate_limit_per_minute, register_per_hour_per_ip, rate_limit_per_minute,
    flood_ban_per_minute, login_backoff_threshold, login_backoff_account_threshold, login_backoff_minutes,
    probe_ban_threshold, probe_window_minutes, ban_minutes, strike_ban_threshold, trust_proxy_headers)
VALUES (1, 4, 20, 8, 12, 50, 50, 15, 3, 10, 2, 3, false);
INSERT INTO banned_ips (ip, reason, created_at) VALUES ('203.0.113.200', 'seeded', now());
INSERT INTO strikes (ip, count, reason, banned_until, last_offense_at) VALUES
    ('203.0.113.201', 1, 'seeded', now() + interval '100 seconds', now()),
    ('203.0.113.202', 1, 'seeded', now() - interval '1 minute', now()),
    ('203.0.113.203', 2, 'seeded', NULL, now() - interval '1 hour'),
    ('203.0.113.204', 2, 'seeded', NULL, now() - interval '2 days'),
    ('203.0.113.205', 1, 'an old one', NULL, now() - interval '40 days');
"""


def _repeat(times: int, call: str, address: str, **headers: str) -> list[dict]:
    return [ask(call, headers=from_client(address, **headers)) for _ in range(times)]


def _probe(times: int, address: str) -> list[dict]:
    return [ask(f"GET /probe/{n}", headers=from_client(address)) for n in range(times)]


_STRIKES = (
    "SELECT ip || ' ' || count || ' ' || reason || ' ' || "
    "coalesce(round(extract(epoch FROM banned_until - last_offense_at))::text, 'none') FROM strikes ORDER BY ip"
)
_TOKEN_PROBE = {"Authorization": "Bearer {plain}", "X-Forwarded-For": "203.0.113.15"}

GUARD = [
    *_repeat(1, "GET /health", "203.0.113.200"),
    ask("GET /health", headers=from_client("203.0.113.201"), retry_within=40),
    *_repeat(1, "GET /health", "203.0.113.202"),
    *_repeat(1, "GET /.env", "203.0.113.10"),
    *_repeat(1, "GET /health", "203.0.113.10"),
    *_repeat(1, "GET /internal/x?y=1", "203.0.113.11"),
    *_repeat(1, "GET /.env", "203.0.113.12", **{"Sec-Fetch-Site": "Cross-Site"}),
    *_repeat(1, "GET /health", "203.0.113.12"),
    *_repeat(1, "GET /.env", "127.0.0.1"),
    {"query": "SELECT ip || ' ' || reason FROM banned_ips ORDER BY ip"},
    *_probe(4, "203.0.113.13"),
    *_probe(3, "203.0.113.203"),
    *_probe(4, "203.0.113.204"),
    *_repeat(1, "GET /health", "203.0.113.203"),
    *_repeat(5, "PUT /health", "203.0.113.14"),
    sign_in("seed_plain", keep={"plain": "access_token"}),
    *(ask("GET /nope", headers=_TOKEN_PROBE) for _ in range(5)),
    *_repeat(9, "GET /", "203.0.113.16"),
    *_repeat(2, "GET /health", "203.0.113.16"),
    *_repeat(3, "GET /", "203.0.113.16"),
    *_repeat(1, "GET /", "203.0.113.16"),
    *_repeat(1, "GET /health", "203.0.113.16"),
    *(_wrong("203.0.113.17") for _ in range(5)),
    *_repeat(1, "GET /auth/me", "203.0.113.17"),
    {"query": _STRIKES},
    *_repeat(1, "GET /.env", "not an address"),
    *_repeat(1, "GET /health", "not an address"),
    *_repeat(1, "GET /.env", "203.0.113.20, 127.0.0.1"),
    *_repeat(1, "GET /health", "203.0.113.20"),
    *_repeat(1, "GET /.env", "203.0.113.21:4711"),
    *_repeat(1, "GET /health", "203.0.113.21"),
    *_repeat(1, "GET /.env%3Fx", "203.0.113.22"),
    *_repeat(1, "GET /health", "203.0.113.22"),
    *_repeat(1, "GET /robots.txt%23x", "203.0.113.23"),
    {"query": "SELECT ip FROM banned_ips ORDER BY ip"},
]

COUNTS = [
    sign_in("seed_plain", keep={"plain": "access_token"}),
    sign_in("seed_plain", "wrong"),
    *(me("Bearer {plain}") for _ in range(3)),
    me(None),
    ask("PUT /auth/me"),
    ask("HEAD /auth/me", headers={"Authorization": "Bearer {plain}"}),
    *(ask(f"GET {path}") for path in ("/", "/health", "/nope", "/auth/me/", "/breren-logo.svg", "/admin/x")),
    ask("POST /auth/login", headers={"Content-Length": "20971521"}),
    code_step({}),
    {"wait": 7},
    {
        "query": "SELECT s.method || ' ' || s.path || ' ' || coalesce(u.username, '-') || ' ' || s.count"
        " FROM endpoint_stats s LEFT JOIN users u ON u.id = s.user_id ORDER BY 1"
    },
    {"query": "SELECT u.username || ' ' || d.count FROM request_days d JOIN users u ON u.id = d.user_id"},
]

GROUPS: dict[str, tuple[str, list[dict]]] = {
    "service": ("", SERVICE),
    "origins": ("", ORIGINS),
    "sign_in": ("", SIGN_IN),
    "session": ("", SESSION),
    "code_step": ("", CODE_STEP),
    "budgets": ("", BUDGETS),
    "guard": (LOW_LIMITS, GUARD),
    "counts": ("", COUNTS),
}
