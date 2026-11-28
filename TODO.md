[//]: # ( ---------------------------------------------------------------------- )
[//]: # (+ Authors: 	Ran# <ran.hash@proton.me> )
[//]: # (+ Created: 	2026/11/09 11:43:55.623794 )
[//]: # (+ Revised: 	2026/11/28 18:14:20.255723 )
[//]: # ( ---------------------------------------------------------------------- )

# TODO

The planned work: everything here blocks 1.0. Each item is self-contained:
reading it alone is enough to implement it fully, without asking anything.
Work top to bottom unless an item says otherwise.

Every item here blocks 1.0 and carries the tag line `[Blocking for 1.0]`, or
`[Pending manual review]` when its code is done and tested and only a
one-time human action is left (buying an account, safeguarding a
credential). "1.0" means the next major version bump (first stable/public
release), not the next minor/patch. Anything that doesn't block 1.0 lives
in `BACKLOG.md` as a light `B<n>` item and is promoted here when it is
planned. Done or dropped items are deleted, never marked done:
history lives in git, `CHANGELOG.md` and `docs/design-decisions.md`. Items
moved over from the old `docs/backlog.md` keep their original free-form
text; rewrite one into the template below before implementing it.

| To do | Backlog |
|:-----:|:-------:|
| **31** | **33** |

Next item number: 69

## Index

- [22. Publish the Terms of Service](#22-publish-the-terms-of-service)
- [27. Turn on admin sign-in and the one-click update on the dev PC and the Hetzner VPS](#27-turn-on-admin-sign-in-and-the-one-click-update-on-the-dev-pc-and-the-hetzner-vps)
- [29. Switch prod to the hashed admin password and lock `.env` to the service user](#29-switch-prod-to-the-hashed-admin-password-and-lock-env-to-the-service-user)
- [30. Put the prod admin panel behind Cloudflare Access](#30-put-the-prod-admin-panel-behind-cloudflare-access)
- [31. Turn on the Cloudflare Access header check on prod](#31-turn-on-the-cloudflare-access-header-check-on-prod)
- [39. Name the license version in every mention of the license](#39-name-the-license-version-in-every-mention-of-the-license)
- [44. Keep asking for the reload while a self-update waits](#44-keep-asking-for-the-reload-while-a-self-update-waits)
- [45. Cap the library page size by plan on the server](#45-cap-the-library-page-size-by-plan-on-the-server)
- [46. Store admin accounts and grant them from the server shell](#46-store-admin-accounts-and-grant-them-from-the-server-shell)
- [47. Sign in to the admin panel with a renar account](#47-sign-in-to-the-admin-panel-with-a-renar-account)
- [48. Recovery codes for admin accounts](#48-recovery-codes-for-admin-accounts)
- [49. Limit what moderators can open in the panel](#49-limit-what-moderators-can-open-in-the-panel)
- [50. Remove the shared admin login from `.env`](#50-remove-the-shared-admin-login-from-env)
- [51. Pair a phone with an admin account](#51-pair-a-phone-with-an-admin-account)
- [52. Build the Android admin app](#52-build-the-android-admin-app)
- [53. Release and update the Android admin app](#53-release-and-update-the-android-admin-app)
- [54. Let the certificate renewal restart the backend](#54-let-the-certificate-renewal-restart-the-backend)
- [55. Remove old test leftovers and keep new ones from piling up](#55-remove-old-test-leftovers-and-keep-new-ones-from-piling-up)
- [56. Replace the Cloudflare Global API key with a limited token](#56-replace-the-cloudflare-global-api-key-with-a-limited-token)
- [57. Tell users about the new legal texts](#57-tell-users-about-the-new-legal-texts)
- [58. Record when a title's status changed](#58-record-when-a-titles-status-changed)
- [59. Save the local time of each watch and use it in stats](#59-save-the-local-time-of-each-watch-and-use-it-in-stats)
- [60. Let a watch date be set and corrected](#60-let-a-watch-date-be-set-and-corrected)
- [61. Record where each watch date comes from, and stop imports losing dates](#61-record-where-each-watch-date-comes-from-and-stop-imports-losing-dates)
- [62. Store each episode's runtime](#62-store-each-episodes-runtime)
- [63. Count watch time with each episode's own runtime](#63-count-watch-time-with-each-episodes-own-runtime)
- [64. Store countries, original language, studios and networks of each title](#64-store-countries-original-language-studios-and-networks-of-each-title)
- [65. Store the main cast and crew of each title](#65-store-the-main-cast-and-crew-of-each-title)
- [66. Record where each watch happened](#66-record-where-each-watch-happened)
- [67. Rotate the Brevo API key](#67-rotate-the-brevo-api-key)
- [68. Wipe the prod database for the 1.0 release](#68-wipe-the-prod-database-for-the-10-release)

## Adding an item

- Write for someone who has never seen the conversation: what happens today,
  what should happen instead, and why each non-obvious decision was made.
- Be concrete: real file paths, names, sizes, colours, keys. No open "maybe";
  if the implementer must choose, say how to choose and how to check.
- Use the template below. Implementation is a numbered list of steps in the
  order to do them; Done when is a checklist.
- Number it with "Next item number" above, then increase that number.
- File order is priority: the first item is the next one to do.
- Numbers ascend in file order. Deleting leaves a gap; when adding at the top
  or moving an item breaks the order, renumber every item in file order (from
  the lowest number in use) and update every reference to them.
- Keep the Index in file order: one `- [<n>. title](#anchor)` line per item;
  update it whenever an item is added, retitled, moved or deleted.
- Keep the count table above the Index equal to the items here and in
  `BACKLOG.md`, in both files; update it whenever an item is added, deleted,
  promoted or parked.
- Screenshots go in `docs/todo/<n>-<slug>.png`, linked from the item.
- Split anything bigger than one sitting into items that ship alone.

## Implementing an item

1. Read the whole item and every file it names; check `git status` first.
2. If the code has drifted from the item, adapt and note it; if the item
   contradicts a newer decision, ask before building.
3. Do the Implementation steps in order.
4. Write the listed tests, plus any others the change needs.
5. Lint, format, update file headers and run the full test suite until clean.
6. For visible changes, run the app and check it in the states the item names.
7. Update the listed docs; write the changelog line when committing.
8. Tick every Done when line, with evidence.
9. Delete the item, its Index line and its screenshots; add follow-up work as
   new items (here if it's planned, in `BACKLOG.md` if not).

## Template

```markdown
## <n>. <short imperative title>

**Why:** what happens today and what is wrong with it.
**Goal:** the result, as the user will see it.

### Behaviour
- One bullet per case, edge cases included.

### Out of scope
- What this item deliberately doesn't change.

### Implementation
1. `<path>`: what changes and why.

### Tests
- `<test file>`: each case and what it proves.

### Docs
- `<doc file>`: what to change. Changelog: "<line>".

### Done when
- [ ] Checkable result.
```

---

## 22. Publish the Terms of Service

**[Blocking for 1.0]** · Area: Publishing (app stores, web, going public)

**Why:** Google wants terms for an app with accounts and comments. They went
live on 2026-11-23 with backend 0.24.0: <https://renar.app/terms/>,
<https://renar.app/privacy/> and their Spanish versions under `/es/` answer
200, dated that day. The provider is named by trade name only (Breren, the
trade name of an individual): the owner chose on 2026-11-23 to leave the legal
name out. What's left is checking the two places that link to them.
**Goal:** the app and the Play listing lead to the published terms.

### Implementation
1. On a phone with 0.25.1 or later, open Profile → Legal → Terms of Service,
   in English and in Spanish: the matching page opens in the browser.
2. If the Play Console listing has a terms field, give it
   <https://renar.app/terms/>.

### Done when
- [ ] The app's Terms of Service row opens the page in both languages.
- [ ] The Play Console field has the URL, or there is no such field.

## 27. Turn on admin sign-in and the one-click update on the dev PC and the Hetzner VPS

**[Blocking for 1.0]** · Area: Operations

**Why:** the admin panel now signs in with a password plus an authenticator
code and has a Server Update page, but both need one-time setup on each host
that only the operator can do. Until `ADMIN_TOTP_SECRET` is set, the panel
answers 503; and the Update page needs the server able to write its own
project directory.
**Status (2026-11-21):** prod already has `ADMIN_TOTP_SECRET`,
`ADMIN_API_TOKEN` and `ADMIN_PASSWORD_HASH` in `.env`, and its systemd unit
has `ReadWritePaths=/opt/renar-backend` (step 4 is done). The dev PC's
`.env` still has neither `ADMIN_TOTP_SECRET` nor `ADMIN_API_TOKEN`; the owner
does step 1 later. Steps 3, 5 and 6 are still open.

**Goal:** on both hosts the admin can sign in with an authenticator code,
`uv run build apk --split --publish` uploads with the API token, and the
Update button updates and rolls back for real.

### Behaviour
- Dev PC (`api.dev.renar.app`, the renar-backend checkout there) and
  prod (`api.renar.app`, Hetzner VPS `/opt/renar-backend`, systemd
  `renar-backend.service` as user `renar`) each get their own
  `ADMIN_TOTP_SECRET` and `ADMIN_API_TOKEN`.
- The operator's own public IP is in Exempt IPs (`<ADMIN_PATH>/settings`) on
  both, so failed sign-ins never ban it. If it changes and a ban happens:
  `ssh` to the host, `uv run admin-unban <ip>`, then restart the service.

### Out of scope
- Any code change, unless a step below finds a bug (then add an item for it).

### Implementation
1. Dev PC (`ADMIN_PASSWORD_HASH` is already in `.env`; `uv run
   admin-password` makes a new one): `uv run admin-totp`, scan the QR
   (entry "renar (dev)"), put `ADMIN_TOTP_SECRET=…` and a new
   `ADMIN_API_TOKEN=$(python -c "import secrets; print(secrets.token_urlsafe(32))")`
   in `.env`, restart `uv run be`, sign in at `<ADMIN_PATH>`.
2. Prod, over SSH: 0.20.0 is deployed (by tarball) and `.env` already has an
   `ADMIN_API_TOKEN`. Run `sudo -u renar /opt/renar-backend/.local/bin/uv run admin-totp`
   in `/opt/renar-backend`, add `ADMIN_TOTP_SECRET=…` to `.env`,
   `sudo systemctl restart renar-backend`, sign in. From the release
   that hashes the admin password on, `.env` also needs
   `ADMIN_PASSWORD_HASH` (item 29 step 2) before that restart.
3. Both panels: add the operator's public IP to Exempt IPs.
4. Prod, so the Update button works: systemd's `ReadWritePaths` must cover
   `/opt/renar-backend` itself (the update renames `src/`, `alembic/`,
   `pyproject.toml`… and writes `.self-update/`, not only `media`, `logs`,
   `certs`, `.cache`); `systemctl daemon-reload` and restart. Prod stays a
   tarball deploy (no git): the page installs release tarballs. The first
   release with the tarball updater has to be deployed by hand, since 0.20.0
   still carries the git-based one.
5. Build PC: store the publish credentials per README "Build" (renar-frontend)
   for `api.dev.renar.app` (`api.renar.app` is stored): `<host>:api_token`
   and `<host>:admin_path`.
6. One real update on prod across a release that adds a migration; one with
   a deliberately failing migration, from a scratch release on a fork, with
   `UPDATE_RELEASE_URL` pointed at it for the test and restored after. On
   the dev PC (a git checkout, so it follows `origin/master`): one real
   update across a commit that adds a migration, and one forced failure from
   a scratch remote's `master`.

### Tests
- None new; this is configuration. The code is covered by
  `tests/test_admin_login.py`, `test_admin_cli.py`, `test_update_check.py`,
  `test_self_update.py` and `test_admin_update.py`.

### Docs
- None, unless a step differs from README "Setting up admin sign-in" /
  "Updating the server": then fix the README.

### Done when
- [ ] Both panels show the login page, and a live authenticator code signs in.
- [ ] Operator IP in Exempt IPs on both.
- [ ] `uv run build apk --split --publish` uploads to prod with the token.
- [ ] Prod's Update page shows "Up to date" (not Blocked) on the latest release.
- [ ] A real update ends with the green "Updated A → B" banner; a forced migration failure ends "rolled back" with the old version running.

## 29. Switch prod to the hashed admin password and lock `.env` to the service user

**[Pending manual review]** · Area: Admin panel / Security

**Why:** the server now only accepts an Argon2id hash of the admin password
(`ADMIN_PASSWORD_HASH`, made by `uv run admin-password`) and refuses to boot
while a plain `ADMIN_PASSWORD` is in `.env`. The dev PC's `.env` was
converted on 2026-11-15. Prod still runs the old release with the plain
password, and on the VPS nothing restricts `.env` beyond the `renar` user
owning `/opt/renar-backend`.
**Goal:** prod signs in against the hash, a leaked `.env` no longer gives
the password, and `.env` and the Cloudflare credentials file are readable
only by `renar`.

**Status (2026-11-21):** steps 2 and 3 are done. Prod's `.env` has
`ADMIN_PASSWORD_HASH` and no `ADMIN_PASSWORD` (the hash was made during the
0.23.0 deploy on 2026-11-16). `.env` and `cloudflare.ini` are
`renar:renar 600`, and `/root/renar-backups` is `700`. Left: step 1 (sign in
on the dev PC, which needs the owner's password) and step 4 (the owner
first saves the password in KeePass).

### Behaviour
- The release that carries this change will not start on prod until its
  `.env` has `ADMIN_PASSWORD_HASH` and no `ADMIN_PASSWORD`: do step 2 as
  part of that deploy, before the restart.

### Implementation
1. Dev PC: restart `uv run be` and sign in at `<ADMIN_PATH>` with the usual
   password, to confirm the converted `.env` works.
2. VPS, while deploying the release:
   `sudo -u renar HOME=/opt/renar-backend /opt/renar-backend/.local/bin/uv run --no-dev admin-password`,
   paste the printed line (with its single quotes) into `.env`, delete the
   `ADMIN_PASSWORD` line.
3. VPS: `chown renar:renar /opt/renar-backend/.env /opt/renar-backend/.secrets/cloudflare.ini`,
   `chmod 600` both, `chmod 700 /root/renar-backups`,
   `systemctl restart renar-backend`, sign in.
4. Delete `D:\tmp\renar_db_pw.txt` (the prod database password, written
   during the VPS migration) once its value is in a password manager.

### Done when
- [ ] `grep ADMIN_PASSWORD= .env` is empty on the VPS, and sign-in works on
      both hosts.
- [ ] `stat -c '%U:%G %a'` shows `renar:renar 600` for `.env` and
      `cloudflare.ini` on the VPS, and `700` for `/root/renar-backups`.
- [ ] `D:\tmp\renar_db_pw.txt` no longer exists.

## 30. Put the prod admin panel behind Cloudflare Access

**[Blocking for 1.0]** · Area: Admin panel / Security

**Why:** anyone on the internet who learns `ADMIN_PATH` (from browser
history, a screenshot, a log line) reaches the prod sign-in page; only the
password and TOTP code stand between them and the panel. Prod
(`api.renar.app`, Hetzner VPS) already accepts traffic only from
Cloudflare's IP ranges (ufw rules), so Cloudflare can check who someone is
before a request ever reaches the server. The code side is done:
renar-frontend's `--publish` sends an Access service token when one is in
the keyring (README "Build"). What is left is in Cloudflare's dashboard,
which only the operator can do. After item 29.
**Goal:** opening `https://api.renar.app/<ADMIN_PATH>` first shows
Cloudflare's sign-in (a one-time code mailed to the operator's address); only
then does renar's own sign-in page appear. `uv run build apk --split --publish`
keeps uploading to prod without a browser.

### Behaviour
- Cloudflare Zero Trust (free plan, up to 50 users) has one self-hosted
  application "renar admin (prod)": domain `api.renar.app`, path
  `<ADMIN_PATH without the leading slash>` (Access matches the path and
  everything under it), session duration 24 hours.
- Policy 1 "operator", action Allow: include Emails = the operator's own
  address; login method One-time PIN.
- Policy 2 "apk publish", action Service Auth: include Service Token =
  `renar-apk-publish` (created under Access → Service credentials, duration
  1 year).
- Everything outside the admin path (the app API, `/app-releases/latest`, the
  APK download, `/health`, `/robots.txt`, the `/admin` honeypot) is untouched.
- Dev (`api.dev.renar.app`) is out: its DNS record is unproxied (DNS only),
  so Cloudflare never sees that traffic; it keeps `ADMIN_PATH` + password +
  TOTP.

### Out of scope
- Proxying the dev host through Cloudflare.
- Access in front of anything but the admin path.

### Implementation
1. Cloudflare dashboard → Zero Trust: create the team if none exists, keep
   One-time PIN as the login method, create service token
   `renar-apk-publish` (copy the id and secret once; the secret isn't shown
   again), create the application and both policies above. Dashboard only:
   the zone-scoped DNS token can't manage Access, and the work is one-off.
2. Build PC: store the two values with
   `uv run python -c "import keyring; keyring.set_password('renar-backend-admin', 'api.renar.app:cf_access_client_id', '<id>')"`
   and the same for `:cf_access_client_secret`.
3. Check by hand: a private browser window on `https://api.renar.app/<ADMIN_PATH>`
   shows Cloudflare's code prompt; after the code, renar's sign-in; `curl -I`
   without headers gets 302/403; `uv run build apk --split --publish` of a
   test version uploads (then delete that test release from the App Releases
   page).
4. Add a calendar reminder 11 months out to rotate the service token (it
   expires after a year and publishing would then fail with "Cloudflare
   Access blocked the upload").
5. Then do item 31.

### Done when
- [ ] Private window on the prod admin path shows Cloudflare's code prompt
      first (screenshot).
- [ ] `curl -I https://api.renar.app/<ADMIN_PATH>/login` without headers →
      302 or 403.
- [ ] A test `--publish` to prod succeeds with the token, and fails with the
      friendly message with the token removed from the keyring.
- [ ] Rotation reminder set.

## 31. Turn on the Cloudflare Access header check on prod

**[Blocking for 1.0]** · Area: Admin panel / Security

**Why:** after item 30, Cloudflare Access protects prod's admin path, but
allowing only Cloudflare's IP ranges doesn't prove a request went through
*your* zone and its Access policy: anyone with their own Cloudflare account
can point a proxied record at the VPS IP and reach the origin from a
Cloudflare IP, skipping Access. The server can now check the signed header
Access adds (`users/cf_access.py`, see `docs/anti-abuse.md` "Cloudflare
Access in front of the admin path"), but the check is off until its two
settings are in prod's `.env`. After item 30, and after the release with
the check is deployed.
**Goal:** on prod, a request to the admin path without a valid Access token
gets the same 404 an unknown path gets.

### Implementation
1. VPS `.env`: `CF_ACCESS_TEAM_DOMAIN=<team>.cloudflareaccess.com` and
   `CF_ACCESS_AUD=<the application's Audience tag>` (Zero Trust → Access →
   Applications → renar admin (prod) → Overview). Setting only one stops
   the server at boot.
2. `systemctl restart renar-backend`.

### Done when
- [ ] On prod, the admin path works in the browser after the Cloudflare code
      and `--publish` still uploads.
- [ ] A request that reaches the origin without the header gets 404: from
      the VPS itself,
      `curl -k -H "Host: api.renar.app" https://127.0.0.1:8000/<ADMIN_PATH>/login`.

## 39. Name the license version in every mention of the license

**[Blocking for 1.0]** · Area: Docs / Legal

**Why:** `LICENSE` is the PayBack License v2.0 (its second line reads
`Version 2.0`), but the two places that name it leave the version out:
`README.md` line 326 (`[PayBack License (PBL)](LICENSE)`, under "License")
and `CONTRIBUTING.md` line 105 ("This project is licensed under the
[PayBack License (PBL)](LICENSE). …"). PBL v1 and v2 are legally different
licenses, so a public 1.0 that only says "PBL" leaves open which terms
apply. The global rule `~/.claude/memory/reference_license.md` says every
mention of a license names its version, read from the `LICENSE` file's
"Version X.Y" line, as `[PayBack License (PBL) vX.Y](LICENSE)`. Found by
the standards audit (former item 38). `CONTRIBUTORS` already says
"Governed by the PayBack License (PBL) v2.0" and needs no change.
**Goal:** every mention of the license in this repository says "PayBack
License (PBL) v2.0", and a test fails if a mention without the version, or
with a version other than `LICENSE`'s, is ever added.

### Behaviour
- `README.md` "License" section: `[PayBack License (PBL) v2.0](LICENSE)`
  followed by its terms in plain words on the same line: "Free for personal
  and non-commercial use; commercial use needs a revenue-share agreement
  with the founder." (the README layout rule,
  `~/.claude/memory/reference_readme_layout.md` section 17, wants the terms
  beside the link).
- `CONTRIBUTING.md` "License" section: the same link text with `v2.0`; the
  rest of the paragraph stays.
- When `LICENSE` moves to a new version, the test below fails until every
  mention is updated, so the version can never silently go stale.

### Out of scope
- Changing the license itself or copying a newer `LICENSE` from
  `sw\doc\LICENSE` (never read or edit `LICENSE` by hand;
  the rule says it is only ever copied with the shell).
- The README's wider layout (backlog item B33).

### Implementation
1. `README.md`, "License" section (line 326): replace the line with
   `[PayBack License (PBL) v2.0](LICENSE). Free for personal and
   non-commercial use; commercial use needs a revenue-share agreement with
   the founder.`
2. `CONTRIBUTING.md`, "License" section (line 105): change the link text to
   `PayBack License (PBL) v2.0`.
3. `tests/test_license_mentions.py` (new, with the `metadata -c` header and
   a module docstring saying what it guards): read the version from
   `LICENSE`'s `Version X.Y` line with a regex (not a hard-coded `2.0`),
   then scan `README.md`, `CONTRIBUTING.md`, `CONTRIBUTORS` and every
   `docs/*.md` for `PayBack License (PBL)` and assert each occurrence is
   followed by ` v<that version>`.
4. `uv run ruff format` then `uv run ruff check` on the new test file (fix
   by hand, never `--fix`); `metadata -m` on `README.md`,
   `CONTRIBUTING.md`; `metadata -c` on the new test.

### Tests
- `tests/test_license_mentions.py::test_every_license_mention_names_the_license_file_version`:
  passes after steps 1-2, and fails if either file is put back (check once
  by reverting step 1 locally, then restore).
- `tests/test_license_mentions.py::test_license_file_declares_a_version`:
  `LICENSE` has a `Version X.Y` line, so the first test can't pass
  vacuously.
- Full suite with coverage, `uv run pytest -m "not security" --cov`, stays
  at the 100 % gate.

### Docs
- `README.md`, `CONTRIBUTING.md`: as above. Changelog (under `### Changed`):
  "Named the license version (PayBack License v2.0) in the README and the
  contributing guide".

### Done when
- [ ] `README.md` and `CONTRIBUTING.md` both say `PayBack License (PBL) v2.0`.
- [ ] `tests/test_license_mentions.py` passes, and was seen failing with
      the old README line.
- [ ] `uv run ruff check` and `uv run ruff format --check` are clean.
- [ ] The full suite passes with the coverage gate.

## 44. Keep asking for the reload while a self-update waits

**Why:** on 2026-11-23 the first 0.23.0 -> 0.24.0 update on prod rolled
itself back after 120 s with "verify: no new worker started", and the same
update run again two minutes later worked. The updater renames the new
`src/renar_backend` into place and touches `__init__.py` once, right after
(`Updater.touch_reload`, called by `swap`). The reloader (watchfiles) has
to start watching the renamed-in folder first; when the touch comes before
that, it's missed and nothing reloads. Evidence in `renar-backend.log`:
"2 changes detected" and no reload in the failed run, "3 changes detected"
and "WatchFiles detected changes in 'src/renar_backend/__init__.py'" in the
runs that worked (2026-11-11 and the second one on 2026-11-23). The
rollback itself worked: code, dependencies and schema were back on 0.23.0.
**Goal:** a missed touch costs a few seconds, never the update.

### Behaviour
- While the old worker keeps answering, the updater touches
  `src/renar_backend/__init__.py` again every 10 s until a new worker
  starts or the 120 s run out.
- A server that doesn't answer (it's restarting) is not touched again: a
  second reload then would only delay it.
- A server that answers from a new worker, whatever its version, is not
  touched again.
- A failing touch is the same failed step as today, so the update rolls
  back.
- `since` stays the time of the first touch. A worker started by any later
  touch is newer, so the check still holds.
- The rollback's own verify step gets the same, since it waits in the same
  function.

### Out of scope
- The rename-based swap, the 120 s limit and git mode's merge.

### Implementation
1. `src/renar_backend/self_update.py`: add `RETOUCH_SECONDS = 10` next to
   `HEALTH_TIMEOUT_SECONDS`, with a comment giving the race above as the
   reason.
2. `wait_healthy`, branch "the old worker answered"
   (`started is None or started < since`): when `RETOUCH_SECONDS` have
   passed since the last touch (`time.monotonic()`, started at the top of
   the function), call `self.touch_reload(step)` and remember the time.
   Move the one-probe part into a helper if the function goes over 40 code
   lines or complexity 10.
3. `uv run ruff format` and `uv run ruff check` on the edited files (fix by
   hand, never `--fix`), `metadata -m` on each.

### Tests
- `tests/test_self_update_edges.py`, next to
  `test_wait_healthy_ignores_the_old_worker_answering`:
  - the old worker keeps answering for 25 s (fake clock): `touch_reload` is
    called twice, and the step still fails at the limit.
  - a new worker appears after the first re-touch: no more touches, the
    step passes.
  - the server doesn't answer: no touches.
  - the re-touch fails: `StepFailed` with the step's name.
- `tests/test_self_update.py`: an update whose first touch is dropped (patch
  `touch_reload` to skip its first call) ends "ok" and not "rolled_back".
- Full suite with coverage, `uv run pytest -m "not security" --cov`, stays
  at the 100 % gate.

### Docs
- `docs/design-decisions.md`, "Self-update reloads in place; the helper runs
  outside the venv": add the race and the repeated touch.
- `CHANGELOG.md` under `### Fixed`: "The self-update no longer rolls back
  when the server misses the first reload request; it asks again every 10
  seconds".

### Done when
- [ ] The tests above pass, and the dropped-touch one was seen failing on
      the old code.
- [ ] Lint is clean and the full suite passes with the coverage gate.

## 45. Cap the library page size by plan on the server

**Why:** choosing the library page size is a premium setting, but only the
app enforces it: Profile's "Library page size" row is locked for free
accounts, which always ask for 60 (`views/library/page_size.py`,
renar-frontend). `GET /media` (`routers/media.py`, `list_media`) takes
`limit` up to 2000 from anyone, so a script with a free account can make the
server build 2000 full entries per request. Free accounts will be the
majority, and the server has 1 GB of RAM.
**Goal:** one request returns at most 60 entries to a free account and 240
to a premium one, whatever it asks for, and no app version loses entries.

### Behaviour
- Free: at most 60. Premium (`user.is_premium`): at most 240, the largest
  size the app offers. Below the cap, `limit` works as today; without
  `limit` the default stays 60.
- Asking for more than the cap is answered with the capped page, not with
  an error, so older apps and scripts keep working. `limit` above 2000 or
  below 1 stays a 422.
- Every `GET /media` answer carries `X-Page-Size: <entries allowed on this
  page>` (the limit after the cap). It is needed because the app decides
  "there is more" by comparing the number of entries with the size it asked
  for: an app that still believes it is premium and asks for 240 would get
  60 and stop paging, silently hiding the rest of the library.
- The app uses that header for "there is more", and its own size when the
  header is missing (an older server).
- Premium ending between two pages is safe: paging is by `offset`, and the
  app advances it by the entries it received.

### Out of scope
- `GET /media/keys` (deliberately unbounded and light), exports, the diary
  and social lists, which have their own limits.
- The sizes offered in Profile.

### Implementation
1. `src/renar_backend/routers/media.py`: constants `_FREE_PAGE_CAP = 60`
   and `_PREMIUM_PAGE_CAP = 240`, with a comment giving the reason above.
   `_DEFAULT_LIST_LIMIT` stays 60. `list_media` gets a `response: Response`
   parameter, sets `limit = min(limit, cap)` and the header.
2. Add `X-Page-Size` to the CORS `expose_headers` (grep `CORSMiddleware` in
   `main.py`), or the web app can't read it.
3. renar-frontend `api_client.py`: `list_media` returns only the JSON today.
   Add `list_media_page(...) -> tuple[list[dict], int]` (entries and the
   allowed size) sharing its parameter building, and keep `list_media` for
   Home, which asks for 20 at most.
4. renar-frontend `views/library/library_view.py`: `fetch_page` uses
   `list_media_page`; both `has_more` comparisons use the returned size, and
   the offset advances by the entries received (check it does today).
5. `uv run ruff format` and `uv run ruff check` on the edited files (by
   hand, never `--fix`), `metadata -m` on each.

### Tests
- `tests/test_media.py`, next to the limit tests: free asking 61 and 2000
  gets 60 and header 60; asking 10 gets 10 and header 10; premium asking
  240 gets 240 and 2000 gets 240; lapsed premium is free; 2001 and 0 stay
  422; paging a 130-entry library through capped pages yields every entry
  once. Existing tests that list more than 60 entries in one call (grep
  `"limit"` in `tests/`) are adjusted to page.
- renar-frontend `tests/test_api_client.py`: the header is read, and a
  missing header falls back to the asked size. Library view tests: a page
  shorter than asked but equal to the header keeps paging.
- renar-frontend `tests/integration/test_api_live.py`: a free account asking
  240 pages through its whole library against the real server.
- Both full suites, with the backend's coverage gate.

### Docs
- Backend `README.md` (`GET /media` line) and `docs/design-decisions.md`:
  the caps, the header and why it isn't an error. Frontend
  `docs/design-decisions.md`, "Library page size is a premium preference
  kept on the device": the server enforces the cap. Changelogs, under
  `### Changed`: "`GET /media` returns at most 60 entries per request to
  free accounts and 240 to premium ones" and "The library keeps loading
  when the server gives smaller pages than asked for".

### Done when
- [ ] A free account asking for 2000 gets 60 and the header.
- [ ] The app shows a whole 130-entry library for a free account and for one
      whose premium has just ended.
- [ ] Both suites pass.

## 46. Store admin accounts and grant them from the server shell

**Why:** the panel has one shared login in `.env` (`ADMIN_USERNAME`,
`ADMIN_PASSWORD_HASH`, `ADMIN_TOTP_SECRET`, checked in
`users/admin_session.py`). It can't give a second person access, take it
away from one person, or tell from the logs who did what. Admin becomes a
role on ordinary renar accounts. First of items 46 to 50, which replace that
login; then come the phone app's sign-in (51) and the app (52, 53). This
item adds the storage and the commands; nothing signs in with them yet.
**Goal:** `uv run admin-grant <username> admin|moderator` on the server
gives an account a role, `uv run admin-revoke <username>` takes it away, and
`uv run admin-list` shows who has one.

### Behaviour
- Roles: `admin` (everything) and `moderator` (item 49). One per account at
  most; none means an ordinary user. Granting the same role again says so;
  granting the other one changes it.
- Each command refuses, with a one-line reason and exit code 1: an unknown
  username, a banned account, one pending deletion, and (revoke, or admin to
  moderator) the last `admin`.
- Deleting an account deletes its role. Deleting the last `admin` account is
  refused, in the app and in the panel, with a message saying to grant
  another admin first.
- The authenticator secret is stored encrypted (AES-256-GCM, the user id as
  associated data so a row can't be copied onto another account). The key is
  a 32-byte file outside the database, so a database dump alone can't make
  codes: `ADMIN_KEY_FILE`, default `admin.key` next to `.env`, created on
  first use with mode 0600. A missing key while encrypted secrets exist is
  an error naming the file, never a silently created new key.

### Out of scope
- Any change to sign-in. Granting roles from the panel.

### Implementation
1. `models.py`: `AdminAccount` (`admin_accounts`): `user_id` primary key and
   foreign key to `users` (cascade), `role` (checked text),
   `totp_secret_enc` (nullable bytes, nonce first), `totp_version` (int, 0),
   `totp_last_step` (nullable bigint: the replay guard, stored so a restart
   doesn't forget it), `granted_at`. Every column depends on `user_id` only,
   so it is BCNF; add it to `tests/test_normalization.py`.
2. Alembic migration for it, with a working downgrade.
3. New `users/admin_crypto.py`: load or create the key, encrypt, decrypt
   (`cryptography`, already installed for Cloudflare Access's RS256).
4. New `users/admin_accounts.py`: grant, revoke, list, "is the last admin",
   raising one exception type with the reason; log each change at WARNING
   with the target username.
5. `admin_cli.py` + `[project.scripts]`: the three commands, thin over 4.
6. Account deletion (`DELETE /auth/me` and the panel's delete): the
   last-admin refusal. Grep every caller of the deletion helpers first.
7. `config.py` and `.env.example`: `ADMIN_KEY_FILE`; `.gitignore`:
   `admin.key`. The self-updater must leave the file alone: add it to the
   kept-files test in `tests/test_self_update.py`. Because 0.24.0 rejects
   unknown `.env` keys, nobody should set the variable before updating: say
   so in the changelog.
8. Lint, `metadata -c` on new files, `-m` on edited ones.

### Tests
- New `tests/test_admin_accounts.py`: each command's success and each
  refusal; role change; cascade; last-admin refusals including two
  concurrent revokes of the last two admins (one must fail; lock the rows).
- New `tests/test_admin_crypto.py`: round trip, another user id refused,
  tampered bytes refused, key created once with 0600 (POSIX), missing key
  with secrets present refused.
- `tests/test_migrations.py` covers up and down; `tests/test_admin_cli.py`
  the entry points. Full suite with coverage.

### Docs
- `README.md` "Setting up admin sign-in", `docs/design-decisions.md` (roles
  on accounts, key outside the database). Changelog, `### Added`: "Admin and
  moderator roles on accounts (`uv run admin-grant`, `admin-revoke`,
  `admin-list`); the panel doesn't use them yet".

### Done when
- [ ] The three commands work on the dev server and refuse what they should.
- [ ] A dump of the database holds no readable authenticator secret.
- [ ] The suite passes with the coverage gate.

## 47. Sign in to the admin panel with a renar account

**Why:** after item 46 accounts can have a role, but the panel still only
knows the shared `.env` login. During this item both work, so nobody is
locked out; item 50 removes the shared one.
**Goal:** an admin signs in with their own renar username, password and
authenticator code, after enrolling the authenticator once.

### Behaviour
- The sign-in page stays as it is (username, password, code). The username
  is tried as an account with a role; if it isn't one, as the `.env` login.
- An account without an authenticator signs in with username and password
  only and lands on "Set up your authenticator" (QR, the secret as text, a
  code field). It can reach nothing else until a correct code is entered.
- Revoked, banned and pending-deletion accounts can't sign in. Every refusal
  shows the same "Wrong username, password or code." and takes the same
  time (always verify a password hash, a dummy one when there's no account).
- Strikes, backoff and Exempt IPs behave as today. A used code's time step
  is refused again, also after a restart (`totp_last_step`, updated under a
  row lock).
- Sessions last 8 hours. The cookie holds the account id and a fingerprint
  of role, `totp_version`, password hash and secret key, so a revoke, role
  change, re-enrolment or password change ends that account's sessions on
  the next request.
- `uv run admin-reset-totp <username>` clears the authenticator (lost
  phone): the account enrols again at the next sign-in.
- The panel's logs and stored `created_by`-like fields show the account's
  username.

### Out of scope
- Recovery codes (48), what a moderator may see (49), changing how users
  sign in to the app.

### Implementation
1. `users/admin_session.py`: split first, it would pass 200 lines: keep
   cookies in it, move credential checks to a new `users/admin_login.py`.
   `read_session` takes a database session and returns a small `AdminUser`
   (id or None for the `.env` login, username, role, how it signed in).
2. `users/auth.py`: `require_admin` depends on `get_db` and returns
   `AdminUser`. Every admin page uses `admin_user: str`; grep
   `_require_admin` in `routers/admin/` and update each call site, reading
   `.username` where the name is stored or logged.
   `require_admin_or_api_token` keeps `"api-token"` as the username.
3. `routers/admin/login.py`: the new flow; new `routers/admin/enrol.py` for
   the QR page (reuse the QR code of `admin-totp` in `admin_cli.py`).
4. `admin_cli.py`: `admin-reset-totp`.
5. Lint, headers.

### Tests
- `tests/test_admin_login.py`: every Behaviour line: both logins, enrolment
  (wrong code, right code, nothing else reachable before it), replay across
  a restart, two sign-ins with the same code at once (one wins), revoked,
  banned, role changed, password changed, `.env` login unaffected.
- `tests/test_admin_render.py`: the enrolment page, light and dark.
- `tests/test_security.py`: an app token is not an admin session, and the
  reverse. Full suite with coverage; `-m security`.

### Docs
- `README.md` "Setting up admin sign-in", `docs/anti-abuse.md`,
  `docs/design-decisions.md` "Admin session". Changelog, `### Added`: "The
  admin panel accepts renar accounts with an admin role, each with its own
  authenticator".

### Done when
- [ ] On dev, an account granted `admin` enrols, signs in and is signed out
      at once by `admin-revoke`.
- [ ] The suite passes with the coverage gate.

## 48. Recovery codes for admin accounts

**Why:** after item 47 a lost phone locks an admin out until someone runs
`admin-reset-totp` over SSH. After item 47.
**Goal:** an admin with a lost authenticator signs in with a one-time
recovery code.

### Behaviour
- Enrolment ends by showing ten codes once (`xxxx-xxxx-xxxx`, 60 random bits
  each), with "I saved them" before going on.
- The code field on the sign-in page takes a recovery code too. A used code
  never works again; signing in with one logs a WARNING and shows how many
  are left.
- "New recovery codes" in the panel (asks for a current authenticator code)
  replaces all of them. `admin-reset-totp` and `admin-revoke` delete them.
- Wrong recovery codes count as failed sign-ins (strikes).

### Out of scope
- E-mailing codes or any reset without one of the two factors.

### Implementation
1. `models.py` + migration: `AdminRecoveryCode` (`id`, `user_id` foreign key
   to `admin_accounts` with cascade, `code_hash` BLAKE3, unique with
   `user_id`, `used_at`). BLAKE3 is enough because the codes are random, not
   chosen by people.
2. `users/admin_login.py`: accept them, marking one used with
   `UPDATE … WHERE used_at IS NULL` so two requests can't share it.
3. `routers/admin/enrol.py`: show them; a "Security" page with the count and
   "New recovery codes".

### Tests
- `tests/test_admin_login.py`: works once; two at once, one wins; wrong code
  strikes; replaced and deleted codes refused; the count shown.
- `tests/test_normalization.py`, migrations, render test; full suite.

### Docs
- `README.md`, `docs/design-decisions.md`. Changelog, `### Added`: "Recovery
  codes for admin accounts".

### Done when
- [ ] A recovery code signs in once on dev and is refused the second time.
- [ ] The suite passes with the coverage gate.

## 49. Limit what moderators can open in the panel

**Why:** item 46 adds the `moderator` role, but every page still asks only
for "an admin". After item 47; until it's done, granting `moderator` gives
full access, so don't grant it.
**Goal:** a moderator sees only Moderation, Reports, Moderation Decisions
and Users; everything else is hidden and refused.

### Behaviour
- Moderator: the pages in `routers/admin/` `moderation`, `reports`,
  `decisions`, `account_moderation` and `users`, except: resetting a user's
  password, changing e-mail, granting premium, hard-deleting an account, and
  any action on an account that has a role.
- Admin: everything.
- A refused page answers 403 with a page saying it's admins only. The
  dashboard and navigation don't show what can't be opened.
- A new admin route with no role rule fails a test, so a page can't be open
  by accident. Default: admins only.

### Out of scope
- Finer permissions than the two roles.

### Implementation
1. `users/auth.py`: `require_role("admin")` and `require_role("moderator")`
   (admins pass both), built on `require_admin`.
2. Each `routers/admin/*.py`: use the right one; `dashboard.py` and
   `_html.py`: hide links by role.
3. `routers/admin/users.py`: list every POST, mark each per the Behaviour.

### Tests
- New `tests/test_admin_roles.py`: walks every route under `ADMIN_PATH` as
  admin, moderator and signed out against an explicit table; a route missing
  from the table fails. A moderator acting on an admin account is refused.
- `tests/test_admin_render.py`: the moderator's dashboard. Full suite.

### Docs
- `README.md`, `docs/design-decisions.md`. Changelog, `### Added`:
  "Moderators can open only the moderation and user pages".

### Done when
- [ ] The route table test covers every admin route.
- [ ] The suite passes with the coverage gate.

## 50. Remove the shared admin login from `.env`

**Why:** with items 46 to 49 done, the shared login is one more way in that
can't be revoked per person. After item 48, and after the owner has signed
in with their own account on both hosts. Do it together with checking items
27 and 29, which describe the shared login.
**Goal:** `.env` holds no admin login; only accounts with a role get in.

### Behaviour
- Boot refuses `ADMIN_USERNAME`, `ADMIN_PASSWORD_HASH` or
  `ADMIN_TOTP_SECRET` in `.env`, saying to run `admin-grant` and delete
  them, the way a leftover `ADMIN_PASSWORD` is refused today.
- Boot also refuses to continue when no account is `admin` and one of the
  three was set, so an update can't lock the owner out: grant first.
- With no admin account at all, the panel answers 503 naming `admin-grant`.
- `ADMIN_API_TOKEN` stays, for scripts such as the APK upload.

### Implementation
1. `config.py`: the three become refused leftovers; `users/admin_login.py`,
   `admin_session.py`, `auth.py`: remove the `.env` path and
   `admin_configured`'s old meaning.
2. `admin_cli.py`: remove `admin-totp` and `admin-password` and their script
   entries; `.env.example`, `README.md`.
3. Prod: this release removes `.env` keys, so it needs the same one-restart
   swap as 0.23.0 (grant the account first, then delete the keys and install
   the release in one go), not the Update button.

### Tests
- `tests/test_config.py`: each leftover refused with its message.
- `tests/test_admin_login.py`, `test_admin_cli.py`: the old path's tests go,
  the 503 stays. `tests/integration/conftest.py` and `_test_server.py`: the
  test server grants an account instead of setting `.env`; update
  renar-frontend's tests that sign in to the panel (grep `ADMIN_USERNAME`).

### Docs
- `README.md`, `docs/design-decisions.md`, `docs/anti-abuse.md`; items 27
  and 29 of this file. Changelog, `### Removed`, marked breaking.

### Done when
- [ ] Both hosts run without the three keys and the owner signs in.
- [ ] Both suites pass.

## 51. Pair a phone with an admin account

**Why:** the owner wants to open the panel from the phone with the sign-in
saved. Today that takes username, password and code every 8 hours.
Items 46 to 50 decide who may enter; this one adds how a phone proves it's
that person's, without a saved password: each phone has its own key, and any
phone can be cut off alone. The app itself is items 52 and 53. After item
47; best after 50, so pairing is never tied to the shared login.
**Goal:** from the panel an admin pairs a phone by scanning a QR code, sees
the paired phones and can remove one; a paired phone gets a panel session by
signing a challenge with its own key.

### Behaviour
- "Phones" page: name, paired on, last used, Remove. "Pair a phone" asks for
  a current authenticator code, then shows a QR valid for 5 minutes and one
  use, holding the panel's address and a 128-bit pairing code.
- The phone sends the pairing code, its name and its public key (P-256). The
  key was made inside the phone's secure hardware and never leaves it.
- To sign in, the phone asks for a challenge (32 random bytes, 60 seconds,
  one use), signs it together with the host name and the phone's id, and
  gets the same 8-hour session cookie as a normal sign-in. The host name is
  signed so a fake server can't relay the challenge.
- A phone's session can do all its role can, except pair phones, change the
  authenticator or recovery codes: those need password + code.
- Removing a phone ends its sessions at once. Revoking the role, banning or
  deleting the account, or changing its password removes all its phones.
  Re-enrolling the authenticator keeps them.
- At most 5 phones per account. Wrong codes and signatures count as failed
  sign-ins, with the same answer whatever was wrong.
- Pairing and each new phone sign-in are logged with account and phone name;
  the dashboard shows "New phone paired" for 7 days.
- Behind Cloudflare Access (item 30) the phone needs a way past Cloudflare's
  e-mail code: a service token of its own, `renar-admin-phone`, in a second
  Service Auth policy, with `CF_ACCESS_PHONE_CLIENT_ID` and
  `CF_ACCESS_PHONE_CLIENT_SECRET` in `.env`, put in the QR when both are set.
  It only opens Cloudflare's door; the phone's own key is still needed.

### Out of scope
- The app; pairing for ordinary users; passkeys in the browser.

### Implementation
1. `models.py` + migration: `AdminDevice` (`id`, `user_id` foreign key to
   `admin_accounts` with cascade, `name`, `public_key`, `created_at`,
   `last_used_at`). Removing deletes the row.
2. New `users/admin_devices.py`: pairing codes and challenges in memory (one
   worker; a restart only means scanning again), verification with
   `cryptography`, all bounded in size and age.
3. `users/admin_session.py`: the cookie carries the device id and how the
   session started; a missing device ends it. `AdminUser` gets
   `strong: bool` (password + code); `require_strong` guards the excluded
   actions.
4. New `routers/admin/devices.py`: the page, `POST devices/pair`,
   `POST devices/challenge`, `POST devices/session` (JSON). They're under
   `ADMIN_PATH`, so Cloudflare Access covers them.
5. `config.py`, `.env.example`: the two optional keys, both or neither.

### Tests
- New `tests/test_admin_devices.py`: pair and sign in; code expired, used
  twice, two phones at once; challenge expired, reused, for another phone,
  signed for another host, wrong key, malformed key; removed phone, revoked
  role, banned account, changed password; phone session refused on each
  excluded action; the limit of 5; strikes; nothing secret in the logs.
- `tests/test_fuzz.py`: the three JSON routes. Normalization, migrations,
  render (light and dark), the role table of item 49. Full suite with
  coverage; `-m security`.

### Docs
- `README.md`, `docs/anti-abuse.md`, `docs/design-decisions.md` (why a key
  per phone and not a long session or a saved password); item 30 (the second
  policy). Changelog, `### Added`: "Pair a phone with an admin account".

### Done when
- [ ] A test client pairs, signs in and is cut off by Remove.
- [ ] The suite passes with the coverage gate.

## 52. Build the Android admin app

**Why:** the owner wants to manage the server from the phone with the
sign-in saved, at any time. The panel's pages already work at phone width,
so the app shows them instead of building every page again; what it adds is
the saved sign-in from item 51. It's separate from the renar app so that
nothing about the panel ships to users. After item 51.
**Goal:** open the app, touch the fingerprint sensor, and the panel is
there, signed in.

### Behaviour
- First start: "Scan the code from the panel's Phones page". It makes its
  key, pairs, and opens the panel. A failed pairing says why and lets one
  scan again.
- Every later start: fingerprint, face or the phone's screen lock, then the
  panel. When the 8-hour session ends while open, it asks again and returns
  to the same page.
- Leaving the app for more than 5 minutes locks it. A lock clears the
  session cookie.
- Several servers (prod and dev) can be paired; a switch at the top shows
  which one is open, in a different colour for dev, so a change never lands
  on the wrong one.
- A removed phone sees "This phone was removed. Pair it again". A new
  fingerprint enrolled on the phone invalidates the key (Android's own
  rule), and asks to pair again.
- No network, server down and certificate errors each get their own message
  with Retry; a certificate error can never be skipped.
- Only the paired server's `ADMIN_PATH` opens inside; any other link opens
  in the browser. File upload (App Releases) and downloads work.
- Back goes to the previous page, then asks before closing. Light and dark
  follow the phone. English and Spanish.
- The screen isn't shown in screenshots or the recent-apps list, and nothing
  is included in Android backups.
- About: name, version and build, author, Breren with its original logo,
  license, links.

### Out of scope
- iOS, a store listing, push notifications, native versions of the pages.

### Implementation
1. Kotlin, no cross-platform toolkit: the secure key store, biometric prompt
   and web view are Android's own, and the app has no interface of its own
   to share. There is no approved source layout for Kotlin yet: research one
   per the source-organisation rule, propose it with AskUserQuestion, and
   save the approved one before writing code.
2. New repo `renar-admin` next to `renar-backend` (branch `main`; LICENSE,
   CHANGELOG, CONTRIBUTING, README, CONTRIBUTORS, TODO, BACKLOG per the
   new-repo rules; remotes created at the first push, asking for the
   visibility). Application id `com.breren.renar.admin`, minimum Android 9.
3. `keys`: P-256 key in the Android Keystore (StrongBox when there is one),
   user authentication required, invalidated by new biometrics.
4. `pairing` (QR with ML Kit's bundled scanner, so no Google service is
   asked), `session` (challenge, sign, cookie), `servers` (the list, in
   encrypted storage), `panel` (the web view with the rules above), `lock`,
   `about`.
5. The web view: JavaScript on (the panel uses it), file access, content
   access and mixed content off, no JavaScript bridge, Cloudflare's headers
   only sent to the paired host.
6. Structured logging, with nothing secret in it; ktlint and detekt with the
   clean-code numbers.

### Tests
- Unit: pairing data, the signed bytes against the backend's test vector,
  which links stay inside, lock timing, each error message.
- Instrumented on the emulator: pairing and sign-in against the backend's
  test server, removed phone, expired session, rotation, process death, back
  button, light and dark screenshots with reviewed baselines, both languages.
- Security: the manifest (no backup, only the main screen exported), no
  cleartext, no secret in logcat.
- By hand on the owner's phone: real fingerprint, real prod panel.

### Docs
- The new repo's README (pairing, removing a phone) and design decisions;
  backend `README.md`: a line pointing at the app.

### Done when
- [ ] On a real phone: pair once, close, open with the fingerprint, change a
      setting on dev, remove the phone in the panel and see it locked out.
- [ ] All test groups pass.

## 53. Release and update the Android admin app

**Why:** item 52 builds the app; without releases each change needs a cable.
After item 52.
**Goal:** a version tag produces a signed APK on the three forges, and the
app installs new versions itself after checking them.

### Behaviour
- The app looks for a newer release on GitHub and then GitLab when opened
  and from About, as the in-app updater rule describes: signature
  (minisign) and BLAKE3 are checked before installing, and a failed check
  says so and installs nothing.
- Files are `renar-admin-<version>-android-universal-portable.apk` (no
  installer exists apart from the APK itself), each with `.b3` and
  `.minisig`.
- If the repo is private, anonymous update checks can't work; then the
  backend serves the APK to paired phones the way it serves the renar app's
  updates (`routers/admin/app_releases.py`). Choose by the visibility the
  owner picks in item 52.

### Implementation
1. A new signing keystore and minisign key, kept as the release-key rule
   says (`~/.release-keys`, backup in the owner's KeePass); the public keys
   in the README and in the app.
2. The updater module and the tag-driven draft release per the build-matrix
   rule.

### Tests
- Unit: version comparison, wrong signature, wrong checksum, truncated
  download, no network, older version offered (refused).
- On the emulator: version N updates itself to N+1.

### Docs
- README (download, keys), changelog of the new repo.

### Done when
- [ ] Version N on the owner's phone updates itself to N+1.
- [ ] The release is on the three forges with its `.b3` and `.minisig`.

## 54. Let the certificate renewal restart the backend

**Why:** on prod `certbot-renar.service` has ended in failure every night since at least 2026-11-10. The renewal
itself works ("not yet due"), but its last step, `ExecStartPost=/bin/systemctl restart renar-backend`, runs as
`User=renar`, who may not restart services ("Access denied", status 4). Two things are wrong: a failed unit every
day hides a real failure, and after the next renewal (due about 8 January 2027; the certificate ends on
7 February 2027) the backend keeps serving the old one until something else restarts it. As written it would also
restart the backend every night even when nothing was renewed.
**Goal:** the unit succeeds every night, and the backend restarts only on a night it got a new certificate.

### Behaviour
- Nothing renewed: no restart, the unit succeeds.
- Renewed: the backend restarts once and serves the new certificate.
- The renewal fails: the unit fails and the backend keeps running.

### Out of scope
- Who issues the certificate and the DNS method.

### Implementation
1. New `scripts/deploy/certbot-renar.service` in the repo: the unit as it is on prod
   (`/etc/systemd/system/certbot-renar.service`), so it stops living only on the server. `ExecStart` gets
   `--deploy-hook "touch /opt/renar-backend/certs/renewed"` (certbot runs it only after a renewal), and
   `ExecStartPost=` becomes
   `+/bin/sh -c 'if [ -e /opt/renar-backend/certs/renewed ]; then rm /opt/renar-backend/certs/renewed && systemctl restart renar-backend; fi'`.
   The `+` runs that one step as root while the renewal stays with `renar`.
2. Copy it to prod, `systemctl daemon-reload`, `systemctl reset-failed certbot-renar.service`.
3. `docs/design-decisions.md`, the certificate section (about line 1235): where the unit lives and why the restart
   step needs the `+`.

### Tests
- `tests/test_deploy_units.py` (new): the unit file keeps `User=renar`, its restart step starts with `+` and only
  runs when the marker exists.
- On prod: `systemctl start certbot-renar.service` ends in success and the backend's start time doesn't change;
  with the marker created by hand it restarts once and the marker is gone.

### Docs
- Step 3. Changelog: "Fixed: a renewed certificate was not picked up until the next restart".

### Done when
- [ ] Both prod checks above, with `systemctl status` output.
- [ ] The whole suite passes.

## 55. Remove old test leftovers and keep new ones from piling up

**Why:** a test run that is killed skips its clean-up. The dev database has 15 old `renar_test_*` schemas, and the
Temp folder has about 1,500 `renar-tests-*` and several hundred `renar-itest-*` entries (2026-11-24). A failed start
of the live test server in `tests/integration/conftest.py` also leaves its log open and on disk.
**Goal:** the old ones are gone, and each run removes what killed runs left.

### Behaviour
- Starting the suite drops `renar_test_*` and `renar_itest_*` schemas and removes `renar-tests-*` and `renar-itest-*`
  Temp entries that belong to no running test process.
- A run in progress in another window is never touched.
- No other schema or file is touched. A removal that fails is logged and never fails a test.

### Out of scope
- `tmp*` entries in Temp, which other programs also make.
- The frontend's fixtures (frontend item 47).

### Implementation
1. New `src/renar_backend/_test_leftovers.py` (next to `_test_server.py`, never imported by the app). A run owns a
   Postgres advisory lock keyed on its schema name, held on one open connection for as long as the process lives;
   Postgres lets go of it when the process dies, however it dies. `take(schema)` holds it, `sweep()` drops each
   matching schema whose lock it can get. Names must match `^renar_i?test_[0-9a-f]{8}$`.
2. Temp folders are swept by age (over a day) and skipped when Windows says they're in use.
3. `tests/conftest.py` and `_test_server.py`: take the lock before creating the schema, then sweep. Under xdist only
   one worker sweeps (the lock of the sweep itself, `pg_try_advisory_lock`).
4. `tests/integration/conftest.py` `live_server`: start, yield and stop in one `try`/`finally`, so a failed start
   stops the process and deletes its log too.
5. Run it once: the 15 schemas and the old entries go. Print the list before dropping. Schemas made before this item
   have no lock, so make sure no test run is open first.
6. `ruff format` and `ruff check` by hand, `metadata -c` on the new file, `metadata -m` on the rest.

### Tests
- `tests/test_test_leftovers.py` (new), real database: a schema with no owner goes; one whose owner lives stays; one
  whose owner process was killed goes; a schema with another name stays; two sweeps at once don't fail; a young or
  open folder stays, an old one goes.
- `tests/integration/`: a server that fails to start leaves no process and no log.

### Docs
- `README.md` tests section: one line. Changelog: none (tests only).

### Done when
- [ ] `select nspname from pg_namespace where nspname like 'renar_%test_%'` is empty after a run, and after a killed
      run followed by a normal one.
- [ ] The whole suite passes.

## 56. Replace the Cloudflare Global API key with a limited token

**Why:** the Cloudflare Global API key was printed in a local chat transcript in November 2026. It opens the whole
account (domains, Access, Turnstile, Pages), can't be limited, and is used where a small token would do. It left
nowhere else that is known, but a key that was shown should be replaced.
**Goal:** the old key no longer works, and deploys and settings changes use tokens that can only do that job.

### Behaviour
- One token deploys the `renar-site` Pages project. One manages the Turnstile widgets. Access changes (items 30 and
  31) get theirs when done. DNS keeps the limited token it has.
- The tokens are only in the sealed memory files, never in a repo, a command line or a log.

### Out of scope
- Other Cloudflare products and accounts.

### Implementation
1. The owner creates the tokens in the Cloudflare dashboard (My Profile → API Tokens): "Cloudflare Pages: Edit" and
   "Turnstile: Edit", on this account only, with an end date a year away.
2. Save them in `~/.claude/memory/` as a sealed file (`bin/secrets.py seal`), and change the global-key memory to say
   it is only for what no token can do.
3. Check each with a harmless call: `GET /user/tokens/verify`, list the Pages projects, list the widgets.
4. Grep scripts and notes on the PC and on prod for uses of the global key and move them to a token.
5. Only then, the owner rolls the Global API key in the dashboard, and the sealed file gets the new one or none.
6. Delete the printed key from the local transcript, or the transcript.

### Tests
- None: no code. The checks in step 3 stand in.

### Docs
- `README.md` deploy section, where it names how the legal site is deployed.

### Done when
- [ ] The old key gets a 4xx from `GET /user`.
- [ ] A legal-site deploy works with the Pages token.
- [ ] `gitleaks` finds nothing in either repo.

## 57. Tell users about the new legal texts

**Why:** new Terms and a new privacy policy went live on 2026-11-23 (<https://renar.app/terms/> and `/privacy/`). Both
say users are told about material changes; the privacy policy says in the app or by e-mail, before they take effect.
Nobody was told: people who signed up before that day were never asked or informed.
**Goal:** everyone who had an account before that day has been told in the app and by e-mail, with the links.

### Behaviour
- One in-app notification per account created before the texts' date, in the account's language: what changed in a
  sentence, links to both texts, and from when the new texts apply to them. That day is 30 days after the notice,
  unless the Terms' "Changes to these Terms" section names another period, which then wins.
- The same by e-mail to confirmed addresses.
- Each account is told once, also if the task runs again or stops half-way.
- Accounts asked to be deleted get the e-mail too; banned ones don't get the in-app notice.
- It is started by hand, never by a deploy.

### Out of scope
- Asking people to accept again.
- A general announcements screen.

### Implementation
1. Read "Changes to these Terms" (`docs/terms-of-service.md`, about line 223) and "Changes to this policy"
   (`docs/privacy-policy.md`, about line 268), and write the notice to fit them. Show the text to the owner before
   anything is sent.
2. A migration: `legal_notices` (user, document date, sent at; unique on user and document date), BCNF.
3. A service function that picks accounts without a row and sends in batches through the existing notification and
   e-mail code (`social/`, the Brevo sender), recording each one as it is sent. A failed e-mail is logged and tried
   again on the next run.
4. An admin action with the count and a preview, then the send, as the other tasks are (`task_runs.py`).
5. The notice in every language the backend has.
6. `ruff format` and `ruff check` by hand, `metadata -m` on each edited file. Deploying it and pressing send need the
   owner's yes each time.

### Tests
- Accounts before and after the date; run twice; stopped in the middle; a failing e-mail; unconfirmed, banned and
  to-be-deleted accounts; every language has the text; the admin action needs an admin; the migration up and down.

### Docs
- `docs/design-decisions.md`; `docs/privacy-policy.md` if the log of notices isn't covered by its retention list.
  Changelog (Added): "Users are told in the app and by e-mail when the legal texts change".

### Done when
- [ ] The owner approved the text.
- [ ] On prod, accounts created before the date without a row: zero, after the owner's send.
- [ ] The whole suite passes.

## 58. Record when a title's status changed

**[Blocking for 1.0]** · Area: Watch history

**Why:** `media_items.status` (`want_to_watch`, `watching`, `paused`, `completed`, `dropped`) keeps only its current
value. When a title was started, paused, dropped or picked up again is overwritten and lost. `updated_at` is no help:
it moves on every favorite, note or grade. Every day without this is history that can't be recovered.
**Goal:** every status a title has had is kept with the moment it got it, is returned by
`GET /media/{id}/status-history`, and is in the data export.

### Behaviour
- Adding a title records its first status. Each change adds one row; setting the same status again adds none.
- Changes made by the server count too: `resolve_status` completing a show on its last episode,
  `refresh_title_entries` after a show ends or returns, a new episode moving a finished show back to `watching`.
- Entries that exist when the migration runs get one row with their current status and an empty date, meaning "since
  before this was recorded". `created_at` is not used: it is when the title was added, not when it got that status.
- An import doesn't invent dates: a status it sets has an empty date, unless the file says when. A Renar export does.
- Deleting the entry or the account deletes its rows. Merging two titles keeps the surviving entry's rows.
- `GET /media/{id}/status-history` answers `[{status, changed_at}]`, newest first, the dateless row last. Owner only:
  another user's entry is a 404, like the other `/media/{id}` routes. At most 200 rows (`limit`, `offset`).

### Out of scope
- A screen for it, and statistics from it.
- Editing a status date by hand.
- Saying whether a person or the server made the change.

### Implementation
1. `src/renar_backend/models.py`: `StatusChange`, table `status_changes`: `id`, `media_item_id` (foreign key
   `media_items.id`, `ondelete="CASCADE"`), `status` (the existing `WatchStatus` enum type, reused), `changed_at`
   (timestamptz, nullable), index on (`media_item_id`, `changed_at`). The previous status isn't stored: it is the row
   before, and a copy would break BCNF. `LibraryEntry.status_changes` relationship with `cascade="all,
   delete-orphan"` and `passive_deletes=True`.
2. `src/renar_backend/db_triggers.py`: `STATUS_HISTORY_TRIGGER_SQL` and its teardown: after INSERT on `media_items`,
   and after UPDATE when `OLD.status IS DISTINCT FROM NEW.status`, insert a row with `clock_timestamp()`. A trigger
   and not Python calls, because about ten places write the status and a later one would be forgotten (same reason as
   `total_watch_minutes`). `clock_timestamp()` and not `now()`, so two changes in one transaction keep their order.
3. `models.py`, with the other `event.listen(...)` lines: attach it to `StatusChange.__table__`, which is created
   after `media_items`.
4. `alembic/versions/`: one revision after the current head with the table, a frozen copy of the trigger SQL
   (migrations never import the app) and the backfill row per entry; `downgrade` drops the trigger, then the table.
5. `src/renar_backend/catalog/status_history.py` (new, with header and named logger): `date_latest_status(db, item_id,
   when)` sets `changed_at` of the entry's newest row (highest `id`); `replace_history(db, item_id, rows)` for the
   Renar import.
6. `src/renar_backend/users/tvtime_import.py`: after each flush that creates an entry or changes its status
   (`_upsert_library_entry`, `_reconcile_movie_entry`'s caller, the two `caught_up_status` writes, the specials
   fallback), call `date_latest_status(..., None)`.
7. `src/renar_backend/users/export_library.py` (`_watches`): add `status_history`.
   `src/renar_backend/users/renar_import.py` (`_import_library`): for a new entry, `replace_history` with the file's
   rows (unknown statuses and unreadable dates skipped and logged); a file without the key leaves one dateless row.
   An entry the user already has keeps its own history.
8. `src/renar_backend/schemas.py`: `StatusChangeOut`. `src/renar_backend/routers/media.py`: the endpoint, with its
   `response_model`, ordered by `id` descending (the dateless row is always the oldest).
9. `uv run ruff format` and `uv run ruff check` (by hand, never `--fix`) on the edited files, `metadata -m` on each
   (`-c` on the new one).

### Tests
- `tests/test_status_history.py` (new): create; each status to each other; same status twice; show completed by its
  last episode; show revived; delete; account deletion; title merge; another user's entry (404); unknown entry (404);
  signed out (401); paging; a bulk SQL `UPDATE` of the status is recorded too.
- `tests/test_migrations.py` passes (create_all and `upgrade head` end in the same triggers). A migration test with
  data: existing entries get exactly one dateless row, and down then up again works.
- `tests/test_tvtime_run_edges.py`, `tests/test_renar_import.py`: no invented dates; round trip of an export with
  three changes; a file without the key; unreadable rows.
- `tests/test_export_contents.py`, `tests/test_response_models.py`, `tests/test_normalization.py` (`status_changes.status`
  has the same name as `media_items.status`: register it as a different fact, the status at a past moment),
  `tests/test_fuzz.py` (the route's parameters), `tests/test_property.py`: for any sequence of statuses, the history
  is that sequence without consecutive repeats.

### Docs
- `README.md` (API list), `docs/design-decisions.md` (why a trigger, why dates can be empty),
  `docs/data-safety-audit.md`, `docs/privacy-policy.md` and `docs/politica-de-privacidad.es.md` (library data:
  "and when each status changed"). Changelog (Added): "Every status change of a title is recorded with its date".

### Done when
- [ ] Watching, dropping and resuming a title gives three dated rows through the API.
- [ ] A TV Time import of a real export adds no dated row.
- [ ] An export imported into a fresh account gives the same history.
- [ ] The whole suite passes, with the coverage gate.

## 59. Save the local time of each watch and use it in stats

**[Blocking for 1.0]** · Area: Watch history

**Why:** a watch is stored as a UTC moment with no trace of the user's clock. `routers/stats.py` counts streaks, the
most active weekday and "last 7 days" in UTC days (`_as_utc`, `_streaks`), so an episode watched at 00:30 in Spain
counts for the day before. The diary uses the device's offset of today (`utc_offset`), so a watch made abroad is
listed under the wrong day. Where the clock stood can't be worked out later.
**Goal:** each watch remembers the user's offset from UTC, and stats and the diary use the local day of the watch.
The app half is renar-frontend's item 51, done after this one.

### Behaviour
- A request that records a watch may carry the header `X-UTC-Offset: <minutes east of UTC>`, a whole number from -840
  to 840. Missing or invalid means unknown: the watch is recorded without an offset and an invalid value is logged at
  DEBUG. It never refuses a watch. A header and not a body field, because five endpoints record watches.
- Rows recorded before this, imported rows and watches from older apps have no offset.
- `GET /stats` accepts `utc_offset` (same range, default 0, 422 outside it). A watch's local day is its own offset,
  else `utc_offset`. "Today" for the current streak uses `utc_offset`. Without offsets the answer is what it is today.
- `GET /diary`: the local day of a row is its own offset, else the `utc_offset`/`utc_offset_to` of the request. The
  range filter and the order use that local time, so the rows of one day are together. Each row has
  `utc_offset_minutes` (null when unknown), so the app can group by the same day.
- A film's offset is that of its newest watch event.

### Out of scope
- Time zone names: the device's offset is all the app knows on every platform.
- Guessing the offset of old watches.

### Implementation
1. `src/renar_backend/models.py`: `utc_offset_minutes` (SmallInteger, nullable, check between -840 and 840) on
   `EpisodeWatch` and `WatchEvent`. Not on `LibraryEntry`: a film's is its event's.
2. `alembic/versions/`: one revision with both columns and checks, and a `downgrade`.
3. `src/renar_backend/routers/_client_clock.py` (new): `client_utc_offset(x_utc_offset: str | None = Header(None)) ->
   int | None`, used as a dependency; the limits as named constants, shared with `routers/diary.py`.
4. `src/renar_backend/routers/media.py`: use it in `create_media`, `update_media`, `set_episode`, `bulk_episodes` and
   `rewatch`, down to `_mark_episode`, `_mark_all_aired_watched` and every `WatchEvent(...)` made for a watch. Pass
   one `WatchMoment` dataclass (`watched_at`, `utc_offset_minutes`) instead of two loose arguments: items 60, 61 and
   66 add to it. `_write_rating`'s own event is not a watch and gets no offset.
5. `src/renar_backend/main.py`: add `X-UTC-Offset` to `allow_headers` of `CORSMiddleware`, for a browser client.
6. `src/renar_backend/routers/stats.py`: select (`watched_at`, `utc_offset_minutes`), one `_local(ts, offset,
   fallback)` helper, `_streaks(days, today)`.
7. `src/renar_backend/routers/diary.py`, `_watch_rows`: both selects give `utc_offset_minutes` (films through a
   lateral newest film event); filter and order by `watched_at + offset`. Group its offset arguments in one object:
   it would pass four parameters otherwise.
8. `src/renar_backend/schemas.py`: `DiaryEntryOut.utc_offset_minutes`, `WatchEventOut.utc_offset_minutes`.
9. `users/export_library.py`: the field on both lists. `users/renar_import.py`: read it for `episode_watches` (values
   out of range become null). Watch events are restored by item 61.
10. Format, lint by hand, headers (`metadata -m`, `-c` on new files).

### Tests
- `tests/test_client_clock.py` (new): missing, valid, both limits, beyond them, not a number, empty.
- `tests/test_episodes.py`, `tests/test_media.py`: each of the five endpoints stores the header on every row it makes
  (one season in bulk, a show set to completed); without it null; an invalid one still records the watch.
- `tests/test_stats_detail.py`, marked `regression`: 22:30 UTC at +120 counts for the next day, in streak, weekday and
  7 days; mixed offsets; no offsets gives today's numbers; 422 outside the range.
- `tests/test_diary.py`: a trip (rows at +120 and -300) stays grouped by day, across a page boundary; ranges; films.
- `tests/test_property.py`: the local day moves by at most one; offset 0 equals UTC.
- Migration test with data; `test_export_contents.py`, `test_renar_import.py`, `test_response_models.py`,
  `test_fuzz.py` (the header).

### Docs
- `README.md` (header, `GET /stats`), `docs/design-decisions.md` (`GET /diary` section and a new one),
  `docs/data-safety-audit.md`, both privacy policies: the offset is stored with each watch. Changelog (Fixed): "Stats
  count streaks and days by the local time of each watch".

### Done when
- [ ] An episode marked at 00:30 at +120 counts for that day in `/stats` and `/diary`.
- [ ] An app that sends no header works exactly as before.
- [ ] The whole suite passes, with the coverage gate.

## 60. Let a watch date be set and corrected

**[Blocking for 1.0]** · Area: Watch history

**Why:** the date saved is the moment "watched" was tapped. Someone who marks on Monday what they saw on Saturday, or
adds films from years ago, gets wrong dates that can't be corrected. `media_items.last_watched_at` is also wrong on
its own: `_sync_progress` (`routers/media.py`) sets it to now on every episode write, so unmarking an episode or
grading an old one moves the show to the top of Home as if it had just been watched.
**Goal:** the date of any watch can be given or changed through the API, and `last_watched_at` is always the date of
the newest watch. Done after item 59. The app half is renar-frontend's item 52.

### Behaviour
- `PUT /media/{id}/episodes/{s}/{e}`, `POST .../episodes/bulk` and `POST .../rewatch` accept an optional `watched_at`
  with `utc_offset_minutes`; without it, now, as today. On an episode already watched, `PUT` ignores them: grading
  must never move a date.
- `PATCH /media/{id}/watch-date` with `{season, episode, watched_at, utc_offset_minutes}` changes the first watch of
  an episode: its `EpisodeWatch`, and its initial `WatchEvent` when it has one (imported episodes have none). Without
  season and episode it changes a film's newest watch, creating the event for a completed film that has none. A show
  without season and episode is a 422, only one of the two is a 422, an episode or film not watched is a 404.
- `PATCH /media/{id}/rewatch-events/{event_id}/date` changes one event; an initial one also moves its `EpisodeWatch`.
  It is a route of its own because the existing `PATCH` takes a missing `rating` as "clear it".
- Refused with a 422: no time zone, before 1900, more than 5 minutes ahead of the server (phone clocks drift), a first
  watch later than one of its rewatches, or a rewatch before its first watch. Before the air date is allowed
  (premieres).
- After an edit the cached grade follows the watch that is now the newest (existing rule), and `last_watched_at` is the
  newest of the entry's watches, so it can move back. A show started by hand with no watched episode keeps its stamp.
- Unmarking, grading and undoing a rewatch no longer set `last_watched_at` to now; it becomes the newest watch left.
- Finishing a film that was `watching` moves its initial event to that moment, so event and `last_watched_at` agree.
- `last_watched_at` is in `LibraryEntryOut` and `watched_at`, `utc_offset_minutes` in `EpisodeWatchOut`, for the app
  to show. `last_watched_at` is private: it goes in `OWNER_ONLY_ENTRY_FIELDS`.

### Out of scope
- Listing each rewatch in the diary (backlog item B15).
- Editing many dates at once.

### Implementation
1. `src/renar_backend/catalog/watch_dates.py` (new): `newest_watch(db, item)`, `refresh_last_watched(db, item)`,
   `set_first_watch`, `set_event_date`, and the order checks. Reuse `restamp_last_watched`'s subqueries
   (`catalog/watch_next.py`) instead of writing them twice.
2. `src/renar_backend/routers/media.py`: `_sync_progress` calls `refresh_last_watched` when the entry has watches.
   `rewatch`, `undo_rewatch`, `delete_rewatch_event` too. `update_media` keeps its stamp for coarse progress and for a
   status set to watching or completed.
3. Move "which event is newest, and copy its grade to the cache" out of `undo_rewatch`, `delete_rewatch_event` and
   `update_rewatch_event_rating` into one `sync_rating_cache(db, item, season, episode)` in `catalog/`, and use it in
   the two new routes as well. Both new routes lock the entry (`_lock_entry`) and publish `library_changed`.
4. `src/renar_backend/schemas.py`: `WatchDateSet` (pydantic `AwareDatetime` and the offset), used as a mixin by
   `EpisodeSet`, `EpisodeBulk` and `RewatchCreate`; the new output fields.
5. Grep every reader of `last_watched_at` (`catalog/watch_next.py`, `routers/comments.py`, `routers/diary.py`,
   `routers/media.py`, the two imports, renar-frontend's `title_view.py`) and check each against the new rule.
6. Format, lint by hand, headers.

### Tests
- `tests/test_watch_dates.py` (new): each route's success, every refusal above, another user's entry (404), signed out,
  imported episode without event, film without event, initial event moving its episode, grade following the newest
  event, `last_watched_at` moving both ways, offset kept.
- `regression` tests in `tests/test_episodes.py`: unmarking and re-grading leave Home's order alone (seen failing on
  the old code).
- `tests/test_watch_next.py`, `tests/test_diary.py`, `tests/test_stats_detail.py`: an edited date is where it shows.
- `tests/test_media_races.py`: two date edits at once. `tests/test_social.py`: the field is hidden from others.
- `tests/test_property.py`: after any sequence of marks, edits and unmarks, `last_watched_at` is the newest watch.
- `test_response_models.py`, `test_fuzz.py`, and the app's contract tests.

### Docs
- `README.md`, `docs/design-decisions.md` ("watch activity only" and "Per-rewatch ratings"). Changelog (Added): "The
  date of a watch can be set and corrected"; (Fixed): "Unmarking or grading an episode no longer moves its show to the
  top of Home".

### Done when
- [ ] A film can be dated to 2015 and is listed there in the diary.
- [ ] Unmarking an old episode doesn't move its show on Home.
- [ ] The whole suite passes, with the coverage gate.

## 61. Record where each watch date comes from, and stop imports losing dates

**[Blocking for 1.0]** · Area: Watch history / Imports

**Why:** three seasons marked with one tap get nearly the same time, an import without dates gets the time of the
import, and both look like real watches, so a catch-up session becomes a record day in stats. Imports also drop dates
they have: `users/tvtime_import.py` reads each film's date into `m["watched_at"]` and nothing uses it, so imported
films have no date and no place in the diary; `users/renar_import.py` restores only `episode_watches`, though the
export has `watch_events` and `last_watched_at`, so rewatches and film dates are lost.
**Goal:** every watch says how its date came about, imports keep every date in the file, and activity stats count only
dates that mean something. Done after items 59 and 60.

### Behaviour
- `date_origin`: `marked` (one episode or film, tapped), `bulk` (more than one episode in one request, or a show set to
  completed), `edited` (given or changed by the user, item 60), `imported` (from the file), `assumed` (an import with
  no date, stamped with the import's time). Empty: recorded before this, unknown.
- A bulk request with one episode is `marked`.
- Streaks, weekdays, most active day and the 7 and 30 day counts of `GET /stats` leave out `bulk` and `assumed`, and
  count everything else, the unknown ones included, as today. Totals and watch time count every watch.
- TV Time films get their date (first "watch" row), an initial `WatchEvent`, and `last_watched_at`. A film already in
  the library without a date gets it; one with a date keeps its own.
- A Renar import restores `watch_events` (grades, first-watch flag, offset, origin) and film dates. Importing the same
  file twice adds nothing: an event is the same when entry, season, episode and `watched_at` are.
- Specials matched by name in the TV Time import use the file's date when it has one.
- The diary and the event list return `date_origin`; the export has it.

### Out of scope
- Working out the origin of old watches.
- Showing it in the app.

### Implementation
1. `src/renar_backend/models.py`: `DateOrigin` enum; `date_origin` (nullable) on `EpisodeWatch` and `WatchEvent`.
   `alembic/versions/`: one revision with the type and both columns; `downgrade` drops them and the type.
2. `src/renar_backend/routers/media.py`: `WatchMoment` (item 59) carries the origin; `_mark_all_aired_watched` and
   `bulk_episodes` pass `bulk`, the rest `marked`. `catalog/watch_dates.py`: edits set `edited`.
3. `src/renar_backend/routers/stats.py`: the filter, as one named constant of excluded origins.
4. `src/renar_backend/users/tvtime_import.py`: `_process_movie` puts the date in `entry_fields` for the new-entry
   branch and hands it to `_reconcile_movie_entry`; one small helper writes the film's event and stamp for both.
   Each `or datetime.now(UTC)` becomes a (date, origin) pair from one helper. `rewatched_episode.csv` rows are
   `imported`.
5. `src/renar_backend/users/renar_import.py`: `_import_watch_events` (new) and film `last_watched_at`, before
   `restamp_last_watched`. Cap the events per import with `MAX_IMPORT_REWATCHES`, moved to a module both use.
   Validate every row (`episode_number`, `_valid_rating`, `_parse_iso`); skip and log bad ones.
6. `schemas.py`, `routers/diary.py`, `users/export_library.py`: the field.
7. Format, lint by hand, headers.

### Tests
- `tests/test_episodes.py`, `tests/test_media.py`: the origin of every way to mark.
- `tests/test_stats_detail.py`: bulk and assumed left out, unknown counted, totals unchanged.
- `tests/test_tvtime_run_edges.py`, `regression`: a film keeps its date, with and without one in the file, already in
  the library, rewatched; a special's date. `tests/test_imports.py`: the import twice.
- `tests/test_renar_import.py`, `regression`: full round trip (film dates, rewatches, grades, offset, origin) into an
  empty account; twice; bad rows; a file from 0.24.0 without the new keys.
- A checked-in golden `tests/golden/library-v1.json` from hand-made objects: the export equals it, and it restores.
- Migration test with data; `test_response_models.py`; `test_import_limits.py` (the cap).

### Docs
- `README.md`, `docs/design-decisions.md`, `docs/data-safety-audit.md`. Changelog (Added): "Watches record where their
  date comes from"; (Fixed): "Imports keep film dates and rewatches"; (Changed): "Activity stats leave out watches
  marked in bulk".

### Done when
- [ ] A TV Time import of a real export puts the films in the diary on their own dates.
- [ ] Export, import into a fresh account, export again: the two `library.json` hold the same watches.
- [ ] The whole suite passes, with the coverage gate.

## 62. Store each episode's runtime

**[Blocking for 1.0]** · Area: Catalog

**Why:** TMDB's season pages give every episode's runtime (`routers/tmdb.py` passes it on), but `episodes` keeps only
name and air date. Watch time uses one number per show, TMDB's `episode_run_time` or, when empty, the last episode's
runtime, so a show with a double-length finale is counted wrong throughout.
**Goal:** `episodes.runtime_minutes` is filled for every episode TMDB has a runtime for. Item 63 uses it.

### Behaviour
- Filled whenever a season is synced. A runtime TMDB lacks stays empty; a later empty answer never erases a known one.
- 0 and negative values are stored as empty: an episode can't last 0 minutes, so it means "unknown".
- Episodes already stored are filled by the migration from the cached season pages (`tmdb_cache`, kind `season`,
  language `en`). What isn't cached is fetched by the show sync, which today skips a finished season: it now also
  fetches a season that aired and has no runtime at all, at most once every 30 days, so a season TMDB has none for
  isn't fetched on every pass.
- TheTVDB episodes (`sync_tvdb_episodes`) get theirs when the payload has `runtime`.

### Out of scope
- Using it (item 63). Specials, which `sync_show_episodes` doesn't fetch.

### Implementation
1. `src/renar_backend/models.py`: `Episode.runtime_minutes` (Integer, nullable, check above 0).
2. `alembic/versions/`: the column, and the backfill as one `UPDATE ... FROM tmdb_cache,
   jsonb_array_elements(payload->'episodes')` guarded by `jsonb_typeof`; `downgrade` drops the column.
3. `src/renar_backend/tmdb/tmdb_store.py`: `sync_episodes` sets it; `sync_show_episodes` fetches a season without
   runtimes when its cache row is older than 30 days (named constant).
4. `src/renar_backend/tvdb/tvdb_store.py`: the same for its episodes.
5. `src/renar_backend/catalog/title_merge.py`: when both titles have an episode the survivor's wins; take the other's
   runtime when its own is empty.
6. `uv run ruff format` and `uv run ruff check` (by hand, never `--fix`), `metadata -m` on the edited files.

### Tests
- `tests/test_tmdb_store_extra.py`: stored, 0, missing, kept on an empty answer, a finished season fetched once and
  not again within 30 days, `deadline` respected. `tests/test_tvdb_store.py`, `tests/test_title_merge.py`.
- Migration test with data: cached page, page without `episodes`, episode without runtime, down and up.
- `tests/test_normalization.py`: if it flags the name as a copy of `titles.runtime_minutes`, register it: the runtime
  of one episode against the show's typical one, same reasoning as `episode_watches.rating`.

### Docs
- `docs/design-decisions.md` (TMDB section). Changelog (Added): "Episode runtimes are stored".

### Done when
- [ ] On a copy of the dev database, the migration fills the episodes of every cached season, and a count says how many
      are left.
- [ ] The whole suite passes, with the coverage gate.

## 63. Count watch time with each episode's own runtime

**[Blocking for 1.0]** · Area: Stats

**Why:** after item 62 the runtimes are known but watch time is still episodes times the show's one number, in three
places that must agree: `routers/stats.py`, `_watch_minutes_expr` in `routers/social.py`, and the trigger behind
`users.total_watch_minutes` (`db_triggers.py`), which the ranking uses.
**Goal:** stats, profiles and ranking add up the real runtime of each watched episode, and show the same total.

### Behaviour
- A watched episode counts its own runtime, else the show's, else `DEFAULT_EPISODE_RUNTIME` (40).
- Progress typed in without episodes, and a completed show without any, count as today. Films are unchanged.
- The total follows when TMDB changes or adds a runtime, for everyone who watched the episode.
- Totals change once, when this ships; the migration recomputes every user.

### Out of scope
- Counting rewatches as watch time.

### Implementation
1. `src/renar_backend/db_triggers.py`: keep `_watch_minutes_contribution` and add a correction: for each
   `episode_watches` row whose episode has a runtime, `episode runtime - COALESCE(show runtime, 40)`. Total = base +
   corrections, so the existing triggers stay and only these are new or changed: on `episode_watches`
   (insert, delete, and update of season, episode or media_item_id), on `episodes` (insert, delete, update of runtime,
   season, number or title_id), on `titles` runtime (the base moves every counted episode, so take it back off the
   ones with their own runtime), and on `media_items.title_id` (relink or merge: corrections of the old title off, of
   the new one on). Set-based, like `trg_titles_watch_minutes`. When the entry is already gone in a cascade, its
   corrections are taken off by the entry's own delete trigger (BEFORE DELETE, while the rows exist) and the
   `episode_watches` one does nothing.
2. Update `recompute_user_watch_minutes` to the same definition. The correction is written once, as an SQL function.
3. `alembic/versions/`: a frozen copy of the SQL, then recompute every user; `downgrade` restores the old functions and
   recomputes.
4. `src/renar_backend/routers/stats.py`: `get_stats` and `_total_watch_minutes_by_user` add the corrections from one
   grouped query; `most_watched_shows.minutes` too. `src/renar_backend/routers/social.py`: the same in SQL.
5. `constants.py` comment; format, lint by hand, headers.

### Tests
- `tests/test_ranking.py`, `tests/test_stats_detail.py`: mark, unmark, bulk, runtime added, changed and removed, show
  runtime changed with a mix of both kinds, relink, title merge, entry deleted, account deleted, import.
- `tests/test_property.py`: after any sequence of those, the trigger's total equals `_total_watch_minutes_by_user`,
  `/stats` and the profile.
- `tests/test_media_races.py`: two marks and a runtime change at once. `tests/test_migrations.py`; a migration test
  with data both ways. Time a bulk mark of 500 episodes before and after: no more than 20% slower.

### Docs
- `docs/design-decisions.md` (`users.total_watch_minutes`), `README.md`. Changelog (Changed): "Watch time counts each
  episode's own runtime".

### Done when
- [ ] On a copy of the dev database, the three totals agree for every user.
- [ ] The whole suite passes, with the coverage gate.

## 64. Store countries, original language, studios and networks of each title

**[Blocking for 1.0]** · Area: Catalog

**Why:** TMDB's details page, already fetched and cached for tracked titles, has `production_countries` (and
`origin_country` for shows), `original_language`, `production_companies` and `networks`. None is in a column, so no
query, filter or statistic can use them.
**Goal:** they are stored for every title, filled from what is already cached, and kept current.

### Behaviour
- Filled by every details sync (`sync_title_details`), without any extra request.
- Like genres: a non-empty list replaces the stored one, an empty or missing one leaves it.
- Existing titles are filled by the migration from `tmdb_cache` (kind `details`, language `en`).
- `GET /media/{id}` and the list don't return them: the list is already heavy. The data export doesn't either: it is
  catalog data, not the user's.

### Out of scope
- Statistics and filters that use them. Cast and crew (item 65).

### Implementation
1. `src/renar_backend/models.py`: `Title.original_language` (String(10), nullable); `Company` (`id`, `tmdb_id` unique,
   `name`); `Network`, the same; link tables like `title_genres`: `title_companies`, `title_networks` (both columns
   the key, an index on the second) and `title_countries` (`title_id`, `country_code` String(2), both the key, index
   on the code). Codes without a countries table: ISO 3166-1 is the key and names belong to the app's languages.
   For a show the countries are `origin_country`, for a film `production_countries`.
2. `alembic/versions/`: tables, column and backfill from the cached JSON in SQL, guarded by `jsonb_typeof`;
   `downgrade`.
3. `src/renar_backend/tmdb/title_facts.py` (new): `sync_title_facts(db, title, data)`, called by
   `sync_title_details`. Upserts with `INSERT ... ON CONFLICT` (two syncs at once must not fail), one query per table.
   Malformed entries are skipped and logged at DEBUG.
4. `src/renar_backend/catalog/title_merge.py`: the survivor takes the links it lacks, as with genres.
5. Format, lint by hand, headers (`-c` on the new file).

### Tests
- `tests/test_title_facts.py` (new): film, show, empty lists, missing keys, malformed entries, a renamed company, a
  changed list, two syncs at once (`tests/_race_helpers.py`), two titles sharing a company.
- `tests/test_title_merge.py`, `tests/test_property.py` (any JSON in those keys never raises).
  `tests/test_normalization.py`: the `*.tmdb_id` columns of the new tables are TMDB's keys, registered like
  `titles.tmdb_id`; no other allowlist grows. Migration test with data both ways.

### Docs
- `docs/design-decisions.md`. Changelog (Added): "Titles store their countries, language, studios and networks".

### Done when
- [ ] On a copy of the dev database, every title with cached details has its language, and counts are reported.
- [ ] No extra TMDB request is made (asserted in a test).
- [ ] The whole suite passes, with the coverage gate.

## 65. Store the main cast and crew of each title

**[Blocking for 1.0]** · Area: Catalog

**Why:** credits are fetched for a title's page (`GET /tmdb/credits`) and kept only as raw JSON in `tmdb_cache`, and
only for pages someone opened. "Everything I've watched with this actor" or "your most watched director" can't be
asked of the database. Done after item 64.
**Goal:** every tracked title has its main people stored.

### Behaviour
- Stored: the first 20 of the cast in TMDB's order with their character, a film's directors, a show's creators. Not the
  whole crew: it is hundreds of rows per title and nothing needs it; the page keeps showing it from the cache.
- Filled without extra requests: the details requests also ask for credits (`append_to_response`), and that part is
  stored as the `credits` cache row the title's page already uses, which saves that request too.
- A non-empty list replaces the title's people; an empty or missing one leaves them.
- Titles already tracked are filled from cached credits by the migration, the others by the periodic metadata resync.
- A person in two roles has two rows. `GET /tmdb/credits` answers as today.

### Out of scope
- Person pages, filters, statistics. Guest stars of an episode.

### Implementation
1. `src/renar_backend/models.py`: `Person` (`id`, `tmdb_id` unique, `name`, `profile_path` nullable) and `TitlePerson`
   (`title_id`, `person_id`, `role` enum `cast`/`director`/`creator`, the three the key; `position`; `character`
   String(300) nullable; index on `person_id`).
2. `alembic/versions/`: tables, enum, backfill from `tmdb_cache` kind `credits` (and `created_by` of kind `details`) in
   SQL; `downgrade`.
3. `src/renar_backend/tmdb/tmdb_store.py`: one `DETAILS_EXTRAS` constant (`external_ids,credits`) in place of the two
   literals, and in `social/notifier.py` `fetch_show`/`fetch_film`, which ask for none today. `store_details` and
   `cached_tmdb` take `credits` out of the payload before caching the details and upsert it as its own row, so the
   JSON isn't stored twice.
4. `src/renar_backend/tmdb/title_people.py` (new): `sync_title_people(db, title, details, credits)`, with `ON CONFLICT`
   upserts; `created_by` of the details gives the creators.
5. `src/renar_backend/catalog/title_merge.py`: the survivor keeps its people, or takes the other's when it has none.
6. Format, lint by hand, headers (`-c` on the new file).

### Tests
- `tests/test_title_people.py` (new): film, show, over 20, duplicates in the payload, one person in two roles, a
  renamed person, empty, malformed, two syncs at once. `tests/test_tmdb_cache.py`: credits cached by a details fetch
  and served without a second request; a details row without `credits` in it. `tests/test_tmdb_resync.py`.
- `tests/test_title_merge.py`, `tests/test_normalization.py`, `tests/test_property.py`; migration test both ways.

### Docs
- `docs/design-decisions.md`. Changelog (Added): "Titles store their main cast, directors and creators".

### Done when
- [ ] One details fetch fills the people and the credits cache (asserted).
- [ ] The size of the new tables on a copy of the dev database is reported; `tmdb_cache` details rows didn't grow.
- [ ] The whole suite passes, with the coverage gate.

## 66. Record where each watch happened

**[Blocking for 1.0]** · Area: Watch history

**Why:** a user priority since 2026-07-21. Nothing on `EpisodeWatch`, `WatchEvent` or `LibraryEntry` says which service
or place something was watched on. TV Time had it, so people who move over lose the habit and the data.
**Goal:** each watch can carry a place, set through the API and included in the diary and the export. The app half is
renar-frontend's item 53. Done after item 60.

### Behaviour
- Places: `streaming` (with a service), `cinema`, `tv`, `disc`, `file`, `other`. A fixed list, not free text, so it can
  be counted. Empty means not said.
- Per watch, not per show: people change services halfway. To save taps, marking an episode copies the place of that
  entry's newest watch that has one; a film and a first episode start empty. A bulk mark copies it too.
- Services come from TMDB: `GET /streaming/providers` answers `[{id, name, logo_url}]`, TMDB's movie and TV lists
  merged by id, ordered by `display_priority`, kept 24 hours in memory. TMDB down: the stored services, else a 502.
- `PUT /media/{id}/watch-place` with `{season, episode, place, provider_id}` sets it on an episode's first watch (the
  initial event too) or, without season and episode, on a film's newest watch. `PUT
  /media/{id}/rewatch-events/{event_id}/place` sets one event's. `place: null` clears it.
- 422: `streaming` without a service, a service with another place, an unknown service, a show without an episode.
  404: not watched, or another user's entry.
- Returned in `EpisodeWatchOut`, `WatchEventOut` and `DiaryEntryOut`. Private to its owner: no other user sees it.
- Export and Renar import carry place, service id and name. A service id the server doesn't know is added with the
  file's name when TMDB lists that id; otherwise the place becomes `other` and it is logged.

### Out of scope
- Importing TV Time's `watched_on_source_id` (backlog item B2): its numbers aren't documented.
- What is available where (backlog item B17); it shares the services table made here. Filters and statistics.

### Implementation
1. `src/renar_backend/models.py`: `StreamingProvider` exactly as B17 describes (`id` = TMDB's provider id, `name`,
   `logo_path`); `WatchPlace` enum; `place` and `provider_id` (foreign key), both nullable, on `EpisodeWatch` and
   `WatchEvent`, with a check that `provider_id` is set exactly when `place` is `streaming`.
2. `alembic/versions/`: one revision, with `downgrade`.
3. `src/renar_backend/tmdb/watch_providers.py` (new): `all_providers()` and `ensure_provider(db, id)`, named logger,
   TMDB failures logged at WARNING.
4. `src/renar_backend/routers/streaming.py` (new, prefix `/streaming`): the list; register it in `main.py`.
5. `src/renar_backend/catalog/watch_places.py` (new): `last_place(db, item)` and the setters, locking the entry.
   `src/renar_backend/routers/media.py`: `WatchMoment` (item 59) carries the place; the two routes.
6. `schemas.py` (`WatchPlaceSet` validates the pair), `routers/diary.py`, `users/export_library.py`,
   `users/renar_import.py`.
7. Format, lint by hand, headers (`-c` on new files). B17 in `BACKLOG.md`: say the table now exists.

### Tests
- `tests/test_watch_places.py` (new): every place, each refusal, copying (next episode, after clearing, bulk, film,
  first episode, rewatch), deletes, another user, signed out. `tests/test_streaming_providers.py` (new): merge, order,
  cache, TMDB down with and without stored services.
- `tests/test_social.py`: hidden from others. `tests/test_export_contents.py`, `tests/test_renar_import.py` (round
  trip, unknown service, no key), `tests/test_diary.py`, `tests/test_response_models.py`, `tests/test_fuzz.py`,
  `tests/test_normalization.py`, `tests/test_account_deletion.py`; migration test both ways.

### Docs
- `README.md`, `docs/design-decisions.md`, `docs/data-safety-audit.md`, both privacy policies (library data: "and, if
  you say so, where you watched it"). Changelog (Added): "A watch can say where it was watched".

### Done when
- [ ] Marking S1E2 after setting S1E1 to a service gives S1E2 that service, and it can be changed or cleared.
- [ ] Export and import keep it.
- [ ] The whole suite passes, with the coverage gate.

## 67. Rotate the Brevo API key

**Why:** on 2026-11-25 a failing test assertion printed the whole `Settings` object, Brevo key included, into a local
Claude session transcript. Before that day the test suites also ran with the `.env` key, so registrations in tests
sent real confirmation mails to `@example.com` addresses through it. Both causes are fixed: `Settings` hides every
secret from `repr()` (`config.py`, `Field(..., repr=False)`; pinned by `tests/test_config.py::
test_settings_repr_prints_no_secret`), and `tests/conftest.py` and `_test_server.py` set `BREVO_API_KEY=""`. The
key itself was shown, though, so it should be replaced.
**Goal:** the old key no longer sends mail, the dev PC and prod send confirmation codes with a new one, and the stray
test mails are known.

### Behaviour
- Registration and e-mail-change codes keep arriving on the dev PC and on prod, sent with the new key.
- A request with the old key is refused by Brevo.
- The key lives only in the two `.env` files (dev PC and prod), never in a repo, a command line or a log.

### Out of scope
- Moving mail to another provider, or the sender settings (`email_sender_address`/`email_sender_name`, admin Site
  Settings page).

### Implementation
1. The owner creates a new API key in Brevo (SMTP & API → API Keys), named after its use and date, e.g.
   `renar-2026-11`.
2. Dev PC: put it in `renar-backend/.env` as `BREVO_API_KEY=…` (edit the file by hand, so the key never appears in a
   shell command or its history), then restart the dev server.
3. Prod: ask before touching it (standing rule). Then do the same in the prod `.env` and restart the service, which
   is what reads `.env` (`systemctl restart` of the backend unit).
4. Check both: register a throwaway account with an address the owner reads, and see the code arrive. On prod use
   the owner's own address and delete the account afterwards.
5. Only then, the owner deletes the old key in Brevo.
6. In Brevo's transactional logs, look for mails to `@example.com` addresses before 2026-11-25 and note the count;
   if Brevo flagged the sender for bounces, clear it there.
7. Delete the printed key from the local transcript (the session `.jsonl` files under `~/.claude/projects/` for this folder), or the
   transcript.

### Tests
- None: no code. Step 4 stands in, and the suite already proves tests can't use the key
  (`tests/test_config.py::test_settings_repr_prints_no_secret`, `BREVO_API_KEY=""` in `tests/conftest.py`).

### Docs
- None: `docs/environment-variables.md` already describes `BREVO_API_KEY`.

### Done when
- [ ] A code sent through the dev PC and one through prod arrive.
- [ ] The old key is deleted in Brevo (it no longer appears under API Keys).
- [ ] The count of stray test mails is noted in this item's commit message or the changelog.
- [ ] `gitleaks` finds nothing in either repo.

## 68. Wipe the prod database for the 1.0 release

**Why:** everything on prod today is pre-release. The dump of 2026-11-26 holds 11 accounts, nearly all throwaway test
sign-ups on made-up domains (`a.com`, `w.com`, ...), plus their libraries, comments, follows, reports and logs. The
owner decided (2026-11-26) that the official 1.0 release starts from a clean slate, so none of it carries over.
**Goal:** when 1.0 ships, prod has no pre-release users or user data, the site settings and app releases the owner
chose to keep are still there, a full backup of the old data sits on the dev PC, and the pre-release users were told
beforehand.

### Behaviour
- Done once, as its own step of the 1.0 release, after the 1.0 backend is deployed and before the 1.0 apps are
  published (the release gate holds the in-app updater and stores until prod is ready).
- Users who exist on prod when 1.0 is planned get told at least 7 days before the wipe, by mail and in the app, that
  their account and data will be removed, and that "Export my data" keeps a copy for them. Why 7 days: enough to see
  the notice and export; there are only a few, mostly test, accounts.
- Wiped: every user and everything that hangs off one (`users`, `episode_watches`, `watch_events`, `season_ratings`,
  `episode_custom_stills`, `follows`, `user_blocks`, `user_reports`, `lists`, `list_items`, `reviews`, `review_likes`,
  `review_reports`, `review_whitelist`, `comments`, `comment_likes`, `comment_reports`, `notifications`,
  `import_jobs`, `export_jobs`, `invite_codes`, `email_confirmation_codes`, `login_events`, `released_usernames`,
  `moderation_decisions`, `turnstile_widget_sessions`), the abuse records (`banned_ips`, `strikes`), the traffic
  stats (`endpoint_stats`, `request_days`), `app_counters` reset, and the uploaded user images and stored exports on
  disk.
- Kept: `site_settings` (admin settings and legal texts), `app_releases` (the uploaded apps the updater serves),
  `periodic_task_runs`, and the catalogue caches (`titles`, `episodes`, `genres`, `media_items`, `tmdb_cache`,
  `external_images`, and the `images` no user uploaded), with `episode_rating_aggregates` emptied since it sums user
  ratings. Why keep the catalogue: it would be fetched from TMDB/TheTVDB again anyway, and keeping it spares the first
  users slow pages.
- The owner confirms the keep/wipe list above before anything runs: it is their call, and a table added after this
  item was written must be placed on one side.
- Right after the wipe, the 2-3 test accounts of BACKLOG B37 are created (if B37 is done by then).

### Out of scope
- Changing the schema or migrations: the wipe deletes rows only.
- The dev database: it is the owner's and is never touched.

### Implementation
1. Ask the owner (AskUserQuestion) to confirm the 1.0 date, the keep/wipe list and the notice wording. Never touch
   prod without that answer (project memory "Ask before prod").
2. Send the notice: an admin announcement in the app plus one mail per existing user through Brevo, in each user's
   language (all 5 locales).
3. On the wipe day, run `uv run backup-pull` with the `--dest` folder the scheduled task uses (README backup section) and check that the new dump
   reads with `pg_restore -l`. Also copy the uploaded images folder. Why: the only way back if something kept was
   wiped by mistake.
4. Stop the backend service on the VPS (systemd) so no request writes during the wipe.
5. Write the wipe as one SQL transaction in `docs/release-1.0-wipe.sql` (`TRUNCATE ... RESTART IDENTITY CASCADE` on
   the wiped tables, then the `app_counters` reset), so it is reviewed before it runs; then run it. Check with row
   counts that the kept tables still hold their rows. `CASCADE` follows foreign keys, so check that it reaches no
   kept table (for example an `images` row a user uploaded that a kept row also points at).
6. Delete the user image and export folders on disk (the paths from `.env` on the VPS), leaving catalogue images.
7. Start the service again; check `/health`, a sign-up and a sign-in from the 1.0 app.

### Tests
- Run `docs/release-1.0-wipe.sql` first against a local restore of the latest prod dump into a throwaway database
  (never the dev DB): every wiped table is empty, every kept table keeps its row count, and the backend starts against
  it and passes a sign-up and a sign-in.
- After the prod run: the admin dashboard shows 0 users; the kept settings and app releases are listed.

### Docs
- `docs/release-1.0-wipe.sql`: the reviewed statement.
- `README.md` backup section: name the final pre-1.0 dump.
- Changelog for 1.0: "Removed all pre-release accounts and their data from the production database".
- Project memory "Wipe the DB at 1.0": mark it done.

### Done when
- [ ] The owner approved the date, the keep/wipe list and the notice.
- [ ] The notice went out at least 7 days before.
- [ ] The final dump is on the dev PC and reads.
- [ ] The wiped tables are empty on prod and the kept ones are intact.
- [ ] Sign-up and sign-in work against prod from the 1.0 app.
