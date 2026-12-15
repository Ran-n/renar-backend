<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/11/09 11:43:55.623794
+ Revised: 	2026/12/15 18:39:38.818560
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
| **19** | **35** |

Next item number: 94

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
- [93. Decide how far moderators and phone sessions reach in the admin panel](#93-decide-how-far-moderators-and-phone-sessions-reach-in-the-admin-panel)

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

**Owner decision needed:** this changes the request the app sends (renar-frontend must ask for the password), so the two repos ship it together. Found by the 2026-12-13 release sweep.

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

**Owner decision needed:** which of the parts below a re-import must bring back. Found by the 2026-12-13 release sweep.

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

**Owner decision needed:** keep other people's replies, or delete them and tell their authors. Found by the 2026-12-14 release sweep.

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

**[Blocking for 1.0]** · Area: API · **Owner decision needed:** which shape (A or B below). Found by the 2026-12-15 sweep.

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

## 93. Decide how far moderators and phone sessions reach in the admin panel

**[Blocking for 1.0]** · Area: Admin · Found by the 2026-12-15 sweep. Needs the owner's decision before building.

**Why:** three admin rules don't match what the code says about itself:
1. `src/renar_backend/routers/admin/_roles.py` says a moderator can't act on a role holder's account, and `_guard.py` refuses account routes whose `user_id` is a role holder. But the content routes take a comment, review or report id, not a user id, so a moderator can still delete or dismiss a comment or review written by an admin or another moderator, and resend a moderation decision about one.
2. The 2026-12-08 decision in `docs/design-decisions.md` lets a paired-phone session (not strong) set passwords, edit accounts and grant premium. Phone sessions also reach the site settings (exempt IPs, `trust_proxy_headers`), `POST {ADMIN_PATH}/update` (the one-click server update), account deletion and verification grants, which that decision doesn't name.
3. `POST {ADMIN_PATH}/devices/{id}/remove` has no `require_strong`, so a phone session can unpair other devices, the browser's paired devices included.
**Goal:** each of these is either allowed on purpose (and written down) or refused.

### Behaviour
- Owner picks, per point: allowed (document why) or refused (403 for moderators; the "needs a strong sign-in" answer `require_strong` gives for phone sessions).
- Suggested default, to check with the owner: moderators can't touch content written by a role holder (matches `_roles.py`); site settings, update, account deletion and device removal need a strong session; verification grants follow premium grants.

### Out of scope
- Password, account edit and premium grants from a phone: already decided (2026-12-08).

### Implementation
1. `routers/admin/_guard.py`: for comment, review and report routes, load the content's author and refuse a moderator when the author is in `AdminAccount`.
2. `routers/admin/settings.py`, `routers/admin/update.py`, the account-deletion and verification routes in `routers/admin/users.py`, and `routers/admin/devices.py` remove: add `require_strong` where the owner chose "refused".

### Tests
- `tests/test_admin_roles.py`: a moderator deleting or dismissing a role holder's comment or review gets 403; a plain user's still works.
- `tests/test_admin_devices*.py` / `tests/test_admin_settings.py`: a phone session gets the strong-sign-in refusal on each route the owner closed; a browser session still works.

### Docs
- `docs/design-decisions.md`: extend the 2026-12-08 entry with the full list of what a phone session may do; add the moderator content rule. Changelog: "Moderators can't act on content written by an admin or another moderator; <routes> need a full sign-in from a phone".

### Done when
- [ ] The owner's choice for each of the three points is written in `docs/design-decisions.md`.
- [ ] The tests above pass, and the full suite is green.
