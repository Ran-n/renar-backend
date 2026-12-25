<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 13:56:21.968407
+ Revised: 	2026/12/25 18:54:35.184045
-->

# The contract: what the server answers, written down

The server is being rewritten in Rust and must answer exactly as today's does. This folder holds that "exactly":
about a thousand requests (`cases/`), the answer today's server gives to each (`recorded/`, made by `record.py`),
and a checker that sends the same requests to any other server and lists every difference (`check.py`).

New here? Read [Record](#record) and [Check](#check). To add a request, read [Adding a case](#adding-a-case).

[Layout](#layout) · [Record](#record) · [Check](#check) · [Adding a case](#adding-a-case) ·
[Placeholders](#placeholders) · [What is not compared](#what-is-not-compared) ·
[What the other server needs](#what-the-other-server-needs) · [The clock](#the-clock)

## Layout

```
tests/contract/
├── record.py          records today's server (which it starts itself, on a throwaway schema)
├── check.py           checks a running server against the recorded files
├── serve.py           serves today's server for check.py
├── routes.py          writes coverage.md
├── cases/             the requests, one file an area
│   ├── accounts.json  catalogue.json  library.json  lists.json  social.json  comments.json
│   ├── stats.json  notifications.json  premium.json  transfers.json  moderation.json  admin.json  server.json
│   └── guarded/limits.json   the cases that need the abuse guard on
├── recorded/          the answers, one file a case (made by record.py; commit them)
├── coverage.md        every route and the cases that call it
├── uncovered.json     what no case reaches, and why (coverage.md prints it)
├── unported.json      what the Rust server can't answer yet, and why (read by unported.py)
├── env.py             starts today's server safely       ├── hooks.py     test-only routes under /_contract/
├── catalogue.py       the made-up films, series, books   ├── fixtures.py  the files and long values cases send
├── cases.py  starting.py  runner.py   read and run scenarios
└── rules.py  answers.py  store.py     placeholders, what is kept of an answer, the recorded files
```

## Record

```powershell
uv run python tests/contract/record.py                      # every area
uv run python tests/contract/record.py --area lists         # one area
uv run python tests/contract/record.py --profile guarded    # the abuse guard's cases (its own process)
```

The recorder needs the local PostgreSQL the test suite uses and nothing else: no `.env`, no key, no network.
It makes its own schema (`renar_itest_<random>`), fills it with made-up accounts and titles, and drops it at the
end. It **refuses to start** unless the database address (`RENAR_TEST_DATABASE_URL`, else the suite's `reska`
scratch database) is on this PC and named as a scratch database, because every scenario drops and rebuilds all
tables. Outside services are replaced by the test server's fakes with the invented catalogue of `catalogue.py`;
any other outgoing request is refused.

The server it records answers on a free port of 127.0.0.1, so a recording and a check see the same HTTP. The whole
main profile takes about two and a half minutes, the guarded one half a minute, and the two can run side by side.
To keep the dropped tables out of the everyday database, point `RENAR_TEST_DATABASE_URL` at a throwaway server
(docs/development.md, "Tests").

It writes `recorded/<profile>/<area>/<scenario>/<position>-<case>.json` and `coverage.md`. A case that does not
get the status written in its `expect` is still recorded, listed at the end, and makes the run exit 1: either the
case or the server is not what the other expects, and a person decides which.

Record twice and compare (`git diff recorded/`) after changing rules or cases: a file that changes between two runs
of the same server holds a value that needs a placeholder.

## Check

```powershell
uv run python tests/contract/check.py http://127.0.0.1:8000
uv run python tests/contract/check.py http://127.0.0.1:8000 --area lists
uv run python tests/contract/check.py http://127.0.0.1:8000 --profile guarded
```

It runs the same scenarios against the address and prints, case by case, each place the answer differs from the
recorded file: `response.json.items.0.title: recorded "x", got "y"`. Exit 0 when nothing differs. It empties the
server before every scenario, so it only talks to an address on this PC unless `--not-local` is given. The checker
needs only `httpx`.

While a server is being written, `--unported tests/contract/unported.json` names what it can't answer yet, each with
its reason: whole areas, which are left out, and single cases, which may differ. A listed case that answers as recorded
fails the check, so take it out in the change that ports it. When both lists are empty, delete the file, `unported.py`,
its test and the option.

`rust/scripts/contract_check.py` checks every area of both profiles against the Rust server, several at once.

To see that the checker itself is sound, point it at today's server, which must differ in nothing:

```powershell
uv run python tests/contract/serve.py --port 8000                      # and, in another window, check.py as above
uv run python tests/contract/serve.py --port 8001 --profile guarded    # for check.py --profile guarded
```

## Adding a case

A case file is one area. A **scenario** starts from an empty server, makes its accounts, then runs its steps in
order; a later step may use what an earlier one saved. Every step that is not a preparation is one **case**.

```json
{
  "name": "lists",
  "about": "One sentence saying what this scenario shows.",
  "users": ["amberfox", {"name": "copperjay", "premium": true}],
  "settings": {"invite_only": true},
  "steps": [
    {"call": "GET /catalog/search", "as": "amberfox", "query": {"q": "Winter Meridian", "type": "film"},
     "expect": 200, "save": {"film": "0.id"}, "setup": true},
    {"id": "add-film", "call": "POST /lists/{{list}}/items", "as": "amberfox",
     "json": {"media_type": "film", "title_id": "{{film}}"}, "expect": 201, "save": {"item": "id"}}
  ]
}
```

| Key | Meaning |
|---|---|
| `users` | Accounts made before the steps: signed up, confirmed and signed in. As an object: `premium`, `reviewer`, and `confirm` / `sign_in` (false to leave that out). Password: `{{pw}}`; address: `<name>@example.org`; id: `{{<name>_id}}`. |
| `settings` | Fields of the site settings row to set first (through `POST /_contract/site_settings`). |
| `id` | The case's name (lower case, digits, hyphens). A step without one must be `"setup": true`, or a call to `/_itest/…` or `/_contract/…`, which always is. |
| `call` | `METHOD /path`, with `{{name}}` for saved values. |
| `as`, `via`, `bearer` | Whose session to send: `as` sends that account's token; with `"via": "cookie"` its cookies instead (the admin panel); `bearer` sends that text as the token. None: no session. |
| `query`, `json`, `form`, `content`, `headers` | The request. `content` is a raw body (for JSON that doesn't parse). |
| `files` | Uploads: `{"file": {"name": "x.zip", "fixture": "tvtime_zip"}}` (see `fixtures.py`) or `{"value": "saved_name"}` for bytes saved with `"save": {"saved_name": "body"}`. |
| `expect` | The status the case is written to get. Not a comparison: the recorded file is. It catches a case that went down another path than its author meant. |
| `save` | Values kept for later steps: a dotted path into the JSON answer (`0.id`, `items.2.id`), `header:<name>`, or `body`. |
| `repeat` | Send it this many times; the last answer is the case (the request that crosses a limit). |
| `until` | Send it again until the answer says a background job ended: `{"path": "state", "in": ["ready", "failed"]}`. |
| `volatile` | Placeholders for this case only: `{"*.date": "DAY"}` (path, `*` for any one key or position; rule names in `rules.py`). |
| `note` | A sentence for the reader when the expected answer is surprising. |

Rules for cases: invent every name, address and title (the catalogue is in `catalogue.py`); send fixed, old dates
(`2019-03-02T21:15:00Z`), never "now"; never name an id by number when it can be saved. Then record the area,
read the new file, and run `uv run python tests/contract/routes.py --openapi <saved description>` or a full record to refresh
`coverage.md`. A misspelt key stops the run before anything is sent.

## Placeholders

A value the server makes up is replaced by a named placeholder through an explicit rule in `rules.py`: the field's
name (or the case's `volatile` path) picks the rule, and the value must have the rule's shape. Nothing is matched
across a whole body. A null, a missing field or a value of the wrong shape is **not** replaced, so it shows as a
difference.

| Placeholder | Fields | Stands for |
|---|---|---|
| `<NOW Z,6>` | `created_at`, `updated_at`, `watched_at`, `last_watched_at`, `changed_at`, `earned_at`, … | A moment read from the server's clock during the scenario. The suffix keeps how it was written (zone style, digits of the fraction), which a client parses. A moment the case sent itself stays as written. |
| `<NOW+30d Z,6>` | `premium_until`, `expires_at` | A whole number of days after the run. |
| `<DAYS_TO 2001-03-04>` | `days_until`, when further than 400 days away | A count of days to a fixed far day changes daily; the day it points at is compared instead. |
| `<TODAY+3>` | only where a case asks (`DAY`) | A date counted from the server's UTC day. |
| `<TOKEN>` | `access_token`, `challenge` | A signed token (three dotted parts). |
| `<B32>`, `<OTPAUTH>`, `<RECOVERY_CODE>`, `<SESSION>` | `secret`, `otpauth_uri`, `recovery_codes`, `session_id` | Authenticator and widget secrets. |
| `…/images/<PICTURE>` | `avatar`, `background`, `poster_url`, `backdrop_url`, `custom_*_url`, `still_url` | The hash naming a stored picture (bytes an image library wrote). Catalogue picture addresses have no hash and stay. |
| `<SHOWN_ONCE>` | `Location` ending in `?shown=` and 32 characters | The random key of a panel page that shows a new secret once. |
| `<SECONDS>` | the `Retry-After` header | How long to wait. |
| `<EPOCH_LATER>`, `<VERSION>`, `<TEXT>` | only where a case asks | When a ban ends; the server's version at `/`; a sentence carrying a date. |
| `<BASE>` | any text or `Location` starting with the server's own address | The address the server was reached at. |
| `<COOKIE>` | `Set-Cookie` | The cookie's value; its name and flags are compared. |

## What is not compared

- **Headers** other than the list in `answers.py` (`KEPT_HEADERS`: content type, location, paging, cache, security
  and CORS headers, `Retry-After`, `Set-Cookie` by name and flags). `Date`, `Server`, `Content-Length` are not.
- **Pages** (the admin panel, the account-deletion page): only the status, headers, the page's title and each
  form's method, action and field names. The markup and wording are not part of the contract.
- **Pictures and archives**: only the content type and the first eight bytes (the format). Their bytes come from
  an image or archive library. What an export holds is checked by importing it into another account.
  A file served as stored (the icon, the logo, an uploaded app package) is compared by length and BLAKE3 hash.
- **The live event stream** (`GET /events`): only its refusals.
- **Byte layout of JSON** (key order, spacing): answers are compared as parsed values, where `1`, `1.0` and `true`
  differ and list order counts.
- **E-mails**: nothing is sent; only the confirmation code is read back, through a test-only route.
- What `coverage.md` lists under "Covered in part" and "not called".

## What the other server needs

`check.py` prepares every state through HTTP, so a server under check must offer, in a test mode that can never be
switched on in production, the same test-only routes as today's test server. The ones the cases call:

| Route | Does | Answers |
|---|---|---|
| `POST /_contract/reset` | Empties the database (ids start at 1 again) and everything kept in memory: caches, settings, limits, bans, running jobs | `{"ok": true}` |
| `GET /_contract/mail_code` | The code of the last confirmation e-mail it would have sent | `{"ok": true, "code": "123456"}` |
| `POST /_contract/site_settings` | Sets fields of the site settings row from a JSON object, effective at once | `{"ok": true}`, 422 for an unknown field |
| `POST /_contract/ban/{username}` | Suspends the account | `{"ok": true}` |
| `POST /_contract/invite?max_uses=&expires_at=` | Makes an invite code | `{"ok": true, "id": 1, "code": "…"}` |
| `POST /_contract/age_account/{username}?days=` | Moves the account's creation back | `{"ok": true}` |
| `POST /_itest/confirm_email/{username}`, `set_premium/{username}`, `whitelist_reviewer/{username}`, `make_tester/{username}`, `grant_role/{username}?role=` | As `renar_backend/_test_server.py` | `{"ok": true}` |
| `POST /_itest/seed_authenticator/{username}`, `GET /_itest/authenticator_code/{username}`, `POST /_itest/reset_authenticator_step/{username}` | Authenticator codes on the server's own clock | as `_test_server.py` |
| `POST /_itest/seed_notification/{username}?title=&body=`, `POST /_itest/set_next_episode/{item_id}?days_until=&season=&episode=` | Rows only a background job makes | `{"ok": true, "id": 1}`, `{"ok": true}` |

In today's server these routes can't reach production: `hooks.py` lives here, outside the package that is installed;
nothing under `src/` names it; and it refuses to add them unless the database is on this PC and in a schema made for
one test run. `tests/test_contract_routes.py` checks that an ordinary server answers 404 for each. The Rust server has
them in a program of its own, `renar-contract-server`, which nothing else is built with:

```powershell
cd rust; cargo run -p renar-contract-server -- --port 8011    # add --profile guarded for check.py --profile guarded
```

It logs `answering on http://…` when it is ready, and `POST /_contract/stop` ends it and drops its schema
([docs/rust-server.md](../../docs/rust-server.md), "Keeping it the same").

The test-only answers themselves are not compared; only their status and the values cases save from them.

Two more things the cases count on. The work a request leaves for after its answer (an e-mail, a statement to a user)
must be over before the next request is served; `serve.py` holds the end of each answer back until then. And the
database session's time zone must be UTC: today's server writes moments in that zone (`Z`), so on a database set to
another zone it answers `+01:00` instead.

It must also be started as the recorder starts today's (`env.py`, `_PINNED` and `_BY_PROFILE`): the same limits
and switches, the human check and e-mail off, `ADMIN_PATH=/admin`, the admin API token and the service secret of
`starting.py`, no periodic task running, bcrypt at any cost. For the `guarded` profile: the abuse guard on, no
exempt address, and `X-Forwarded-For` trusted from loopback (its cases come from `198.51.100.x` that way, so no
limit or ban ever falls on the runner's own address, which must still reach the reset route). And it must get the same outside answers: the fake TMDB, Open Library and Wikidata of
`renar_backend/_test_tmdb*.py`, `_test_upstreams.py` and `_test_wikidata.py`, with the rows of `catalogue.py`.

## The clock

The recorder does not freeze the clock. A frozen clock inside today's process would not hold for the database's
own clock (the status history's trigger) nor for a second server, and no freezing library is among the
dependencies. Instead: cases send fixed dates and those are compared exactly; moments the server reads from its
clock become `<NOW …>` placeholders that still check their shape; dates counted from today become `<TODAY+n>`.
Ids are fixed because every scenario starts from an empty database; random values (tokens, codes, secrets) come
from the system's generator, which can't be seeded, and are placeholders. No answer in the recording holds today's
date, the year or the time of day outside a placeholder. A scenario that runs across midnight UTC can still differ in
`<TODAY+n>`: run it again.
