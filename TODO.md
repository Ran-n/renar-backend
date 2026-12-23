<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/11/09 11:43:55.623794
+ Revised: 	2026/12/23 12:18:33.532641
-->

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
| **26** | **35** |

Next item number: 102

## Index

- [22. Publish the Terms of Service](#22-publish-the-terms-of-service)
- [27. Turn on admin sign-in and the one-click update on the dev PC and the Hetzner VPS](#27-turn-on-admin-sign-in-and-the-one-click-update-on-the-dev-pc-and-the-hetzner-vps)
- [29. Switch prod to the hashed admin password and lock `.env` to the service user](#29-switch-prod-to-the-hashed-admin-password-and-lock-env-to-the-service-user)
- [30. Put the prod admin panel behind Cloudflare Access](#30-put-the-prod-admin-panel-behind-cloudflare-access)
- [31. Turn on the Cloudflare Access header check on prod](#31-turn-on-the-cloudflare-access-header-check-on-prod)
- [52. Build the Android admin app](#52-build-the-android-admin-app)
- [53. Release and update the Android admin app](#53-release-and-update-the-android-admin-app)
- [54. Let the certificate renewal restart the backend](#54-let-the-certificate-renewal-restart-the-backend)
- [56. Replace the Cloudflare Global API key with a limited token](#56-replace-the-cloudflare-global-api-key-with-a-limited-token)
- [57. Tell users about the new legal texts](#57-tell-users-about-the-new-legal-texts)
- [67. Rotate the Brevo API key](#67-rotate-the-brevo-api-key)
- [68. Wipe the prod database for the 1.0 release](#68-wipe-the-prod-database-for-the-10-release)
- [69. Sign each release and check the signature before the one-click update](#69-sign-each-release-and-check-the-signature-before-the-one-click-update)
- [88. Require the password before turning on an authenticator in the app](#88-require-the-password-before-turning-on-an-authenticator-in-the-app)
- [89. Decide what a Renar export restores, and restore it](#89-decide-what-a-renar-export-restores-and-restore-it)
- [90. Decide what happens to other people's replies when an account deletes itself](#90-decide-what-happens-to-other-peoples-replies-when-an-account-deletes-itself)
- [91. Give every list endpoint one paging shape, and page `GET /upcoming`](#91-give-every-list-endpoint-one-paging-shape-and-page-get-upcoming)
- [92. Save a new library entry and its first watch in one transaction](#92-save-a-new-library-entry-and-its-first-watch-in-one-transaction)
- [94. Record how popular a title was when it was added](#94-record-how-popular-a-title-was-when-it-was-added)
- [95. Award badges for watching, with live badges, backfill and the badge API](#95-award-badges-for-watching-with-live-badges-backfill-and-the-badge-api)
- [96. Award the history badges from real dates and the book pairs](#96-award-the-history-badges-from-real-dates-and-the-book-pairs)
- [97. Award Visionary to early trackers of shows that grow](#97-award-visionary-to-early-trackers-of-shows-that-grow)
- [98. Let users save another user's list](#98-let-users-save-another-users-list)
- [99. Record where a library entry was added from](#99-record-where-a-library-entry-was-added-from)
- [100. Award the social badges with high bars](#100-award-the-social-badges-with-high-bars)
- [101. Build Wrapped and award the Year badge](#101-build-wrapped-and-award-the-year-badge)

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

**[Pending manual review]** · Area: Publishing (app stores, web, going public)

**Why:** Google wants terms for an app with accounts and comments. They went
live on 2026-11-23 with backend 0.24.0: <https://renar.app/terms/>,
<https://renar.app/privacy/> and their Spanish versions under `/es/` answer
200, dated that day. The provider is named by trade name only (Breren, the
trade name of an individual): the owner chose on 2026-11-23 to leave the legal
name out. What's left is checking the two places that link to them. Checked on
2026-11-30: all four pages answer 200, and `tests/test_legal_view.py` in
renar-frontend proves each Legal row opens its page in the app's language;
only the two human steps below remain.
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

**[Pending manual review]** · Area: Operations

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

**Since 2026-11-30 (item 50):** the shared `.env` login is gone. Steps 1
and 2 below are replaced by: register or pick your account, `uv run
admin-grant <username> admin`, delete `ADMIN_USERNAME`, `ADMIN_PASSWORD_HASH`
and `ADMIN_TOTP_SECRET` from `.env`, restart, sign in and set up the
authenticator (save the recovery codes). Back up `admin.key` apart from the
database.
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
**Since 2026-11-30 (item 50):** the hashed `.env` password is gone with the
shared login; what remains here is step 4 (the database password file) and
keeping `admin.key` as `renar:renar 600`.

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

**[Pending manual review]** · Area: Admin panel / Security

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
- Policy 3 "admin phones", action Service Auth: include Service Token =
  `renar-admin-phone` (duration 1 year); its id and secret go in prod's
  `.env` as `CF_ACCESS_PHONE_CLIENT_ID` / `CF_ACCESS_PHONE_CLIENT_SECRET`,
  so each pairing QR code carries them to the admin app.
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

**[Pending manual review]** · Area: Admin panel / Security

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

## 52. Build the Android admin app

**[Pending manual review]** · Area: Admin app

Built in `../renar-admin` (public repo, not pushed yet): 243 tests green, 24/24 on the emulator, `./gradlew build` clean. The owner's steps are in renar-admin's `TODO.md`: KeePass backup of its release keys, first commit and public remotes `Ran-n/renar-admin` on the three forges, the real-phone check, and the first release (N → N+1 update).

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

**[Pending manual review]** · Area: Admin app

Built in `../renar-admin` (public repo, not pushed yet): 243 tests green, 24/24 on the emulator, `./gradlew build` clean. The owner's steps are in renar-admin's `TODO.md`: KeePass backup of its release keys, first commit and public remotes `Ran-n/renar-admin` on the three forges, the real-phone check, and the first release (N → N+1 update).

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
- The repo is public (owner's choice, 2026-12-01), so the app checks GitHub
  and GitLab like every other app; the backend doesn't serve the admin APK.
  Nothing secret is compiled in: the server, `ADMIN_PATH` and the Access
  token come only from the pairing QR code.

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

**[Pending manual review]** · Area: Deploy

The repo side is done: `scripts/deploy/certbot-renar.service` and `tests/test_deploy_units.py`. Before step 2,
`diff -u` it against prod's `/etc/systemd/system/certbot-renar.service`: only the `--deploy-hook` and
`ExecStartPost=` lines may differ (the certbot path and directories were written from the docs; keep prod's if they
differ, and fix the repo copy to match). Step 2 and the prod checks wait for the owner's yes.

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

## 56. Replace the Cloudflare Global API key with a limited token

**[Pending manual review]** · Area: Security / Cloudflare

Checked on 2026-12-01: neither renar-backend nor renar-frontend reads the Global API key (no `X-Auth-Key`,
`X-Auth-Email` or key variable anywhere outside this item), and neither README names how the legal site is deployed,
so the repos need no change and the Docs step has nothing to edit until a deploy is written down. What is left starts
with step 1 (the owner makes the two tokens); then steps 2 and 3 are run here, step 5 is the owner's, and step 6 needs
the owner's yes before any transcript is touched.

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

**[Pending manual review]** · Area: Legal / Mail

Code, tests and docs are done: `legal_notices.py`, `legal_notice_texts.py` (en, gl, pt, es, eo), migration
`d467456a3a72`, and the admin page `<ADMIN_PATH>/legal-notices` with counts, every language's preview and Send. The
frontend opens the Terms when the notice is tapped. Left: (1) the owner reads the text on that page (dev panel) and
approves it or asks for changes; (2) deploy to prod (asks first); (3) the owner ticks the box and presses Send on prod;
(4) check the "Done when" query on prod.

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

## 67. Rotate the Brevo API key

**[Pending manual review]** · Area: Security / Mail

No code (checked 2026-12-01: the repos only read `BREVO_API_KEY` from `.env`). It starts with step 1, the owner's
new key in Brevo; step 3 (prod) and step 7 (the transcript) each wait for the owner's yes.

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

## 69. Sign each release and check the signature before the one-click update

[Blocking for 1.0]

**[Pending manual review]** · Area: Self-update / Security

**Copies for the backup (2026-12-02):** every renar key still waiting for KeePass is also in `~/Desktop/claudeshareme/renar-release-keys/` (admin, backend and frontend minisign keys, the admin keystore and its `.pass.gpg`). After saving them in KeePass, delete that folder as well (`shred -u ~/Desktop/claudeshareme/renar-release-keys/*`, then remove the folder).

Code, tests and docs are done (`release_signature.py`, `release_sign.py`, `update_check.py`, README "Releases and
their signature"), and the key pair is made: the signing key is encrypted at
`~/.release-keys/renar-backend-release-signing.key.gpg` (checked byte-identical). Left for the owner: save both plain
files, `~/.release-keys/renar-backend-release-signing.key` and `~/.release-keys/renar-backend-release-backup.key`, in
KeePass ("renar-backend release signing" / "… backup") and say so; then they are shredded (custody steps 4–6). The
first signed release goes to prod with `uv run deploy-prod` (asks first), and the three "Done when" checks follow it.

**Why:** the admin panel's one-click update (`update_check.py` `prepare()`) downloads
`renar_backend-<version>.tar.gz` and checks it only against the `.b3` BLAKE3 sum published in the
same release. Whoever can publish a release (a leaked forge token, a compromised CI) can publish a
matching tarball and sum, and the update then runs its `uv sync`, migrations and code as the
service user on prod. The updater standard (`~/.claude/memory/feedback_in_app_updater.md`, section
4) requires a minisign-format `.minisig` signature, checked with a public key built into the app,
before anything is downloaded or installed; a release nobody signed is never offered.
**Goal:** the Update page offers only releases signed with the renar-backend release key; an
unsigned or wrongly signed release shows "Blocked: the release isn't signed with this server's key".

### Behaviour
- Release side: every release attaches `renar_backend-<version>.tar.gz.minisig` next to the
  tarball and its `.b3`, on GitHub, GitLab and Codeberg.
- `check()`: a release without the `.minisig` asset is blocked, not retryable, like a missing `.b3`
  today (`test_release_without_checksum_blocks`).
- `prepare()`: the `.minisig` (capped at 1 KiB) is fetched and checked against the BLAKE3 sum and
  the built-in key before the tarball download starts; the downloaded tarball must then match that
  sum (as now). Any failure deletes what was downloaded and raises `UpdateError` naming the reason.
- A git checkout (dev, which follows `origin/master`) is unchanged: it doesn't download releases.
- The first signed release is installed on prod by hand with `uv run deploy-prod`, since the
  running version doesn't know about signatures; versions after it update through the button.

### Out of scope
- The Android app's own update check (renar-frontend's item for its APK signature).

### Implementation
1. Generate the key pair with the signing tool the standard describes (minisign format, key id in
   the trusted comment); store the secret key GPG-encrypted as
   `~/.release-keys/renar-backend-release-signing.key.gpg` for unattended signing. The backup copy
   goes only into the owner's KeePass (a one-time human step: mark this item
   `[Pending manual review]` until it is done).
2. `src/renar_backend/release_signature.py` (new): the built-in public key, minisign parsing
   (untrusted comment, signature line, trusted comment, global signature), Ed25519 verification of
   the prehashed (BLAKE2b-512) or plain form the standard specifies, and a `verify(data_digest,
   minisig_text)` that raises `UpdateError` with a reason. Ed25519 from `cryptography` (already a
   dependency through PyJWT? check `uv tree`; add it if not).
3. `src/renar_backend/update_check.py`: `check()` requires the `.minisig` asset; `prepare()` fetches
   it, verifies it, then downloads and compares as today.
4. The release step (the `/dbp` flow and `README.md`'s release section): sign the tarball after
   `uv build --sdist`, attach `.minisig` beside `.b3` on all three forges.
5. `README.md`: publish the public key and the `minisign -Vm <file> -P <key>` command, as the
   standard requires.

### Tests
- `tests/test_release_signature.py`: a signature made with a test key verifies; a changed byte, a
  wrong key id, a truncated file and a tampered trusted comment each fail with a distinct reason.
- `tests/test_update_check.py`: no `.minisig` blocks; a bad signature stops `prepare()` before the
  tarball request is made (assert on `forge.requests`); a good one prepares as today.

### Docs
- `README.md`: public key, how to verify a download by hand, the signing step of a release.
- `docs/design-decisions.md`: why releases are signed and where the key lives.
- Changelog: "The one-click update installs only releases signed with the project's release key".

### Done when
- [ ] A signed release prepares on the dev PC; an unsigned and a re-signed-with-another-key one are blocked.
- [ ] The latest release on all three forges carries its `.minisig`, and `minisign -Vm` accepts it.
- [ ] The secret key is in `~/.release-keys` (encrypted) and in the owner's KeePass.
- [ ] The full suite passes with the coverage gate.

## 88. Require the password before turning on an authenticator in the app

[Blocking for 1.0]

**Owner decision (2026-12-23): approved.** It changes the request the app sends (renar-frontend must ask for the password), so the two repos ship it together. Found by the 2026-12-13 release sweep.

**Why:** `POST /auth/authenticator/begin` and `POST /auth/authenticator/confirm` (`src/renar_backend/routers/auth_authenticator.py`, `_set_up_caller`) accept a signed-in user's access token alone. Access tokens live 7 days (`ACCESS_TOKEN_EXPIRE_MINUTES`). Whoever holds a stolen token can turn on an authenticator of their own, receive the ten recovery codes, and from then on the owner's password no longer signs in: only `uv run admin-reset-totp` gets the account back. `POST /auth/change_password` already asks for the current password for the same reason.
**Goal:** turning on an authenticator from a signed-in session needs the account's current password; the set-up a sign-in challenge opens (`authenticator_required`) stays as it is, since that challenge already came from the password.

### Behaviour
- `POST /auth/authenticator/begin` with an access token takes JSON `{"current_password": "..."}`; a wrong or missing password is 400 "Wrong password" (never 401, which signs the app out) and counts in the password budget like `change_password`'s.
- `POST /auth/authenticator/confirm` with an access token needs nothing more: `begin` already checked the password, and only the secret it made can be confirmed.
- With an `enrol` challenge (a role without an authenticator signing in) neither route asks for the password.

### Out of scope
- Turning an authenticator off or making new recovery codes (both already need a current code).

### Implementation
1. `src/renar_backend/schemas/authenticator.py`: a `SetUpBegin` body with an optional `current_password` (at most 128 characters, as `schemas/auth.py` `PasswordChange`'s new password).
2. `src/renar_backend/routers/auth_authenticator.py` `begin_set_up`: when `_set_up_caller` says it isn't a challenge, call `users/credentials.py` `require_current_password(user, body.current_password or "", client_ip(request))` before `authenticator.begin`.
3. renar-frontend: the "Turn on" step of the authenticator screen asks for the password first and sends it; its error text for 400 "Wrong password" in every locale.

### Tests
- `tests/test_app_authenticator_manage.py`: begin without a password is 400 and makes no pending secret; with a wrong one 400 and one password failure counted; with the right one the secret; through an `enrol` challenge no password is asked.
- renar-frontend: the rendered test of the set-up screen with the password step, light and dark.

### Docs
- `README.md`: the `POST /auth/authenticator/begin` line names `current_password`.
- `docs/design-decisions.md`, "One authenticator per account": why the password is asked. Changelog: "Turning on an authenticator in the app asks for the account's password".

### Done when
- [ ] The owner approved the API change.
- [ ] A stolen access token alone can't turn on an authenticator (test above).
- [ ] The app's set-up works end to end against the dev server.
- [ ] The whole suite passes in both repos.

## 89. Decide what a Renar export restores, and restore it

[Blocking for 1.0]

**Owner decision (2026-12-23): restore all of them:** reviews and lists; links, added dates, edition ISBNs and block dates; and the pictures (avatar, background, custom posters, backdrops and episode stills). Found by the 2026-12-13 release sweep.

**Why:** the export (`src/renar_backend/users/export.py`, `export_data.py`, `export_library.py`) carries everything the account holds, as the right to data portability needs, but the import (`src/renar_backend/users/renar_import.py`, `_MEMBERS`, and the `renar_import_*.py` modules it calls) reads only `manifest.json`, `profile.json`, `library.json`, `comments.json` and `social.json`. Not restored today: reviews and lists; each library entry's own link (`url`) and the date it was added; custom posters, backdrops and episode stills; the avatar and profile background; an edition's ISBN when Open Library is down; when a block was made. The import's docstring lists what doesn't come back (since the 2026-12-14 sweep).
**Goal:** moving to a new account or server with a Renar export brings back what the owner decides, and the docs say exactly what doesn't come back.

### Behaviour
- For each part the owner keeps: an export re-imported into an empty account gives the same rows back (reviews with their ratings, lists with their order, links, added dates, pictures through the image store's size and type checks); importing the same file twice adds nothing the second time.
- For each part left out: the import summary and the docs name it.

### Out of scope
- Reactions, reports, notifications, sign-ins and request statistics: they describe other people's actions or the server's records, not the account's own content.

### Implementation
1. Ask the owner which parts to restore; write the answer in `docs/design-decisions.md`.
2. `src/renar_backend/users/renar_import.py`: read the chosen members, through the same bounds as the others (`import_limits.py`), each part reconciled like the library (no duplicates on a second import).
3. Fix the module docstrings of `renar_import.py` and `routers/export.py` to list what is and isn't restored.

### Tests
- `tests/test_renar_import*.py`: a full round trip (export, delete, import) compares every kept part; a second import adds nothing; damaged or oversized parts are dropped and counted.

### Docs
- `README.md` (`POST /import` line) and `docs/privacy-policy.md` / `docs/politica-de-privacidad.es.md` if they describe the import. Changelog: "A Renar export brings back <the kept parts>".

### Done when
- [ ] The owner chose the parts.
- [ ] The round-trip test passes for each of them.
- [ ] The docs list exactly what an import leaves out.

## 90. Decide what happens to other people's replies when an account deletes itself

**Owner decision (2026-12-23): option A, keep them** under a "Deleted comment" placeholder. Found by the 2026-12-14 release sweep.

**Why:** deleting an account (`src/renar_backend/users/accounts.py`, `_comment_depths` and `_delete_comments`, run by the `account_purge` task after the grace period, by `DELETE /auth/me`, `user-delete` and the admin panel) deletes the account's comments together with every reply beneath them, written by anyone, and every report and like on those replies. The authors of those replies are not told, and the reporters of those replies never hear an outcome. `docs/design-decisions.md` ("Comment replies: adjacency list, whole-subtree cascade delete") chose the cascade because "a reply without its context is worthless", but it was written for one comment's deletion by its owner or a moderator, not for an account taking every thread it started with it. A moderator's deletion now records a decision for each removed reply by another author and tells its reporters (`moderation/content_measures.py`, 2026-12-14 sweep).
**Goal:** an account deleting itself never removes another person's writing without a rule the owner chose and the privacy policy states.

### Behaviour
- Option A (keep): the deleted account's comments become placeholders ("Deleted comment", no author, no text) that hold their replies; a placeholder with no replies left is deleted.
- Option B (delete and tell): the replies go as today, and each reply author is told by e-mail that their reply was removed because the thread's author deleted their account; each open report on a removed reply is answered.
- Either way, an account deletion still deletes every comment the account wrote.

### Out of scope
- A moderator's deletion of one comment: it already records decisions for the replies it removes.

### Implementation
1. Ask the owner for A or B, and write the answer in `docs/design-decisions.md` under the comment-replies entry.
2. For A: add a nullable author and a `deleted` flag to `comments` in a new Alembic revision (with a working downgrade), make `_delete_comments` blank the account's own comments that have replies by others instead of deleting them, and make `GET /comments` and the feed show placeholders.
3. For B: collect the reply authors and the reporters in `_delete_comments` before deleting, and send them their notices after the commit (reuse `moderation/mail.py`).

### Tests
- `tests/test_accounts*.py`: an account with a comment that has another user's reply and a report on it. Deleting the account leaves the reply under a placeholder (A), or removes it and sends one notice to its author and one to its reporter (B).

### Docs
- `docs/design-decisions.md`, `docs/privacy-policy.md` and `docs/politica-de-privacidad.es.md` (what happens to replies when an account is deleted). Changelog: "Deleting an account keeps other people's replies" (A) or "… tells the authors of the replies it removes" (B).

### Done when
- [ ] The owner chose A or B.
- [ ] The test for the chosen option passes.
- [ ] The design decision and both privacy policies say what happens.

## 91. Give every list endpoint one paging shape, and page `GET /upcoming`

**[Blocking for 1.0]** · Area: API · **Owner decision (2026-12-23): option A,** `limit` and `offset` everywhere. Found by the 2026-12-15 sweep.

**Why:** list endpoints page two ways. `GET /notifications`, `GET /comments`, `GET /feed` and `GET /users/{id}/media` take only `offset` and return a fixed page (50 or 100, constants in each router); `GET /media`, `GET /lists`, `GET /users/blocked` and the follower/following lists take `limit` (1–500, 60 when omitted, `routers/_paging.py`) and `offset`, and `GET /media` also sends `X-Page-Size`. `GET /upcoming` (`src/renar_backend/routers/upcoming.py`, `get_upcoming`) is not paged at all: it returns every upcoming item of the library in one answer. After 1.0 a change of shape breaks released apps (no aliases before 1.0, none after without a version), so it has to be settled now.
**Goal:** every list endpoint pages the same way, and none returns an unbounded list.

### Behaviour
- Option A (`limit` + `offset` everywhere): each list takes `limit` (1–500, default `DEFAULT_LIST_LIMIT` = 60) and `offset`, and answers `X-Page-Size`.
- Option B (fixed pages): each list takes `offset` only, with one page size per endpoint, documented in README.
- `GET /upcoming` takes the chosen shape too, ordered as today (soonest first, ties by title id so pages never overlap).

### Out of scope
- `GET /media/keys` (unpaged by design: the "already in my library" marks need every key).
- `GET /upcoming/history` (already pages by its `before` cursor).

### Implementation
1. Ask the owner for A or B; record it in `docs/design-decisions.md` (a new entry "One paging shape").
2. Change the routers named above to that shape, reusing `routers/_paging.py`.
3. Add a stable `order_by` (with `id` last) to `_upcoming_query` and page it.
4. renar-frontend: update every caller of these endpoints to the shape.

### Tests
- One test per changed endpoint: the default page size, a `limit`/`offset` (or `offset`) walk that returns every row once, and 422 for a value out of range.

### Docs
- README "Endpoints": the paging of each list. Changelog: "Every list endpoint pages with `limit` and `offset`" (A) or "… pages with `offset` and a fixed page size" (B), plus "`GET /upcoming` is paged".

### Done when
- [ ] The owner chose A or B, and the design decision says so.
- [ ] Every list endpoint above, `GET /upcoming` included, pages that way, with tests.
- [ ] renar-frontend reads the new shape.

## 92. Save a new library entry and its first watch in one transaction

**[Blocking for 1.0]** · Area: Library · Found by the 2026-12-15 sweep.

**Why:** `POST /media` (`src/renar_backend/routers/media.py`, `create_media`) commits the new entry in `_add_entry`, then guesses a book's edition (`routers/_book_editions.py`, `edition_on_create`, which may call Open Library and commits), then records the first watch and the rating in `_record_initial_watch` (which may sync a show's episodes from the film catalog, then commits). A database failure in the last step leaves the entry saved without its first watch and rating, the client gets a 500, and its retry answers 409 "You already saved this title", so the rating it sent is lost. The steps are split because the edition guess and the episode sync are network calls, which must not hold a transaction open.
**Goal:** a `POST /media` either saves the entry with its first watch and rating, or nothing.

### Behaviour
- Do the network work first (the episode sync for a show added as completed, the edition lookup for a book), outside any transaction, then write the entry, its edition, its first watch and its rating, and commit once.
- A failure of the final commit leaves no entry; a duplicate still answers 409.
- An unreachable Open Library still saves the entry without a guessed edition, as today.

### Out of scope
- `PATCH /media/{id}` (one commit already).

### Implementation
1. `routers/media.py`: split `_record_initial_watch` and `edition_on_create` into a fetch step (network, no writes) and a write step (no commit); make `_add_entry` flush instead of commit, keeping its IntegrityError handling.
2. `create_media`: fetch, then write all, then one `db.commit()`.

### Tests
- `tests/test_media*.py`: a commit failure in the first-watch write (`fail_commit_adding` from `tests/_race_helpers.py`) leaves no entry and a retry saves it with its rating; the existing add tests still pass.

### Docs
- `docs/design-decisions.md`: why the network steps come first. Changelog: "Adding a title saves it with its first watch and rating, or not at all".

### Done when
- [ ] The failure test passes and no entry is left behind.
- [ ] Every existing `POST /media` test passes.

## 94. Record how popular a title was when it was added

[Blocking for 1.0]

**Why:** Visionary (item 97) needs to know, for every library entry, how many Renar users already tracked the title and how many TMDB votes it had at the moment it was added. Nothing stores either today. `LibraryEntry` (table `media_items`, `src/renar_backend/models.py` line 1332) keeps only `created_at`, and `Title` (line 1035) has no vote count: TMDB's `vote_count` is read live for catalog answers (`src/renar_backend/routers/_catalog_map.py` line 169) and never written. TMDB keeps no history, so an add that isn't recorded now can't be reconstructed later. The Renar count for old adds can be derived from `created_at` order (item 97 does that); the TMDB count for old adds can't, which is why item 97 only lets pre-premiere adds earn Visionary without it.
**Goal:** every library entry created from now on carries two numbers taken at its creation: how many library entries the title had then, and the title's TMDB vote count then.

### Behaviour
- The new entry stores `renar_trackers_at_add`: the number of `media_items` rows for the same `title_id` that exist when it is inserted, not counting itself (the first adder stores 0).
- The new entry stores `tmdb_votes_at_add`: the title's `tmdb_vote_count` (new column, see Implementation) at that moment. It is NULL when the title has none: a book, a title with no `tmdb_id`, or a title TMDB never answered for.
- The two counts are taken under a lock on the title row, so two adds of one title at the same moment get different Renar counts.
- No network call happens while the lock is held: the vote count is read from the stored column, which the TMDB details write keeps current.
- An import (Renar or TV Time) stores the same two numbers at the import's own moment, since that is when the entry is created; the file's dates are not used for this.
- A list add creates no library entry (a list holds titles, `ListItem` points at `titles.id`), so it goes through `POST /media` like any add and needs no path of its own.
- Entries created before this change store NULL in both columns. NULL means unknown, not zero, and nothing backfills it.
- Nothing shows these numbers to users in this item.

### Out of scope
- Using the numbers (Visionary, item 97), showing them, or any TMDB history call.
- Changing `PATCH /media/{id}`, which never changes the snapshot.

### Implementation
1. `src/renar_backend/models.py`, `Title` (line 1035): add `tmdb_vote_count` (Integer, NULL, CHECK >= 0). Why a column: the add must not call TMDB while it holds the lock.
2. `src/renar_backend/tmdb/tmdb_store.py`: where the TMDB details are stored (the write that calls `_sync_show_status`, line 257), write `vote_count` from the same payload into `tmdb_vote_count`. For films, write it in the film branch of the same store function.
3. `src/renar_backend/social/notifier.py` `resync_tmdb_metadata`: the periodic refresh already rewrites the details, so it refreshes `tmdb_vote_count` through the same store function, not a second call.
4. `src/renar_backend/models.py`, `LibraryEntry` (line 1332): add `renar_trackers_at_add` (Integer, NULL, CHECK >= 0) and `tmdb_votes_at_add` (Integer, NULL, CHECK >= 0).
5. New Alembic revision after the current head (`4b7d1c92e6a0` on 2026-12-23; re-check `alembic/versions/` before writing it): add the three columns with no server default, so old rows are NULL. The downgrade drops them.
6. `src/renar_backend/catalog/entry_snapshot.py` (new): `take_add_snapshot(db, title) -> AddSnapshot` locks the title row (`db.query(Title).filter(Title.id == title.id).with_for_update().one()`), counts the `media_items` rows for `title_id`, and returns both numbers. All add sites call this one function, so the rule lives in one place.
7. `src/renar_backend/routers/media.py`: `create_media` (line 435) and `_add_entry` call `take_add_snapshot` and pass the two numbers to `LibraryEntry(...)` (the entry is built at line 371). If item 92 has landed, the call sits in its write step, before the single commit.
8. `src/renar_backend/users/renar_import_library.py` (line 267) and `src/renar_backend/users/tvtime_import.py` (line 738 and line 1595): the same call and the same two fields.
9. Check: `grep -rn "LibraryEntry(" src/renar_backend` must list only the four creation sites above and the models file; the test for this is in Tests.
10. `docs/design-decisions.md`: a "Snapshot at add" entry: why two numbers, why the title lock, why old rows are NULL and not backfilled.

### Tests
- `tests/test_media_snapshot.py` (new, integration with `client`, `make_user`, `_create` from `tests/_media_helpers.py`): the first add to a title stores 0 Renar trackers, the second stores 1, another title's adds don't count; a book stores NULL votes; a title with no `tmdb_id` stores NULL votes; a title whose stored `tmdb_vote_count` is 1234 stores 1234 at add, and a later change of the stored count doesn't change the entry.
- `tests/test_media_snapshot.py`: a race (`commit_elsewhere` from `tests/_race_helpers.py`) with two users adding one title gives two different Renar counts.
- `tests/test_media_snapshot.py`: `fail_commit_adding` on the entry makes the add fail and leaves no entry, so no orphan snapshot is written.
- `tests/test_renar_import_books.py` and `tests/test_tvtime_import_gaps.py`: an import stores both numbers on the entries it creates.
- `tests/test_migration_snapshot.py` (new, modelled on `tests/test_migration_watch_screen.py`): upgrade adds the columns with NULL on existing rows; downgrade removes them; `tests/_migration_helpers.py` for the schema.
- Contract: the existing `POST /media` contract test still passes, and the response does not expose the snapshot columns.
- Structural: a test that greps `src/renar_backend` for `LibraryEntry(` and fails if a new creation site appears outside the list in Implementation step 9.

### Docs
- `docs/design-decisions.md`: "Snapshot at add" (see Implementation 10).
- Changelog: "Adding a title records how many Renar users had it and its TMDB vote count at that moment".

### Done when
- [ ] Every creation site (`routers/media.py`, `renar_import_library.py`, both `tvtime_import.py` sites) stores both numbers, and the structural test passes.
- [ ] The race test gives distinct Renar counts.
- [ ] The migration up and down test passes.
- [ ] The full suite passes with the 100% branch coverage gate.

## 95. Award badges for watching, with live badges, backfill and the badge API

[Blocking for 1.0]

**Why:** the badge shelf, the badge card and the premium badge extras (frontend items 91 to 93) need a badge engine that exists first. Badges reward how someone watches, not how often they tap: only watches the user tapped in Renar count for the live badges (`DateOrigin.marked`, `src/renar_backend/models.py` line 121), so a typed or imported date can't earn them (owner decision, 2026-12-23, in `docs/badges-and-wrapped.md`). Nothing awards badges today; `B5` in `BACKLOG.md` already asks for achievements, and this item and items 96 to 101 replace it when they are built (its `B` number stays until then).
**Goal:** a watch saved in Renar earns its badges at once; each earned badge is on the user's shelf with its date, and the first tier of a badge is announced by a notification. The first update opens on the badges the user already earned from their own history (backfill).

### Behaviour
- The catalog lives in code (`src/renar_backend/badges/catalog.py`, new). Each code has a subject (none, a title, or a list), its tiers with thresholds, and whether earning a tier shows the full-screen card (see notifications below).
- A row is one (user, code, subject, tier). `earned_at` is the moment that tier was reached: the time of the watch that completed the threshold, or the evaluation time when that watch has none. A higher tier is a new row, so bronze keeps its own date when silver arrives (settled after review, 2026-12-23).
- **On air** (per show, subject title, tiers 5, 10, 20): distinct episodes of the show with a `marked` watch whose local date is the episode's `air_date` or the day after. A rewatch of an episode counts once.
- **Binge** (per show, tiers 5, 10, 20): distinct episodes of one show with `marked` watches inside any 24-hour window (sliding, by `EpisodeWatch.watched_at`). Bulk marks (`DateOrigin.bulk`) don't count.
- **Premiere night** (no subject, tiers 1, 5, 10 shows): a `marked` watch of episode 1 of any season whose local date is that episode's `air_date` or the day after (the same window as On air: a show airing in the US evening is seen in Europe the next morning). The tier counts distinct shows.
- **Finale** (no subject, tiers 1, 5, 10 shows): a `marked` watch of a show's last episode (highest season, then highest episode number, with an `air_date`), on that date or the day after, counted only when the show's `show_status` is in `ENDED_STATUSES` (`src/renar_backend/constants.py` line 29). The tier counts distinct shows.
- **Daily streak** (no subject, one row per milestone): the streak is consecutive local days with at least one `marked` watch. One missed day resets the current streak. Milestones: 7, 30, 100, 365, then every further 365 days (730, 1095, ...). The milestone is the row's tier, with no top tier. An earned milestone stays after the streak breaks.
- Local date: `watched_at` plus `utc_offset_minutes`. A watch with a NULL offset (before item 59, or from the web app, which sends no clock until frontend backlog B68 is done) uses UTC. B68 is a prerequisite for accurate live badges for web watches; until it is done, they are UTC days.
- Live badges look only at `marked` watches. Imported watches (`imported`, `assumed`) and edited or bulk ones never count.
- Badges are never revoked: unmarking a watch or changing its date doesn't remove an earned tier.
- Streak state: `user_streaks` (see Implementation 3) stores the last local day with a marked watch, the current run length and the longest run ever. `current` is computed on read: the run counts if the last marked day is today or yesterday in the user's local day, otherwise it is 0. The longest never goes down.
- Notifications: the first row of a tier earns a notification (kind `badge_earned`, `media_item_id` NULL). Bronze shows only the notification. Silver, gold, untiered badges and streak milestones also set the card (`seen_at` stays NULL until the app marks it seen). Because `uq_notification_event` treats NULL columns as distinct, a repeated award must not create a second notification: the award is the `INSERT ... ON CONFLICT DO NOTHING RETURNING` on `user_badges`, and the notification is written only when that insert returns a row.
- Notification text: in every backend language (en, gl, pt, es, eo, as `src/renar_backend/legal_notice_texts.py` does), with the badge name and tier. The text is built from the catalog, not stored.
- The API:
  - `GET /badges/catalog`: every code, its subject, tiers and thresholds. Public.
  - `GET /badges/mine`: the caller's rows, with `seen`, the streak (`current`, `longest`) and the milestones earned.
  - `GET /badges/unseen`: rows with `seen_at` NULL that set the card.
  - `POST /badges/seen`: body `{"ids": [...]}`, marks those rows seen; ids that aren't the caller's are ignored and counted in the response.
  - `GET /badges/progress`: premium. For every badge, the caller's count and the next tier's threshold.
  - `PUT /badges/showcase`: premium. Body `{"badge_ids": [...]}` with at most 6 ids, all the caller's rows; stored in `user_badge_showcase`. An empty list clears it.
  - `GET /users/{user_id}/badges`: another user's rows, through `visible_user_or_404` (`src/renar_backend/routers/social.py` line 47): blocks answer 404, a banned account 410. The showcase order applies if that user is premium, else earned date.
- Premium: `badge_progress` and `badge_showcase` are added to `PremiumFeature` in `src/renar_backend/users/premium.py` (line 93), so `site-premium` can switch them. A free user gets 403 from both routes, the same refusal `GET /ranking` gives in `routers/stats.py`.
- Privacy: there is no private-profile setting today (`grep` finds none), so "who can see a profile" is the block and ban rules above. If a private-profile setting is added later, this route follows it.
- A watch save earns badges at once: after the watch's commit in `routers/media.py` (`set_episode` line 1746, `bulk_episodes` line 1781, the film mark path), the request calls `badges.hooks.after_watch(db, user_id)`. A failure there is logged at ERROR by the named logger `renar_backend.badges` and the save still succeeds; the nightly job (item 97) re-evaluates everything, so no award is lost.
- Backfill: `uv run badge-backfill` (new `[project.scripts]` entry `badge-backfill = "renar_backend.badges.backfill:run"`, per the commands-for-everything rule) evaluates every registered evaluator for every user, or one with `--user <id>`. It is idempotent and prints the rows it added per code.
- Removing a list or a title removes the rows that point at it: `user_badges.list_id` and `title_id` are foreign keys with `ON DELETE CASCADE`. Title merges (`TitleRedirect`) repoint `user_badges.title_id` in the same transaction.

### Out of scope
- The history badges (item 96), Visionary (item 97), the social badges (item 100) and Wrapped (item 101): this item builds the engine they register into.
- Showing the shelf or the card (frontend items 91 to 93).

### Implementation
1. `src/renar_backend/badge_models.py` (new; `models.py` is already over the 500-line file limit, so the new tables go here). Import `Base` from `renar_backend.database` and add `badge_models` to the imports in `alembic/env.py` (line 15). Tables:
   - `user_badges`: `id`, `user_id` (FK users, ON DELETE CASCADE), `badge_code` (String 40), `title_id` (FK titles, NULL, ON DELETE CASCADE), `list_id` (FK lists, NULL, ON DELETE CASCADE), `tier` (Integer: 1 bronze, 2 silver, 3 gold; for untiered badges 1; for the daily streak the milestone in days; for the year badge the year), `earned_at` (timestamptz), `seen_at` (timestamptz, NULL). Unique `(user_id, badge_code, title_id, list_id, tier)` with `NULLS NOT DISTINCT` (PostgreSQL 15+; prod runs 17.12, checked 2026-12-23). BCNF: the key determines every other column; `badge_code` determines which subject column is used, which the catalog checks.
   - `user_streaks`: `user_id` (PK, FK users, ON DELETE CASCADE), `last_day` (date), `run_days` (Integer), `longest` (Integer). One row per user, so every column depends only on the key.
   - `user_badge_showcase`: `user_id`, `position` (1 to 6), `user_badge_id` (FK user_badges, ON DELETE CASCADE); primary key `(user_id, position)`; unique `(user_id, user_badge_id)`.
2. Alembic revision: the three tables above, with the check constraints (`position BETWEEN 1 AND 6`, `tier >= 1`). Downgrade drops them.
3. `src/renar_backend/badges/catalog.py` (new): the codes, subjects, tiers and thresholds in one table, and the card rule. Named constants, no magic numbers in the evaluators.
4. `src/renar_backend/badges/store.py` (new): `award(db, user_id, code, subject, tier, earned_at) -> bool` using the `ON CONFLICT DO NOTHING RETURNING` insert, and writing the notification only when it returns a row. Logs each award with the named logger `renar_backend.badges`.
5. `src/renar_backend/badges/streak.py` (new): `apply_marked_day(state, day) -> state` for the incremental update, and `recompute(days) -> (last_day, run_days, longest)` for a full rebuild; it moves the stats helper `_streaks` out of `routers/stats.py` (line 60) into this module, so the stats page and the badges share one implementation.
6. `src/renar_backend/badges/live.py` (new, under 300 lines): the On air, Binge, Premiere night, Finale and daily streak evaluators, each a function of `(db, user_id)` returning awards. Each function stays under 40 lines; the shared local-day and marked-watch queries go in `badges/queries.py`.
7. `src/renar_backend/badges/hooks.py` (new): `after_watch(db, user_id)` runs the registered evaluators for the user, logs failures at ERROR (never swallowed), and is the only function the routers call.
8. `src/renar_backend/routers/media.py`: call `after_watch` after the commit in `set_episode` (line 1746), `bulk_episodes` (line 1781) and the film mark path.
9. `src/renar_backend/badges/backfill.py` (new, `run()` for the script) and `pyproject.toml` `[project.scripts]`: `badge-backfill`.
10. `src/renar_backend/users/premium.py` line 93: add `badge_progress` and `badge_showcase` to `PremiumFeature`.
11. `src/renar_backend/routers/badges.py` (new, registered in `src/renar_backend/main.py`): the endpoints in Behaviour, each with a `response_model` in `src/renar_backend/schemas/badges.py` (new). `GET /users/{user_id}/badges` lives in the same router.
12. Notification text in `src/renar_backend/badges/texts.py` (new) for en, gl, pt, es, eo; the `badge_earned` text is built from the catalog name and tier.
13. `src/renar_backend/social/notifier.py` `start_periodic_tasks` (line 716): nothing here yet; the nightly loop comes in item 97.
14. `src/renar_backend/users/accounts.py` `delete_account` (line 169): delete the caller's badge rows, streak and showcase in the same transaction, next to the existing `_delete_activity` (line 97). The foreign-key cascades would do it too; the explicit delete keeps the account's removal readable in the code. Export is not changed here; item 89 decides what an export restores.
15. `docs/design-decisions.md`: "Badges: one row per tier, live badges count marked watches only, badges are never revoked, NULL offsets use UTC until B68".
16. `README.md`: the endpoints of Behaviour, and the `badge-backfill` command.

### Tests
- `tests/test_badges_catalog.py` (unit): every code's subject and thresholds; each tier maps to the card rule; the catalog has no duplicate code.
- `tests/test_badges_live.py` (integration with `client`, `make_user`, `_show`/`_watched` from `tests/_episode_helpers.py`):
  - On air: 5 episodes marked on their air date give bronze at the 5th watch's time; the same episodes on the day after count; a 6-day-late watch doesn't count; a rewatch of one episode doesn't add.
  - On air with a NULL offset uses UTC.
  - Binge: 5 episodes within 24 hours give bronze; 5 episodes spread over 25 hours don't; bulk (`DateOrigin.bulk`) doesn't count.
  - Premiere night: episode 1 on its air day or the day after counts; two days after doesn't.
  - Finale: a last episode of an ended show counts; the same episode of a show still airing (`show_status` not ended) doesn't.
  - Streak: 7 consecutive marked days give the 7 milestone row with a card; one gap resets `current` and keeps `longest`; the 730 milestone is earned at 730 days.
  - An imported or edited watch never counts.
  - Notifications: bronze creates one notification and no card; silver creates a notification and a card; a repeated `after_watch` creates no second notification.
  - Logging: a failing evaluator logs at ERROR under `renar_backend.badges` and the watch save still returns 200.
- `tests/test_badges_property.py` (property, hypothesis): `streak.recompute` equals a brute-force streak over random day sets, and the incremental `apply_marked_day` equals `recompute` for any order of days; the binge window equals a brute-force scan over random timestamps.
- `tests/test_badges_api.py` (integration): `GET /badges/mine`, `unseen` and `seen` (ids of other users ignored); progress and showcase return 403 for a free user and succeed for a premium user (`_set_premium` from `tests/_media_helpers.py`); a blocked viewer gets 404 on `GET /users/{id}/badges`; a banned user gets 410.
- `tests/test_badges_contract.py` (contract marker): every new route has a `response_model` that matches what the handler returns.
- `tests/test_badge_backfill.py` (integration): a second run adds nothing; the backfilled rows equal what the save hook would have awarded for the same watches.
- `tests/test_badges_races.py` (races, `commit_elsewhere` from `tests/_race_helpers.py`): two concurrent saves that reach the same tier leave one row and one notification.
- `tests/test_migration_badges.py` (new, modelled on `tests/test_migration_watch_screen.py`): up and down, and the `NULLS NOT DISTINCT` unique key rejects a duplicate tier row.
- `tests/test_accounts*.py`: deleting an account removes its badge rows, streak and showcase.
- `tests/test_task_runs_state.py` and `tests/test_cli_site.py`: unchanged behaviour of the other tasks; no new task in this item.

### Docs
- `docs/design-decisions.md`: the entry in Implementation 15.
- `README.md`: the endpoints and `badge-backfill`.
- Changelog: "Badges: watching earns bronze, silver and gold badges; the first tier is announced by a notification".

### Done when
- [ ] A watch saved in Renar earns its badges at once, and a second save of the same watch earns nothing new.
- [ ] Each live badge has a test for its boundary (on the day, the day after, too late, imported).
- [ ] `uv run badge-backfill` is idempotent and matches the save hook.
- [ ] The premium routes answer 403 for a free user and the others answer 404 or 410 as the rules say.
- [ ] The full suite passes with the 100% branch coverage gate.

## 96. Award the history badges from real dates and the book pairs

[Blocking for 1.0]

**Why:** these badges need finished titles, dates from the whole history, or the screen a film was seen on, not the live timing of item 95. The owner's decisions (2026-12-23, in `docs/badges-and-wrapped.md`): imports don't count for the live badges, but badges that need no live timing use every real date; "The Book Was Better" replaces "Read it first" and has its twins. Faithful is listed in the brief under the history badges, but the doc's table says "live only", and the decided rule says live badges count `marked` watches only. Faithful therefore counts `marked` watches only (an explicit departure from the brief, reported to the owner).
**Goal:** finishing a long show, a faithful watch of a whole show, a book read before its adaptation, films on the big screen, a film seen at the cinema in its first week, and titles in many languages each earn their badges from the history the user already has.

### Behaviour
- "Real date" means any watch whose `date_origin` is NULL, `marked`, `bulk`, `edited` or `imported`. `assumed` (an import with no date) is never a real date. NULL is kept as real because it means "recorded before this was kept", not "unknown date".
- **Long haul** (per show, tiers 100, 250, 500 episodes, tier 1 to 3): the entry is `completed` and it has at least that many `episode_watches` rows, any origin. `earned_at` is the watched time of the row that reached the threshold, ignoring `assumed` rows.
- **Faithful** (per show, untiered): the show's `show_status` is in `ENDED_STATUSES`, and every episode with `season >= 1` and an `air_date` has a `marked` watch whose local date is that air date or the day after. Local date and `marked` rules are those of item 95; an episode with no `air_date` makes the badge impossible. `earned_at` is the latest of those watches.
- **The Book Was Better** (no subject, tiers 1, 5, 10 pairs): a pair is a book entry the user has `completed` with a real finish date, and an adaptation entry of the same user whose title is linked by `title_adaptations` with `match = direct` (the film or show is based on this very book). The book's finish date is earlier than the adaptation's first real watch, and both entries have a rating, and the book's rating is higher. Pairs are counted; `earned_at` is the watch time of the pair that reached the tier.
- **Actually, the Movie Was Better** (same rules, adaptation rating higher). **Why Not Both?** (same rules, equal ratings). Missing rating on either side: the pair counts for none of the three.
- **Big screen** (no subject, tiers 10, 25, 50): distinct films with a watch of any real date whose `screen` is `cinema`. Only watches that have a `screen` count, so it is effectively 0.30.0 on (settled after review, 2026-12-23).
- **Opening week** (no subject, tiers 1, 5, 10): distinct films with a `marked` cinema watch whose local date is within 7 days after the film's `release_date` (inclusive of the release day). Only watches with a `screen` count (0.30.0 on, same reason).
- **World tour** (no subject, tiers 5, 10, 20): the number of distinct `original_language` values among the titles the user has `completed` (any real date, a title with no language doesn't count).
- Each tier is a row, awarded once; the evaluators are idempotent and run from item 95's `after_watch`, the backfill and the nightly job.
- Books have their finish dates in `whole_item_finishes` (`src/renar_backend/catalog/book_stats.py`); films use their `WatchEvent` rows the same way.

### Out of scope
- The live badges (item 95) and the nightly job (item 97).
- Reading history dates from imports beyond what each import already writes.

### Implementation
1. `src/renar_backend/badges/history.py` (new): `long_haul`, `faithful`, `book_pairs` (the three pair badges share one query, split by rating comparison), `big_screen`, `opening_week`, `world_tour`, each `(db, user_id) -> list[Award]`, under 40 lines each. Big screen and the pairs filter with `real_date_filter()` from `badges/queries.py` (item 95), which excludes `assumed`. Long haul counts every `episode_watches` row with no date filter, as the doc's table says ("any date origin"). Opening week uses the `marked` filter of item 95.
2. `src/renar_backend/badges/catalog.py`: add the six codes with their tiers from Behaviour, and the three book codes. Thresholds are named constants.
3. `src/renar_backend/badges/registry.py` (from item 95, or created here): register the six evaluators and the three book evaluators, so `after_watch` and the backfill call them.
4. Shared helpers: `whole_item_finishes` (`catalog/book_stats.py` line 47) for the book finish dates. Don't copy its query.
5. `src/renar_backend/badges/backfill.py`: the history evaluators run in the same backfill as the live ones, so `uv run badge-backfill` brings everyone up to date.
6. `docs/design-decisions.md`: why Faithful is live-only and the others are not, and why NULL counts as a real date.

### Tests
- `tests/test_badges_history.py` (integration):
  - Long haul: 100 episodes of a completed show give tier 1 at the 100th watch's time; an `assumed` watch doesn't count toward the 100; a show that isn't completed doesn't earn it.
  - Faithful: every episode watched on its air day earns it; one episode watched a week late doesn't; a show still airing doesn't.
  - The Book Was Better: book finished in January with 80, adaptation watched in March with 60 gives the pair; the Movie twin with the grades swapped; equal grades give Why Not Both; a missing grade earns none; a book finished after the adaptation earns none; an adaptation not linked by `title_adaptations` with `direct` earns none.
  - Big screen: 10 films with a cinema watch give tier 1; a film watched with `screen` NULL doesn't count, since only recorded screens count.
  - Opening week: a cinema marked watch on release day counts; 7 days later counts; 8 days later doesn't; an imported cinema watch doesn't.
  - World tour: 5 finished titles in 5 languages give tier 1; a title with no language doesn't count.
- `tests/test_badges_property.py` (property): the pair rules equal a brute-force comparison over random finish/watch dates and grades.
- `tests/test_badges_contract.py`: unchanged endpoints; the history badges appear in `GET /badges/catalog`.
- `tests/test_badge_backfill.py`: the history badges come out of a backfill on the same data as the save hook.

### Docs
- `docs/badges-and-wrapped.md`: no change except the Status line, if item 97's Visionary decisions are copied there.
- `docs/design-decisions.md`: the entry in Implementation 6.
- Changelog: "History badges: long haul, faithful, the book pairs, big screen, opening week and world tour".

### Done when
- [ ] Each of the eight codes (Long haul, Faithful, Big screen, Opening week, World tour, and the three book pairs) has a boundary test.
- [ ] Imports earn only the non-live badges, shown by a test.
- [ ] The full suite passes with the 100% branch coverage gate.

## 97. Award Visionary to early trackers of shows that grow

[Blocking for 1.0]

**Why:** Visionary rewards adding a show before most people did, and the show going on to be big on Renar. Many shows are added before they air, so "early" is measured against Renar's own order of adds, not against the air date. Owner decisions (2026-12-23, `docs/badges-and-wrapped.md`): measured inside Renar first; TMDB votes at add are the guard, so a show that was already famous when added never counts; a show added before it airs counts only its first few per cent of eventual trackers; the settled-after-review rules: one level, no tiers, and only pre-premiere adds can earn it when there is no stored TMDB count (item 94's snapshot starts then).
**Goal:** when a show grows past a named number of Renar trackers, its first few per cent of trackers, who added it before it was famous, each earn Visionary once. The thresholds are settings the owner can change in the admin panel.

### Behaviour
- Site settings (named, with these defaults; documented in the "Visionary" entry of `docs/design-decisions.md`):
  - `visionary_big_trackers` = 1000: the Renar tracker count at which a show counts as big.
  - `visionary_early_percent` = 2: the share of trackers, counted from the first add, that are early.
  - `visionary_max_tmdb_votes` = 100: an entry with a stored `tmdb_votes_at_add` at or above this never earns it (the guard).
- The nightly job (`badge_nightly`, below) handles each show once it has at least `visionary_big_trackers` tracker entries:
  - The show's entries are ranked by `(created_at, id)`.
  - The early cut-off is `max(1, floor(total * visionary_early_percent / 100))`, where `total` is the number of entries at the moment the show first reaches the threshold. That cut-off is stored once in `visionary_rounds` and never recomputed, so later adds don't push early people out.
  - An entry in the first `cut-off` ranks, with a stored TMDB count below `visionary_max_tmdb_votes` (or NULL, see below), earns Visionary (no subject; subject = the title; one row, tier 1).
- Entries from before item 94: their `tmdb_votes_at_add` is NULL. They can earn Visionary only if they were added before the show's first air date (`min(episodes.air_date)`; with no air date, not at all). A show not yet aired had no TMDB audience to guard against, so the guard is treated as met. This is the only route for old entries.
- Visionary is never revoked: a show that later drops below the threshold keeps its earners.
- `earned_at` is the time the nightly job awards it, so the shelf shows when Renar recognised the early add.
- Each award is the item 95 `award` call, so a second run creates nothing and sends one notification.
- The nightly job is a periodic task: `TaskSpec("badge_nightly", "Badge nightly", "Award Visionary and the Year badge, and re-check every badge for every user.", "Badges", 1440)` in `src/renar_backend/task_runs.py` `TASKS`, its loop `_badge_nightly_loop` in `src/renar_backend/badges/nightly.py` (new), started from `start_periodic_tasks` in `src/renar_backend/social/notifier.py` (line 716). It obeys `task_runs.is_enabled("badge_nightly")` and records its run with `record_run`, like `strike_cleanup` does (`users/security.py` line 346).
- The nightly run also re-checks all live and history evaluators for each user (a safety net for the save hook), so a missed award is made up within a day.

### Out of scope
- Tiers for Visionary (settled: one level).
- Changing the thresholds in code: they are settings, changed through `site-setting` or the admin Site Settings page.

### Implementation
1. `src/renar_backend/models.py` `SiteSettings` (line 419): add `visionary_big_trackers`, `visionary_early_percent`, `visionary_max_tmdb_votes` (Integer, defaults as above). Check constraints: big >= 1, early percent 1 to 100, max votes >= 0.
2. `src/renar_backend/config.py`: the three defaults next to the other site defaults; `src/renar_backend/site_settings.py` `_make_defaults` (line 47) and `snapshot` (line 114) carry them; `src/renar_backend/site_settings_edit.py`: validators for the three (following the `email_sender_address` pattern, line 103).
3. New Alembic revision (after item 94's and item 95's): the three site-settings columns with defaults, and `visionary_rounds` (`title_id` primary key, FK titles, `reached_at` timestamptz, `total_trackers` Integer, `cutoff` Integer). BCNF: the title determines the round.
4. `src/renar_backend/badges/visionary.py` (new): `reached_title_ids(db, big)`, `freeze_round(db, title_id, big, percent)`, `eligible_entries(db, title_id, round)`, and `award_visionary(db) -> int`; each under 40 lines.
5. `src/renar_backend/badges/nightly.py` (new): `run_once(db) -> int` (Visionary, then the Year badge of item 101 on or after 1 January, then the re-check of every user's evaluators), and `_badge_nightly_loop` with the same loop shape as `_title_gc_loop` in `social/notifier.py`.
6. `src/renar_backend/task_runs.py` `TASKS` (line 47 onward): add the `badge_nightly` TaskSpec.
7. `src/renar_backend/social/notifier.py` `start_periodic_tasks` (line 716): start `_badge_nightly_loop()`.
8. `src/renar_backend/site_cli.py` `task_main` lists it automatically through `task_runs.TASKS`; `tests/test_cli_site.py` updated for the new key.
9. `docs/design-decisions.md`: the Visionary rule with its three settings, the freeze rule, and the pre-premiere route for old entries; and `docs/environment-variables.md` no change (these are site settings, not `.env`).

### Tests
- `tests/test_badges_visionary.py` (integration, with `make_show` from `tests/_season_helpers.py` and the title snapshot from item 94):
  - A show reaching the big threshold: the first 2% of its entries earn Visionary; the 3rd when the total is 100 (cut-off 2) doesn't.
  - Cut-off floor: a show with 40 entries at the threshold has a cut-off of 1 (`max(1, floor(0.8))`).
  - The guard: an early entry with `tmdb_votes_at_add` 100 (equal to the max) doesn't earn it; 99 does.
  - A show added after its air date with no snapshot never earns it; a pre-premiere add with no snapshot does.
  - The round is frozen: adds after the freeze don't change `visionary_rounds`, and a second run awards nothing new.
  - Settings: changing `visionary_big_trackers` through `site-setting` changes the next round only; the change is validated (big 0 is refused).
- `tests/test_notifier_loops.py`: `_badge_nightly_loop` runs, records its run, and stops when disabled with `task_runs.disable_task("badge_nightly")`.
- `tests/test_task_runs_state.py`: the new key is listed and its interval defaults to 1440.
- `tests/test_badges_visionary_property.py` (property): the cut-off equals a brute-force rank over random add orders.
- `tests/test_admin_pages.py`: the Periodic Tasks page lists `badge_nightly`; the Site Settings page shows the three settings.
- Migration: `tests/test_migration_visionary.py` (new, modelled on `tests/test_migration_watch_screen.py`).

### Docs
- `docs/design-decisions.md`: "Visionary" entry with the settings table and the freeze rule.
- `docs/badges-and-wrapped.md`: no change unless a decision changes.
- Changelog: "Visionary badge: the first trackers of a show that grows big on Renar".

### Done when
- [ ] A show that crosses the threshold freezes its round and awards Visionary to the early entries only.
- [ ] The three settings are editable in the admin panel and validated.
- [ ] `badge_nightly` runs, records a run and can be switched off.
- [ ] The full suite passes with the 100% branch coverage gate.

## 98. Let users save another user's list

[Blocking for 1.0]

**Why:** a list belongs to its owner, and nobody else can read it today: `GET /lists/{list_id}` (`src/renar_backend/routers/lists.py` line 116) and the other list routes call `_owned_list_or_404` (line 70), which answers 404 unless the caller owns it, and `List` (`src/renar_backend/models.py` line 1812) has no visibility field. The Tastemaker and list badges (items 99 and 100) and the saved-lists section (frontend item 94) need people to save a list and come back to it, so saving needs a public list and a count. Brief: "save or follow" is one concept here; this item calls it saving, and the frontend's "Save another user's list" matches it.
**Goal:** a user can make a list public, another user can save it, see it in a saved-lists section, and the owner sees how many people saved it. Blocks and banned accounts hide it.

### Behaviour
- A list is private by default. `PATCH /lists/{id}` accepts `is_public` (boolean); existing lists are private after the migration.
- A public list can be read by anyone who may see its owner (`visible_user_or_404`, `src/renar_backend/routers/social.py` line 47): blocks and banned accounts behave as they do for profiles. A private list answers 404 to anyone but the owner, as now.
- `PUT /lists/{id}/save` saves a public list of another user. It is idempotent: saving again changes nothing and answers 200. Saving your own list answers 422 "You own this list". A list you can't see answers 404.
- `DELETE /lists/{id}/save` removes the save. Idempotent.
- `GET /lists/saved` lists the caller's saved lists, paged with the list-endpoint paging chosen in item 91 (its `limit` and `offset`, or the fixed page size).
- `GET /users/{user_id}/lists` lists another user's public lists (owner-visible rules above), paged the same way.
- `save_count` (the number of users who saved the list) is part of every list the owner sees, and of the public list response. It counts every save, whoever the saver is, because it is the owner's own number.
- Notification: the first save of a list by a user notifies its owner: kind `list_saved`, `media_item_id` NULL. A later save/unsave/save again creates no second notification, because `list_saves` is unique per (user, list) and the notification is written only when that insert returns a row.
- A removed save doesn't notify anyone. A list whose owner makes it private again: saves stay in the table, but `GET /lists/saved` hides it (404-equivalent: omitted from the list) until it is public again.
- Notification text in every backend language (en, gl, pt, es, eo), built from the list's name.

### Out of scope
- Following a user, or any feed of saved lists.
- Editing another user's list.

### Implementation
1. `src/renar_backend/models.py` `List` (line 1812): add `is_public` (Boolean, default false, not NULL).
2. `src/renar_backend/social/list_saves_models.py` (new; `models.py` is already over the 500-line file limit, so new tables don't go there). Table `list_saves`: `user_id` (FK users, ON DELETE CASCADE), `list_id` (FK lists, ON DELETE CASCADE), `created_at`; primary key `(user_id, list_id)`. BCNF: the pair is the key and `created_at` depends on it only.
3. New Alembic revision: `lists.is_public` (default false) and `list_saves`. Downgrade drops both.
4. `src/renar_backend/social/list_saves.py` (new): `save_list(db, user, list_id) -> bool`, `unsave_list(db, user, list_id) -> bool`, `saved_lists(db, user, limit, offset)`, reusing `visible_user_or_404` and `hidden_filter` from `src/renar_backend/social/blocks.py` (line 50) for the lists of hidden owners.
5. `src/renar_backend/routers/lists.py`: `get_list` (line 116) and the owner check (line 70) allow a public list for any visible owner; new routes `PUT /lists/{list_id}/save`, `DELETE /lists/{list_id}/save`, `GET /lists/saved`; `GET /users/{user_id}/lists` goes in `routers/lists.py` too, to keep the list code in one place.
6. `src/renar_backend/schemas/lists.py` (or the file that holds `ListOut`): `is_public` and `save_count` on `ListOut` and `ListDetailOut`, with `response_model` unchanged elsewhere.
7. `src/renar_backend/social/notifier.py` or `social/list_saves.py`: the `list_saved` notification, text in `src/renar_backend/social/list_texts.py` (new) for the five languages.
8. `src/renar_backend/users/accounts.py` `_delete_lists_and_reviews` (line 127): deleting a list or an account removes its saves (the cascade does the rows; the explicit delete is for the purge log). A deleted saver's rows go with the saver's account (`_delete_activity`, line 97).
9. `docs/design-decisions.md`: "Saving other people's lists": why a public flag, why saves are counted, why a private-again list keeps its saves.

### Tests
- `tests/test_list_saves.py` (integration, with `make_user`, `alice`, `bob`):
  - A private list answers 404 to bob; after `PATCH is_public: true` bob reads it.
  - Bob saves alice's public list (200), again (200, no second notification), and sees it in `GET /lists/saved`.
  - Saving your own list answers 422.
  - Alice's `save_count` is 1 after bob's save and 0 after the unsave.
  - Alice makes the list private: bob's `GET /lists/saved` no longer shows it; it reappears when public again.
  - A block (`POST` through `tests/test_social*.py` helpers) between alice and bob makes the save 404 and hides alice's lists from bob.
  - A banned alice answers 410 on `GET /users/{id}/lists`.
  - Paging: `limit`/`offset` walk returns each saved list once; out-of-range `limit` answers 422 (matching item 91).
- `tests/test_list_saves_race.py` (races): two concurrent saves by the same user give one row and one notification (`commit_elsewhere`).
- `tests/test_list_saves_contract.py` (contract): every new route's `response_model` matches its handler.
- `tests/test_migration_list_saves.py` (new): up and down; existing lists come out private.
- `tests/test_accounts*.py`: deleting alice removes her list, its saves; deleting bob removes his saves only.

### Docs
- `README.md` "Endpoints": the new routes and `is_public`.
- `docs/design-decisions.md`: the entry in Implementation 9.
- Changelog: "Lists can be public; other users can save a public list".

### Done when
- [ ] A private list is still invisible to others, and a public one is saved and listed.
- [ ] The notification is sent once per user and list.
- [ ] Blocks and bans behave as for profiles.
- [ ] The full suite passes with the 100% branch coverage gate.

## 99. Record where a library entry was added from

[Blocking for 1.0]

**Why:** Tastemaker (item 100) counts people who added a title after seeing it in your review or list, and nothing records that today: `POST /media` (`src/renar_backend/routers/media.py` line 435, body `LibraryEntryCreate` in `src/renar_backend/schemas/media.py` line 101) takes no source. The frontend's "send add source" (frontend item 95) needs a field to send.
**Goal:** a library entry added from a list or from a review stores that source, and an entry whose source is later deleted stays valid.

### Behaviour
- `POST /media` takes an optional `added_from`: `{"kind": "list", "id": <list id>}` or `{"kind": "review", "id": <review id>}`. Anything else answers 422.
- The source must be visible to the caller at the time of the add: a list the caller can see (its own, or a public list of a visible owner, item 98), or a review of a visible author on a title the caller is adding. Otherwise 422 "Unknown source", and nothing is saved.
- The entry stores one source, at most: `added_from_list_id` or `added_from_review_id` (both nullable; a CHECK allows at most one non-NULL). A title added from a review of a title the caller doesn't add (the title must match the review's title) is refused with 422.
- Deleting the source sets the column to NULL (`ON DELETE SET NULL`); the entry stays. A Tastemaker count then loses that person's add, which is accepted.
- `PATCH /media/{id}` doesn't change the source. Imports don't set it (they have no source).
- Responses don't show the source: `LibraryEntryOut` is unchanged, so no existing client sees a new field.

### Out of scope
- Showing the source to other users, and any history of adds (one source per entry, the latest add wins only at creation).
- Tastemaker counts (item 100).

### Implementation
1. `src/renar_backend/models.py` `LibraryEntry` (line 1332): add `added_from_list_id` (FK lists.id, NULL, ON DELETE SET NULL, indexed) and `added_from_review_id` (FK reviews.id, NULL, ON DELETE SET NULL, indexed); check constraint `(added_from_list_id IS NULL OR added_from_review_id IS NULL)`. BCNF: the entry determines its one source; the source's owner is derived through the list or review, so it isn't copied.
2. New Alembic revision (after item 98): the two columns, the indexes and the check.
3. `src/renar_backend/schemas/media.py` `LibraryEntryCreate` (line 101): optional `added_from` with a `kind` enum (list, review) and `id` (positive int); its validator refuses any other shape.
4. `src/renar_backend/catalog/entry_snapshot.py` (item 94): not changed; `src/renar_backend/routers/media.py` `create_media` (line 435) and `_add_entry` resolve the source with `social/list_saves.py` (item 98) for lists and a new `social/review_source.py` (new) for reviews, then store the id.
5. `src/renar_backend/routers/media.py` `refuse_wrong_type_fields` (already called in `create_media`): add the `added_from` checks alongside it, so every 422 for a bad body is in one place.
6. Frontend contract: the field is optional, so existing clients keep working. Document it in `README.md`.
7. `docs/design-decisions.md`: "Where an add came from": one source, nullable, deleted-source safe, and why the source owner isn't stored.

### Tests
- `tests/test_media_added_from.py` (integration):
  - An add from a visible list stores `added_from_list_id`.
  - An add from a review of a visible author on the same title stores `added_from_review_id`.
  - A review of another title is 422 and no entry is created.
  - A list that is private and not the caller's is 422 "Unknown source".
  - A blocked author's review is 422.
  - Both kinds at once, or an unknown kind, is 422.
  - Deleting the list sets `added_from_list_id` NULL and keeps the entry; deleting the review likewise.
  - The check constraint rejects both columns set (direct SQL in the test).
- `tests/test_media_added_from_contract.py` (contract): the `LibraryEntryCreate` schema and `LibraryEntryOut` match the handlers.
- `tests/test_migration_added_from.py` (new): up and down, existing entries NULL.
- `tests/test_media*.py` (existing): the add tests still pass without the field.

### Docs
- `README.md`: `POST /media` line names `added_from`.
- `docs/design-decisions.md`: the entry in Implementation 7.
- Changelog: "Adding a title can say which list or review it came from".

### Done when
- [ ] An add from a visible list or review stores the source; the invisible, mismatched and both-kinds cases answer 422.
- [ ] Deleting a source keeps the entry, with NULL.
- [ ] The full suite passes with the 100% branch coverage gate.

## 100. Award the social badges with high bars

[Blocking for 1.0]

**Why:** other people's reactions reward a creator, so the bars are high (owner decision, 2026-12-23: "social badges, high bars"): a review liked by many different people, a list saved by many, a list whose savers went on to watch its titles, Tastemaker (people who added titles after seeing your review or list), and followers. The brief's numbers are the ones below. Needs item 98 (saves) and item 99 (add source) first.
**Goal:** the badges appear on the shelf once their bar is met; each tier is its own row (item 95).

### Behaviour
- **Review liked** (subject: the title of the review, since a user has one review per title (`uq_review_user_title`, `models.py` line 1857); tiers 25, 100, 250): distinct users other than the author with a `review_likes` row `value = 1` on that review. Dislikes don't count.
- **List saved** (subject: the list; tiers 25, 100, 250): distinct users who saved the list (`list_saves`, item 98), other than the owner.
- **List watched** (subject: the list; tiers 25, 100, 250): distinct savers who, after saving, have a real-dated watch (any `date_origin` except `assumed`) of at least half of the list's titles. Half is `ceil(number of list items / 2)`; a list of one title needs that title. The badge counts people, so it is farmable only by people who really watch the list's titles.
- **Tastemaker** (no subject; tiers 25, 100, 250): distinct users other than the owner who added a title (a `media_items` row) with `added_from_review_id` pointing to one of the owner's reviews, or `added_from_list_id` pointing to one of the owner's lists (item 99).
- **Followers** (no subject; tiers 100, 500, 1000): distinct users in `follows` whose `followed_id` is the owner (`models.py` line 1759). Blocked users don't count while the block stands.
- Blocked users (either direction, `blocked_pair_ids` in `social/blocks.py`) never count toward any social badge, and a banned user's likes, saves and follows don't count.
- Counts are evaluated by the nightly job (item 97) and on each new like, save or follow (the `after_watch` hook doesn't cover them; the like, save and follow routes call `badges.hooks.after_social(db, owner_id)` after their commit). A failure there logs at ERROR under `renar_backend.badges` and the action still succeeds; the nightly job catches it up.
- Badges are never revoked: a like removed later keeps the earned tier.
- Notifications and the card follow item 95's rules (bronze notification only, silver/gold card and notification).

### Out of scope
- Any badge for reactions to comments, comment likes or review dislikes.
- The number thresholds beyond those above (settled as written here).

### Implementation
1. `src/renar_backend/badges/social.py` (new): `review_liked`, `list_saved`, `list_watched`, `tastemaker`, `followers`, each `(db, owner_id) -> list[Award]`, under 40 lines each, sharing the block filter from `social/blocks.py` (`hidden_filter`, line 50).
2. `src/renar_backend/badges/catalog.py` (item 95): add the five codes with their tiers and subjects (`review_liked` and `list_saved` and `list_watched` use `title_id` and `list_id`).
3. `src/renar_backend/badges/registry.py`: register the five evaluators; they are part of the nightly re-check (item 97) and the backfill, not the watch hook.
4. `src/renar_backend/badges/hooks.py`: `after_social(db, owner_id)`, called after the like, save, unsave, follow and unfollow commits in `routers/reviews.py` (the like route), `routers/lists.py` (the save routes, item 98), and `routers/social.py` (follow routes).
5. `docs/design-decisions.md`: why the bars are high and why the list-watched badge counts people, not watches.

### Tests
- `tests/test_badges_social.py` (integration):
  - Review liked: 25 distinct likes give tier 1; 24 don't; two likes from one user count once; a dislike doesn't count; the author's own like doesn't count.
  - List saved: 25 savers give tier 1; the owner's own save doesn't count.
  - List watched: 25 savers who watched at least half of the list after saving give tier 1; a saver who watched before saving doesn't count; a saver who watched only assumed dates doesn't count.
  - Tastemaker: 25 users who added titles from the owner's review or list give tier 1; the owner's own add doesn't count; a deleted source (item 99) no longer counts.
  - Followers: 100 distinct followers give tier 1; a blocked follower doesn't count; a banned follower doesn't count.
  - Badges are not revoked: an unfollow after tier 1 keeps the row.
- `tests/test_badges_social_property.py` (property): the list-watched half rule equals a brute-force count over random list sizes.
- `tests/test_badges_social_races.py`: concurrent likes reaching the threshold leave one row per tier.
- `tests/test_badges_contract.py`: the five new codes appear in `GET /badges/catalog`.

### Docs
- `docs/design-decisions.md`: "Social badges" with the bars.
- Changelog: "Social badges: reviews liked, lists saved and watched, Tastemaker and followers".

### Done when
- [ ] Each bar has a boundary test (24 and 25, 99 and 100, 499 and 500, 999 and 1000 for followers).
- [ ] Blocked and banned users never count.
- [ ] The full suite passes with the 100% branch coverage gate.

## 101. Build Wrapped and award the Year badge

[Blocking for 1.0]

**Why:** Wrapped is the year in numbers, shown as cards (frontend items 96 and 97). The owner's decisions (2026-12-23, `docs/badges-and-wrapped.md`): a preview in early December covering January to November, and the full year after 31 December; the local year (from `utc_offset_minutes`, UTC for web watches until B68); assumed dates left out and imported ones counted; free users see the latest Wrapped and premium users past years and card themes; the Year badge needs a marked watch in at least 10 of 12 months (settled after review: that is its only condition). First real Wrapped: December 2027, since prod data is pre-release until 1.0 (item 68).
**Goal:** a user opens Wrapped and sees the year's cards at once from a stored result; on 1 January the full year replaces the preview; the Year badge is earned when the year's months qualify.

### Behaviour
- Windows: the preview covers 1 January to 30 November of the current year and is offered from 1 December. The full result covers 1 January to 31 December and is offered from 1 January of the next year. The local year is the user's, from `utc_offset_minutes` (UTC when NULL).
- Watches with `date_origin = assumed` are left out; NULL, marked, bulk, edited and imported count.
- Cards (the data, one key each in the stored payload): minutes watched, episodes, films, books; the busiest month, weekday and hour; the top 5 shows and films by minutes; top genres; top actors by minutes of their titles (`title_people`, `PersonRole.cast`); the longest binge (item 95 rule, any real date); the longest streak of days (any real date, the `_streaks` logic moved in item 95); first and last watch of the year; platforms as a percentage of watches (`provider_id`) and screens (`screen`); the average rating, the highest rated new show, and ratings against the community's (`Title.rating_sum`/`rating_count`); new shows started, shows finished and shows dropped in the year (from `status_changes`, NULL dates excluded); badges earned in the year (`user_badges` with `earned_at` in the window); the rank card (the ranking of `_compute_ranking` in `routers/stats.py` line 332), shown only to premium users, since the ranking itself is a premium feature.
- Caching: the first open of a window computes the result once and stores it; a later open reads the stored result. The preview result is replaced by the full one on the first open after 31 December (or by the nightly job, item 97). The stored result never changes after the full one is stored.
- Year badge: awarded by the nightly job on or after 1 January to every user with at least 10 distinct local months (of 12) containing a `marked` watch in that year. Tier = the year (one row per year, `badge_code = wrapped_year`). It is awarded with the full result, for every user, whether or not they open Wrapped. Earned at: the time of the award job's run.
- Access: `GET /wrapped` answers the latest Wrapped the user may see (the current preview in December, else the last full year), free for everyone. `GET /wrapped/years` answers the years the user may see: the latest one for a free user, every stored year for a premium user. `GET /wrapped/{year}` answers a year: the latest is free; an earlier year needs premium (403 for a free user, the refusal of item 95). A year with no data answers 404.
- Themes: `PUT /wrapped/theme` (premium, feature `wrapped_themes`) stores the theme name in `user_wrapped_settings`; the theme names come from the frontend's list (frontend item 97), validated against a backend constant.
- Premium features: `wrapped_themes` and `wrapped_past` are added to `PremiumFeature` (`users/premium.py` line 93).
- A user with no watches in the window gets a Wrapped with empty cards (no error), and no year badge.
- Logging: each computation logs its user id, year and window at INFO under `renar_backend.wrapped`; a failed computation logs at ERROR and the route answers 503 with a retry message, never a half-filled result.

### Out of scope
- The card images and the swipe UI (frontend items 96 and 97).
- Wrapped for any year before the feature exists (the first full one is 2028; there is no 2026 Wrapped).

### Implementation
1. `src/renar_backend/wrapped/` (new package): `windows.py` (preview and full windows, local year), `compute.py` (the cards, each a function under 40 lines), `store.py` (read or compute-and-store), `cards.py` (the card keys and their order, as one constant used by the tests and the contract), `year_badge.py` (the Year badge rule), `routes` in `src/renar_backend/routers/wrapped.py` (new).
2. New tables, in `src/renar_backend/wrapped/models.py` (new; the wrapped tables are not badge tables):
   - `wrapped_results`: `user_id`, `year`, `covers` (`preview` or `full`), `computed_at`, `payload` (JSONB). Primary key `(user_id, year)`. BCNF exception: `payload` is a stored snapshot of derived data; `(user_id, year)` determines it, and it can't be re-derived once a watch is edited after the year ends. This is the documented exception (`docs/design-decisions.md`, "Wrapped snapshot").
   - `user_wrapped_settings`: `user_id` (PK), `theme` (String 40, NULL).
3. `src/renar_backend/badges/catalog.py`: add `wrapped_year` (subject none, tier = year, card rule: card and notification).
4. `src/renar_backend/badges/nightly.py` (item 97): the Year badge call on or after 1 January, for each user, through `award`.
5. `src/renar_backend/users/premium.py` line 93: `wrapped_themes`, `wrapped_past`.
6. `src/renar_backend/main.py`: register the router.
7. `src/renar_backend/schemas/wrapped.py` (new): `WrappedOut` with one field per card key, and `response_model` on every route.
8. `src/renar_backend/users/accounts.py` `delete_account` (line 169) and the item 68 wipe list: `wrapped_results` and `user_wrapped_settings` are per-user data, so they are deleted with the account and listed in `docs/release-1.0-wipe.sql` (item 68).
9. `src/renar_backend/wrapped/export` is not changed; item 89 decides whether an export restores Wrapped (it doesn't: it is derived).
10. `docs/design-decisions.md`: "Wrapped": the windows, the local-year rule, the stored snapshot and its BCNF exception, the Year badge rule, the rank card premium gate, and "no 2026 Wrapped".
11. `README.md`: the endpoints.

### Tests
- `tests/test_wrapped_windows.py` (unit): the preview opens 1 December and not 30 November; the full result opens 1 January; a `utc_offset_minutes` of +540 moves a watch at 23:30 UTC on 31 December into the next local year; NULL uses UTC.
- `tests/test_wrapped_compute.py` (integration): each card key with a small fixed history (minutes, episodes, films, months, top 5, platforms, screens, the rating comparisons, new/finished/dropped shows); an `assumed` watch is excluded; an imported one is included; an empty history gives empty cards.
- `tests/test_wrapped_api.py` (integration): `GET /wrapped` for a free user in December gives the preview; a free user gets 403 for an earlier year; a premium user gets every stored year; a year with no data is 404; `PUT /wrapped/theme` is 403 for free and stores the theme for premium; an unknown theme is 422.
- `tests/test_wrapped_store.py`: the first open computes and stores; a second open reads the stored row (the compute function is not called again: monkeypatch and assert the call count); the first open after 31 December replaces the preview with the full result; a stored full result is never overwritten.
- `tests/test_wrapped_year_badge.py`: 10 months with a marked watch earn the badge; 9 don't; an assumed watch doesn't count; the row's tier is the year.
- `tests/test_wrapped_contract.py` (contract): every route's `response_model` matches the handler; the card keys match `cards.py`.
- `tests/test_wrapped_property.py` (property): the monthly count equals a brute-force count over random watch dates and offsets.
- `tests/test_wrapped_failure.py`: a failing computation logs at ERROR under `renar_wrapped` and the route answers 503 with nothing stored.
- `tests/test_migration_wrapped.py` (new): up and down for both tables.
- `tests/test_accounts*.py`: deleting an account removes its Wrapped rows and theme.

### Docs
- `docs/design-decisions.md`: the entry in Implementation 10.
- `docs/badges-and-wrapped.md`: no change in this item.
- `README.md`: the endpoints.
- Changelog: "Wrapped: the year in numbers, previewed in December and complete after 31 December; the Year badge".

### Done when
- [ ] The windows are right on 30 November, 1 December, 31 December and 1 January, with a local-offset case.
- [ ] A stored Wrapped is read, not recomputed, on the second open.
- [ ] The Year badge needs 10 of 12 months and is awarded to every qualifying user.
- [ ] Free users get the latest Wrapped only; premium users get past years and themes.
- [ ] The full suite passes with the 100% branch coverage gate.
