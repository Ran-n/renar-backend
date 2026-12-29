<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/07/09 08:05:52.135465
+ Revised: 	2026/12/29 10:16:51.053823
-->

# Anti-abuse system

[README](../README.md) · [User guide](user-guide.md) · [Development guide](development.md) · [API reference](api.md) · [Environment variables](environment-variables.md) · **Anti-abuse** · [Design decisions](design-decisions.md) · [Data safety audit](data-safety-audit.md)

Implemented in `src/renar_backend/users/security.py`, wired in as middleware in
`main.py`. This exists because the API is exposed to the open internet and
attracts constant scanner/bot traffic, while still needing to never punish a
real user. Everything below is tuned around one rule: **many legitimate users
can share one IP** (an office, a mobile carrier's CGNAT pool), so the default
response to too much traffic is always a throttle, not a ban. Bans are
reserved for behavior no legitimate client can produce by accident.

State is all in-memory (a single dict/deque per tracker), which matches a
single-process deployment — restarting clears the counters and the probe and
flood windows. Bans are not: permanent ones are persisted in the
`banned_ips` table, and an active temporary ban is reloaded from the
`strikes` table (layer 5), so both survive a restart. If this ever
scales to multiple workers/processes, this state needs to move to Redis or
similar so all workers see the same counters.

**An IPv6 address counts by its first 64 bits** in the Rust server. Whoever has one address of such a network has all of
them, so a home or a phone could otherwise start every count anew with each request. It holds for every counter here
(requests, sign-in attempts, probes, wrong secrets of `/svc`, pictures, pages, connections), for strikes and for bans; an
IPv4 address written as an IPv6 one (`::ffff:203.0.113.7`) is that IPv4 address. One function decides it, `network` in
`rust/crates/model/guard/src/network.rs`. A permanent ban is stored with the address that earned it and holds for its
network, which the database keeps beside it (`banned_ips.network`): there is one ban of a network, found by an index
however many there are. Strikes are stored under the network. The update joins what older versions stored for each address
(`0015_bans_codes_sessions`). The panel lists the 500 newest bans; `admin-unban` lifts any. The log keeps the real
address (the login history keeps none, only the account and the moment), and Exempt IPs are compared whole.

## The five layers

### 1. Honeypot paths — instant, permanent ban

`HONEYPOT_PATHS` / `HONEYPOT_PREFIXES` in `security.py` list URLs no real
client of this API would ever request: `/.env`, `/wp-login.php`,
`/.aws/credentials`, `/phpmyadmin`, `/.git/config`, etc. Requesting one of
these is a scanner fingerprinting the server. One hit permabans the IP
(`permaban()`), persisted to the `banned_ips` table, and returns a plain
`404` so the scanner doesn't learn it hit a trap. The one exception: a
request a browser marks `Sec-Fetch-Site: cross-site` (an image or link on
another site's page) gets the same `404` and is neither banned nor counted
as a probe, or any web page could ban its visitors from the API (an image per
trap path is enough). The header is the client's to set, so a scanner that
sends it skips this trap; the throttle and the flood ban still apply to it.
Review or lift these bans at `<ADMIN_PATH>/bans`.

`robots.txt` advertises `Disallow: /internal/` specifically as bait: well-
behaved crawlers respect it and move on, while scanners that scrape
`robots.txt` looking for "hidden" paths walk straight into the honeypot.

If you rename the admin panel via `ADMIN_PATH` (recommended), the *default*
`/admin` location automatically becomes a honeypot too, since nothing
legitimate should ever hit it once it's been moved.

### 2. Probe detection — repeated 404s on nonexistent routes

Scanners map an API by requesting many different paths and seeing what
sticks. `_matches_no_route()` checks whether a request's path matches *no
registered route at all* — a real client hitting a 404 for a deleted item or
a stale link, or a 405 on a route that exists, never counts. Only genuinely
unknown paths accumulate in `probe_hits`. Hit `PROBE_BAN_THRESHOLD` (default
12) unknown paths within `PROBE_WINDOW_MINUTES` (default 10) and the IP gets
a temporary ban.

Requests carrying a valid signed session token are exempt from this counter
entirely — the reasoning is that a real, identifiable user (e.g. an app
version calling an endpoint that's since been removed) must never get banned
for it, since forging that token is infeasible without `SECRET_KEY`.

`/favicon.ico` is a real route (it serves the renar icon), so a browser
fetching it on every page never counts as a probe.

### 3. Rate limiting — throttle first, ban only for floods

Every counted request (i.e. not `/health`, `/robots.txt` or `/favicon.ico`,
which must never eat into a client's budget) increments a per-IP counter with a 1-minute
window:

- Over `RATE_LIMIT_PER_MINUTE` (default 600): `429` + `Retry-After`. This is
  the normal response to "busy office/app user", not an attack signal.
- Over `FLOOD_BAN_PER_MINUTE` (default 2000): an unambiguous flood — nothing
  legitimate sends 2000 req/min from one IP — earns a temporary ban.

Every endpoint that is only about a password or a code (`_AUTH_PATHS`: login,
register, both confirm-email endpoints, resend-confirmation,
change-unconfirmed-email, change_password, the web account-deletion form, the
login's code step and the authenticator's confirm, recovery-codes and disable; in
the Rust server also the authenticator's begin and the `-session` routes that mail
a code again or change an unconfirmed address)
gets an additional, tighter per-IP budget (`AUTH_RATE_LIMIT_PER_MINUTE`,
default 30/min) since each request there is a credential guess or account
creation. Registration also has an hourly cap
per IP (`REGISTER_PER_HOUR_PER_IP`, default 20/hour) to blunt bulk
signups.

The signup's live username check (`GET /auth/username-available`, asked as
the name is typed) has a per-IP budget of its own
(`USERNAME_CHECK_PER_MINUTE`, default 60/min), refused with 429 and
`Retry-After` and logged once per burst. It is kept apart from the auth
budget on purpose: a person typing a name makes several checks, and those
must never use up the attempts the **Create account** button needs. It is
not a password step, so it never strikes or bans. The answer for a taken
name and for one still in its cooldown is the same, so the check doesn't
reveal which names were just released. The Rust server also keeps the name
somebody gave up by renaming, for as long, and only they can have it back.
There a rename (`PATCH /auth/profile` with another name) also draws on this
budget, since its answer tells the same.

**Mailed codes** have limits of their own in the Rust server, whichever route asks for one: 3 in five minutes and 10 a day
for an account, and 8 a day to one address, whichever accounts ask. Of those 8, one account may ask for 3 as long as it hasn't
proven that the address is its owner's, and accounts that want to move there from another address for 3 all together: so
strangers can't use up what the address's owner needs to sign up or to confirm it. A move to an address that another account
got meanwhile is called off (409) and mails nothing. Past any limit the answer is the same `429` with
`Retry-After`; a sign-up refused so makes no account. The day's codes are counted in the database, so a restart forgets
none ([why](design-decisions.md#mailed-codes-are-counted-in-their-own-table-decided-2026-12-28)). Over 200 codes in a day of
the whole site leave one warning in the log.

**Long bodies.** The Rust server reads a body over 1 MB only where pictures or files are sent. One with pictures needs a
session that the database still knows, and one of the places there are: 2 for an account, 5 in all. Without a free place the
answer is `503` with `Retry-After` at once, and one that isn't in after 3 minutes is ended (`408`).

Temporary bans escalate: the duration is `BAN_MINUTES * 2^(offense count - 1)`,
capped at 24 hours, and the offense count resets if the IP has behaved for
24 hours since its last one. So a first offense is a short ban; a repeat
scanner gets progressively longer bans automatically.

### 4. Per-account login backoff

This one lives in `users/security.py` (`reserve_password_attempt()`,
`reserve_guess()`, `check_guess_allowed()`, `note_login_failure()`), called
from `users/credentials.py`, the admin sign-in and `change_password` rather
than the middleware, because only the
endpoint knows which *account* was targeted and whether the attempt
succeeded. Login, the credential-based confirmation endpoints and the web
account-deletion form share one budget, counted both against what was typed
and against the account's id, so its username and its e-mail address are not
two budgets and a rename doesn't start a new one. What was typed is kept as a
BLAKE3 hash, and a name over 1000 characters, which no account has, is answered
like an unknown one. From one address, a typed
identifier out of budget answers `429`, whether or not an account has it. The
account's own id out of budget from that address answers like a wrong
password (`401`, password untested), since a `429` would tell which address
belongs to which username. Across addresses, the password step's account-wide
budget never refuses: a wrong password over it waits
`ACCOUNT_CEILING_PENALTY_SECONDS` (1 s, `users/security.py`) and gets the same
`401`, and a right password still signs in, so one griefer can't lock the
owner out from elsewhere. The wait holds no database connection, and at most
4 waits run at once per process (`_MAX_PENALTY_WAITS`); a wrong password past
that cap gets the same `401` at once, without the delay. The two guesses that run only after the password was
proven (an authenticator code, and `/auth/change_password`) keep the account-wide
refusal, since a stranger can't reach them.

The 4-wait cap matters only for distributed guessing. One address is admitted
at most `LOGIN_BACKOFF_THRESHOLD` (5) password attempts per name per window,
counted atomically before each check, and the account-wide ceiling (30) needs
at least six addresses, so one source never reaches the delay with concurrent
wrong passwords.
`/auth/change_password` counts its own wrong guesses separately, so failed
sign-ins by strangers can't keep the owner from changing the password. Two
independent trackers:

- **Per (account, IP)**: `LOGIN_BACKOFF_THRESHOLD` (default 5) failures locks
  that specific account+IP combination out for `LOGIN_BACKOFF_MINUTES`
  (default 15) — stops one source from brute-forcing one account.
- **Per account, across all IPs**: `LOGIN_BACKOFF_ACCOUNT_THRESHOLD` (default
  30) failures slows every further wrong password for that name, from any
  address, by a fixed delay: blunts distributed credential stuffing (many IPs,
  one target account), while a right password always signs in, so a griefer
  spraying failures can't lock the owner out. Refusal at this layer applies
  only to authenticator codes and `/auth/change_password`.

A successful login clears both trackers for that account immediately; so
does "Reset sign-in rate limit" in the admin panel, for every budget of the account.

Authenticator codes have a budget of their own per account
(`authenticator_code_subject`, keyed by the account's id), through the same two
trackers, shared by every place that takes one: the app's code step
(`POST /auth/login/code`), the admin sign-in's (`POST <ADMIN_PATH>/login/code`),
the set-up's confirming code, and the codes asked for while signed in (new
recovery codes, turning it off, `change_password`, the account-deletion page,
the panel's Phones and Security pages). They all guess at one secret, so
spreading guesses over the app and the panel buys nothing. Only someone who
already passed the password step reaches them, so both trackers refuse
(`reserve_guess`): out of budget the answer is `429` ("Too many failed sign-in
attempts. Please try again later." in the app) without checking the code. A
wrong code also goes through `note_login_failure`, like a wrong password. A
right code clears the budget; a right code whose 30-second step was already
used is refused but costs nothing (`refund_guess`), since typing it proves the
secret. The admin sign-in's code step also strikes the address (layer 5); the
app's doesn't, like the app's wrong password.

### 5. Repeat-offender strikes — persisted escalation to a permaban

Every temporary ban from layers 2–3 (probe detection, flood limiting) also
records a strike in the `strikes` table: one row per IP (per /64 network for IPv6), upserted, so the
table is bounded by distinct offenders rather than request volume. A day
with no new offense resets that IP's streak back to a count of 1.

Because strikes are persisted (not in-memory like the counters above), an
offender who waits out a restart doesn't get a clean slate — `count` and
the active `banned_until` are reloaded from the DB on startup. The offense
that brings `count` to `STRIKE_BAN_THRESHOLD` (the 5th by default) is a
permanent ban instead of a temporary one (same mechanism as the honeypot bans in
layer 1). Rows untouched for 30 days are pruned automatically so the table
doesn't grow unbounded from one-off offenders. Manage strikes/permabans
from `<ADMIN_PATH>/bans`; lifting a ban there also deletes the IP's strikes,
so the next offense counts as a first one.

A failed admin sign-in (`POST <ADMIN_PATH>/login`: wrong username or
password; `POST <ADMIN_PATH>/login/code`: wrong authenticator or recovery
code; or a wrong code on `POST <ADMIN_PATH>/enrol` while an
account sets up its authenticator) records a strike too, through the same escalation,
and its temp ban applies from the very next request. A code asked of an
admin who is already signed in (Pair a phone, New recovery codes) is
different: the session already proves the password and a code, so a wrong
one is never a strike. It spends the account's code budget instead (the
code step's, `TOO_MANY_CODES` and 429 past it). A code that is right but
whose time step was already used is neither a strike nor a guess, at the
sign-in's code step too: it says so ("That code was just used") and the
guess it reserved is given back (`security.refund_guess`), since typing it
proves the secret. On 2026-12-09 the code still on screen after signing in,
typed into Pair a phone, banned the admin's address for an hour. An IP in Exempt IPs
never gets one, so keep the operator's own IP there, but only a fixed IP of
the operator's own: a VPN or Cloudflare WARP exit address is shared with
strangers, who would then be exempt too (an operator IP added in December
2026 was taken out again for that reason). A browser's built-in VPN can
change the address a request comes from without the rest of the machine
noticing; `https://www.cloudflare.com/cdn-cgi/trace` shows `warp=on` and the
exit address for the browser or device it's opened in.
Locked out anyway (an
IP that changed, say)? `sudo renar admin-unban <ip>` on the server host deletes
the IP's `banned_ips` and `strikes` rows; then restart the server, which
holds a copy of active bans in memory.

## Supporting middleware (not rate limiting, but same file's territory)

- **`SecurityHeadersMiddleware`** — sets baseline hardening headers
  (`X-Content-Type-Options`, `X-Frame-Options: DENY`, `Referrer-Policy`,
  HSTS) on every response, plus a `Content-Security-Policy`: the strict
  `default-src 'none'` for the JSON API, or a relaxed self+inline-script/style
  policy scoped to `ADMIN_PATH` since that panel is server-rendered HTML. The
  Turnstile widget page and the web account-deletion page
  (`/auth/account-deletion`: its own inline style and a form posting to
  itself, no scripts) each get their own narrow policy. The widget page is also
  the only one another page may frame: the app shows it inside its sign-up
  screen, and it has no session or action worth clickjacking.
- **Picture budget** (`media/fetch_budget.py`) — `/images/...` (the catalog's
  pictures) is public and stores every image it fetches, so each IP may make it fetch
  at most 2000 images it doesn't have yet per hour (`IMAGE_FETCHES_PER_HOUR`
  in `routers/catalog_images.py`; cached images are free, exempt IPs unlimited), and a
  name TMDB answers 404 for is not asked again for an hour. Over budget the
  proxy answers 429 with `Retry-After: 600`. Each IP may also have at most
  150 MB of them stored per hour (`STORED_BYTES_PER_HOUR`), and the catalog's
  pictures take at most 5 GB in all and never the disk's last 3 GB
  (`media/store_room.py`); past those a picture is shown but not stored.
- **`OriginCheckMiddleware`** — rejects cross-site browser requests (mismatched
  `Origin` header) on unsafe methods (`POST`/`PUT`/`PATCH`/`DELETE`). Auth here
  is a bearer token rather than a cookie, so classic CSRF doesn't apply
  directly — this is defense-in-depth for a browser client that sends the
  token anyway. Non-browser clients (the app, curl, server-to-server calls)
  don't send `Origin` at all and are unaffected. In the Rust server bans and
  limits come first, so these requests are counted like any other, and the
  refusal has the security headers.

## Cloudflare Access in front of the admin path

On prod the admin path can be put behind a Cloudflare Access application
(Zero Trust → Access → Applications → "renar admin (prod)": domain
`api.renar.app`, path = `ADMIN_PATH` without its leading slash). Cloudflare
then asks for a one-time code mailed to the operator before any request
reaches the server. The APK upload (`uv run build apk --split --publish` in
renar-frontend) can't read mail, so it sends a service token
(`renar-apk-publish`, Access → Service credentials) that a second policy
(action Service Auth) lets through; its two halves live in the build PC's
keyring (renar-frontend's development guide, "Build").

The server checks Access's work when `CF_ACCESS_TEAM_DOMAIN` and
`CF_ACCESS_AUD` are set ([environment-variables.md](environment-variables.md#admin-panel)):
every request under `ADMIN_PATH` must carry the signed
`Cf-Access-Jwt-Assertion` header. Without a valid one the answer is
`404 {"detail": "Not Found"}`, a `warning` in the log with the client IP
and the reason (missing, expired, wrong aud, wrong iss, bad signature), and
no strike. If Cloudflare's signing keys can't be fetched, the answer is
`503 Admin access check unavailable` and an `error` in the log; the keys are
cached for an hour. Nothing outside the admin path is checked, and with both
settings empty (dev) nothing is checked at all.

The admin app on a paired phone can't read mail either, so it sends a
second service token (`renar-admin-phone`) that a third policy (action
Service Auth) lets through. The server hands it to the phone inside the
pairing QR code (`CF_ACCESS_PHONE_CLIENT_ID` / `_SECRET`). It only opens
Cloudflare's door: the phone still signs a one-use challenge with its own
key, and every refused pairing or phone sign-in (`/devices/pair`,
`/devices/session`) answers one `401 {"detail": "Refused"}` and counts as a
strike, like a failed sign-in. `/devices/challenge` answers no id differently:
an unknown or banned device id gets `200 {"challenge": …}` too, and a strike, so
the route can't be used to find which device ids are paired. In the Rust server
a used or expired challenge that the phone's own key signed is refused without a
strike, and no number of challenges asked by a stranger cancels a phone's
([why](design-decisions.md#paired-admin-phones-sign-a-challenge-with-a-key-that-never-leaves-them)).

**Rotating the service token:** it expires a year after it was made, and
`--publish` then stops with "Cloudflare Access blocked the upload". Create a
new token in Access → Service credentials, add it to the "apk publish"
policy, store its id and secret in the keyring, then delete the old one.

## Sharing bans with the frontend

The API isn't the only internet-facing surface — `renar-frontend`'s web
server (`uv run web`, a Flet/FastAPI app on its own port) is exposed
directly too, and gets scanned independently of the API. It runs its own
scaled-down copy of this guard (`anti_abuse.py` in that repo: honeypots,
flood/probe temp bans — no login-specific logic, since it's a UI server with
no auth endpoints of its own).

Rather than give the frontend its own database, it shares this server's
`banned_ips` *and* `strikes` tables over three machine-to-machine endpoints
in `routers/svc.py` — the frontend has no persistence of its own at all:

- `GET /svc/bans` — returns both permabanned IPs and currently-active temp
  bans (`load_active_temp_bans()`). The frontend preloads this on startup so
  a restart doesn't grant amnesty to an IP either surface already banned,
  temporarily or permanently. Past startup, it also re-pulls this on a long
  interval (default 60 minutes — `RENAR_ABUSE_SYNC_INTERVAL_SECONDS` on
  the frontend) to pick up a ban recorded only on this server (e.g. its own
  honeypot/admin bait) that the frontend was never told about directly. Only
  the permaban list is merged from that periodic refresh — temp bans are
  intentionally left out of it (see below) — and it's frontend-initiated,
  so this server never needs to know the frontend exists.
- `POST /svc/bans` — the frontend calls this the moment its own guard decides
  to permaban an IP (honeypot hit — zero false-positive risk, so this always
  goes straight to a permaban), so that IP is blocked here too if it ever
  targets the API directly.
- `POST /svc/strikes` — the frontend calls this for everything else (floods),
  going through the exact same `strike_and_maybe_ban()` escalation logic used
  for this server's own offenders, and enforced here from the next request:
  first offense is a short temp ban, repeat offenses double it (capped at 24h), and hitting `STRIKE_BAN_THRESHOLD`
  converts it to a permaban — automatically, via the same `strikes` row an
  API-side offense against the same IP would use.

Temp bans made on one surface but not the other are deliberately *not*
chased down by the periodic refresh: they already expire on their own
(60 min default, doubling per repeat offense), so a delayed sync could
easily arrive after the ban's already lapsed — not worth the extra
complexity. Permabans have no such expiry, so lag there costs nothing;
that's why only they're worth syncing periodically.

Both `/svc/bans` and `/svc/strikes` require the `X-Internal-Secret` header to
match `INTERNAL_SERVICE_SECRET` exactly (constant-time compare); a
missing/wrong secret gets a plain `404`, not `401`/`403`, so an
unauthenticated prober learns nothing. Deliberately **not** under
`/internal/` — that prefix is honeypot bait (see `HONEYPOT_PREFIXES`) and
would permaban the frontend itself the moment `INTERNAL_SERVICE_SECRET` was
left unset.

If the frontend can't reach these endpoints (secret unset, or the backend is
down), its guard falls back to a local, in-memory-only ban so the defense
still works — it just isn't persisted or shared until connectivity is back.

The frontend's temporary bans/rate-limit counters stay in-memory only, same
as this server's: a scanner just re-earns them within seconds of a restart.

## Operating it

- `ABUSE_GUARD_ENABLED=false` disables everything in this file except the
  security headers and origin check — used in tests, where all traffic
  legitimately comes from one IP. This one stays an `.env`-only, boot-time
  flag: it decides whether `AbuseGuardMiddleware` is installed on the app at
  all (see `main.py`), which can't be changed without a restart, so there's
  no admin-panel equivalent.
- `TRUST_PROXY_HEADERS` is for a server that Cloudflare calls directly, and
  stays `false` otherwise. The Rust server believes a proxy on its own computer
  (Caddy, nginx) whatever this says, and one on another computer never.
  `client_ip()` reads the rightmost entry of
  `X-Forwarded-For` — the hop appended by *your* proxy — but only when the
  socket peer is a trusted proxy (Cloudflare's ranges or loopback,
  `users/proxy_networks.py`); from any other peer the header is ignored, and
  an entry that isn't an IP address falls back to the peer. An untrusted peer
  sending the header is logged once (the Cloudflare list may be out of date:
  compare it with https://www.cloudflare.com/ips-v4 and `ips-v6`). Without a
  proxy that header is entirely client-supplied, so trusting it
  would let anyone spoof their apparent IP to dodge every limit above, or
  get an innocent IP (the proxy's own) banned. Same caution applies whether
  it's set via `.env` or flipped from `<ADMIN_PATH>/settings` — the live
  value lives in `site_settings.trust_proxy_headers` (see below), so
  changing it takes effect immediately, with no restart to catch a mistake.
  Even when it's `true`, the header only counts for a request whose socket
  peer is a trusted proxy: Cloudflare's published ranges or loopback (a
  local reverse proxy or Cloudflare Tunnel), listed in
  `users/proxy_networks.py`. A client that reaches the origin directly
  (the legacy `:8882` port bypasses Cloudflare) is judged by its own socket
  address, so it can neither claim an exempt IP nor frame a victim's IP
  with a honeypot hit. Refresh the ranges from
  <https://www.cloudflare.com/ips/> when Cloudflare changes them.
- All tunables are environment variables (used as seed defaults — see
  the section below) — see
  [environment-variables.md](environment-variables.md) for the full list of
  defaults.

## DB-backed runtime settings

The anti-abuse tunables — twelve numeric limits, `trust_proxy_headers`,
`exempt_ips` — and the two registration flags (`registration_open`,
`invite_only`) are stored in a `site_settings` singleton row (id always 1,
same pattern as `app_counters`) so they can be changed from the admin panel at
`<ADMIN_PATH>/settings` without a server restart. `abuse_guard_enabled` is the
one deliberate exception — see "Operating it" above.

A changed limit has a minimum (`BOUNDS` in `site_settings_edit.py`), and the
flood ban must be above the soft limit, so no save can lock everybody out of the
panel that would undo it. A value already stored below its minimum keeps working
and doesn't stop the page from saving the rest. Turning `trust_proxy_headers` off
behind Cloudflare is still possible, with a warning beside it: every visitor then
counts as one of Cloudflare's few addresses. The page's form carries a fingerprint of the
settings it was loaded with, and a save over settings somebody changed meanwhile
is refused (409): the form holds every setting, so it would undo their change.

The same row also owns email confirmation's tunables:
`email_sender_address`/`email_sender_name` (the `From` header on Brevo
sends), `confirmation_code_ttl_minutes` (how long a code stays valid),
`email_confirmation_grace_days` (how long a new, unconfirmed account can
still log in before `/auth/login` 403s with `email_not_confirmed`), and
`unconfirmed_account_cleanup_days` (age at which the cleanup loop purges an
account that never confirmed) — see `users/email_confirmation.py` and
`SiteSettings` in `models.py`. All five are seeded from `config.py`
defaults on first read, same as the anti-abuse tunables above, and edited
from the same `<ADMIN_PATH>/settings` page's Email section.

`src/renar_backend/site_settings.py` provides:

- `get_site_settings(db)` — reads or creates the singleton; on first call it
  seeds the row from the corresponding `config.py` / `.env` defaults so existing
  deployments keep their tuned values.
- `current()` — 5-second TTL in-process cache used by `AbuseGuardMiddleware`
  (which runs on every request) to avoid a DB hit per request. `keep_fresh()`,
  started by the app lifespan, refreshes the snapshot every few seconds whether or not
  the guard is installed, so `client_ip()` (login backoff, deletion, image budget)
  never reads defaults.  The admin POST
  handler calls `invalidate()` after committing so the new values propagate
  within the TTL, not just after it.
- Defensive fallback: if the `site_settings` table doesn't exist (migration not
  run, fresh checkout) `current()` falls back to the config defaults and retries
  on the next call rather than crashing every request.

## Invite-only registration

When `site_settings.invite_only` is `true`, every `POST /auth/register` request
must include a valid `invite_code` field.  A code is valid when:

- it exists in the `invite_codes` table,
- it is not revoked (`revoked = false`),
- `uses < max_uses`, and
- `expires_at` is `NULL` or in the future.

On a successful registration the code's `uses` counter is incremented in the
**same transaction** as the new user row, so a crash or race can never consume a
code without creating the user, or create a user without consuming the code.

Codes are generated from the admin panel at `<ADMIN_PATH>/invites` (max uses and
optional expiry configurable per code).  The revoke button on that page marks a
code as `revoked = true`; already-used slots are not refunded.

`invite_only` and `registration_open` are independent: if `registration_open` is
`false`, registration is closed entirely regardless of any invite code.

## Moderation by people

The layers above act on traffic. Content and accounts are moderated by a
person in the admin panel, and every such action is a recorded decision
(`moderation/decisions.py`, design-decisions.md "Every moderation action
records a decision and e-mails the reasons"):

- **Comment Manager** and **Reported Reviews**: "Delete" needs a reason from
  the Terms' acceptable-use rules plus an optional note for the user;
  "Dismiss reports" keeps the content, clears its reports and tells the
  reporters no rule was broken.
- **Reported Users**: "Dismiss reports" clears a profile's reports and tells
  the reporters no rule was broken.
- **User detail**: "Ban" needs a reason; "Delete account", "Remove from
  reviewer whitelist" and a username change offer "Not a moderation
  measure" for routine work, which records nothing. Unban and re-whitelist
  end the decision's measure.
- **Moderation Decisions** lists every decision with its reason, the
  removed text (cut to 300 characters), whether it followed a report, and
  whether the e-mail reached the user; a failed, unsent or lost one ("Not
  confirmed": a restart took it) has "Send again". Decisions are deleted 6
  months after their measure ends.

The user gets a statement of reasons in their app language: what was done,
to which content, why, whether it followed a report, that no automated means
were used, and that they can contest it at legal@renar.app within 6 months.
Without `BREVO_API_KEY` the e-mail is only logged and the decision shows
"Not sent (no mail key)".
