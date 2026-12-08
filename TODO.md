<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/11/09 11:43:55.623794
+ Revised: 	2026/12/08 14:47:34.941001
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
| **20** | **34** |

Next item number: 83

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
- [71. Give every panel action a server command](#71-give-every-panel-action-a-server-command)
- [77. Authenticator code at app login: optional for users, required for admins](#77-authenticator-code-at-app-login-optional-for-users-required-for-admins)
- [78. Make usernames unique regardless of case, spaces and look-alike letters](#78-make-usernames-unique-regardless-of-case-spaces-and-look-alike-letters)
- [79. Answer "is this username free?" for the signup's live check](#79-answer-is-this-username-free-for-the-signups-live-check)
- [80. Count requests in memory and write the counters in batches](#80-count-requests-in-memory-and-write-the-counters-in-batches)
- [81. Put time limits on database statements and idle transactions](#81-put-time-limits-on-database-statements-and-idle-transactions)
- [82. Sign-check git-mode self-updates and check both forges](#82-sign-check-git-mode-self-updates-and-check-both-forges)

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

## 71. Give every panel action a server command

[Blocking for 1.0]

Area: Admin / CLI

**Goal:** every account and admin task the panel (or the app) can do can also be done from the server shell with one
`uv run <command>`, so prod can be run over SSH alone (a fresh prod with no admin yet, a broken panel, a script).

**Why:** the owner asked for "commands for everything" (2026-12-06), when no command could make an account and the
first admin had to be registered through the app. `user-create` (0.27.0) was the first; this item covers the rest.

**Today:** the commands are `admin-unban <ip>`, `admin-grant`, `admin-revoke`, `admin-list`, `admin-reset-totp`
(`admin_cli.py`), `user-create` (`user_cli.py`), `backup-pull`, `deploy-prod` and `renar-backend-sign`. The panel's
write routes (`src/renar_backend/routers/admin/`) with no command yet:
- Users: delete (`/users/{id}/delete`), ban and unban, edit (username/email), set a password (`/password`), cancel a
  deletion, reset the login limit, reset onboarding, verify / unverify / deny verification, whitelist and unwhitelist
  reviews, give and revoke premium.
- Invites: create, revoke, delete, restore, reset uses, restore expiry.
- Moderation: delete or dismiss a reported comment, review or user; resend a decision email; delete a ban.
- Site: change a setting (`/settings`), toggle a periodic task and set its interval, toggle premium for everyone,
  send the legal-notice email, list and delete app releases.

### Behaviour
- Each command calls the same function the panel route calls (move the route's logic into a `users/` or
  service module first where it lives inside the route), so the shell and the panel can't drift apart.
- Naming: `user-<verb>` for one account (`user-delete <username>`, `user-ban <username> [--reason]`,
  `user-password <username>`, `user-premium <username> --until <date>|--forever|--revoke`, …), `invite-<verb>`,
  `site-setting <name> [<value>]` (no value prints it), `app-release-list` / `app-release-delete <id>`.
- Same conventions as `admin_cli.py`: result on stdout, a refusal as one line on stderr with exit 1, usage errors
  exit 2; a password is never an argument (typed twice, stdin, or `--generate-password`, as `user-create`).
- Each one logs what it did with the account id (never a password or an email), as the panel's action log does; if
  the panel records the acting admin, the command records `shell` as the actor.
- Destructive ones (`user-delete`, `invite-delete`, `app-release-delete`) ask `Type the username to confirm` on a
  terminal and take `--yes` for scripts.

### Implementation
1. Group the commands by subject in modules beside `user_cli.py` (`invite_cli.py`, `moderation_cli.py`,
   `site_cli.py`), each under 200 lines; add each to `[project.scripts]`.
2. For each route listed above: extract its logic if needed, call it from the route and the command.
3. `README.md`: one table of every server command (name, what it does, example) in the admin section, replacing the
   prose list.

### Tests
- Per command, on the real Postgres schema: it does the same thing as its panel route (assert the same rows), each
  refusal exits 1 with its line, `--help` exits 0 through the entry point; a confirm prompt answered wrong changes
  nothing.
- A test that lists the panel's write routes and fails when one has no command (a mapping route → command in the test,
  so a new route without a command breaks the build).

### Docs
- `README.md` command table; `docs/design-decisions.md`: why every panel action has a command and both share one
  function; Changelog: one line per new command group.

### Done when
- [ ] Every route listed above has a command, and the route-coverage test passes.
- [ ] The README table lists every command.
- [ ] The full suite passes with the coverage gate.

## 77. Authenticator code at app login: optional for users, required for admins

Area: Auth / Security

**Goal:** any account can turn on an authenticator in the app; once it has one, signing in to the app asks for its
code (or a recovery code) after the password. Every admin (any account with a role) must have one: an admin without
one is made to set it up at the app's next sign-in, as the panel already does.

**Why:** the owner asked for it on 2026-12-07 ("if an admin account has otp then require it on the normal login
too"; "otp is asked to those that have it setup or required for admins"). Today an admin's password alone can't open
the panel, but it opens the same account in the app: its library and profile, and changing the email or the password
there takes the account away from its owner, admin role included.

**Today:** `POST /auth/login` (`routers/auth.py`) returns a `Token` after the password alone. The only authenticator
is the panel's, stored per admin in `admin_accounts.totp_secret_enc` (sealed, `users/admin_crypto.py`), with
`totp_last_step` (replay lock) and the recovery codes in `users/admin_recovery.py`; the panel's two-step sign-in is in
`routers/admin/login.py` and `login_code.py`. Other routes that hand out a token: `POST /auth/change_password`, and the
email-confirmation flow; `GET|POST /auth/account-deletion` takes a password.

### Behaviour
- One authenticator per account, shared by the panel and the app: setting it up in either place covers both;
  `admin-reset-totp` clears it for both.
- `POST /auth/login` for an account with an authenticator answers `401 {"detail": "code_required", "challenge": …}`
  instead of a token; a short-lived challenge (ten minutes, one account) plus the code at `POST /auth/login/code` gives
  the token. A wrong code is a login failure (same per-account limit and IP strike as a wrong password); a used time
  step is never accepted again; a recovery code works once.
- An account with a role and no authenticator gets `403 {"detail": "authenticator_required", "challenge": …}`; the
  challenge opens only the set-up endpoints (`POST /auth/authenticator/begin` → secret + otpauth URI,
  `POST /auth/authenticator/confirm` with a code → token + the ten recovery codes, shown once).
- A signed-in user can set one up, see how many recovery codes are left, make new ones (needs a current code) and
  turn it off (needs a current code; refused for an account with a role).
- No route hands out a token on the password alone for an account with an authenticator: change_password, the
  email-confirmation result and the account-deletion page all need the code too.
- Granting a role to an account without one doesn't block the grant; the next sign-in (panel or app) forces set-up.

### Out of scope
- The app's screens (renar-frontend's matching item).
- Email or SMS codes: authenticator apps only.

### Implementation
1. Migration: move `totp_secret_enc`, `totp_version`, `totp_last_step` and the recovery codes from `admin_accounts` to
   a per-user table (`user_authenticators`, BCNF, one row per user), keeping every admin's current secret; the panel
   reads it from there.
2. `users/authenticator.py`: the shared set-up, check (step lock) and recovery logic now in `admin_login.py`,
   `admin_enrol.py` and `admin_recovery.py`, used by the panel and `routers/auth.py`.
3. `routers/auth.py`: the code step, the set-up and management routes, the challenge token (its own JWT audience).
4. The token-issuing routes listed under Today: check the code where the account has one.

### Tests
- Login: no authenticator → token; with one → `code_required`, right code → token, wrong → 401 + strike, replayed
  step → 401, recovery code once; an admin without one → `authenticator_required`, set-up → token + codes.
- The challenge opens nothing else and expires; a full token can't be used as a challenge, nor the reverse.
- Panel set-up then app login needs the same code (and the reverse); `admin-reset-totp` clears both.
- Turning it off: needs a code; refused with a role. Every token route refuses the password alone.
- The migration keeps an existing admin's secret: the same code works before and after.

### Docs
- `README.md` (auth endpoints, admin sign-in), `docs/design-decisions.md` (one authenticator per account, why admins
  must have one), `docs/anti-abuse.md` (code failures). Changelog: "Accounts can turn on an authenticator; the app's
  login then asks for its code, and admins must have one".

### Done when
- [ ] An admin signing in to the app with only the right password gets no token.
- [ ] A user can turn the authenticator on and off, and login asks for it only while it is on.
- [ ] The full suite passes with the coverage gate.

## 78. Make usernames unique regardless of case, spaces and look-alike letters

[Blocking for 1.0]

Area: Auth / Accounts

**Why:** usernames are unique only by their exact spelling. `users.username` has `unique=True` (`models.py`, `User`),
and every check compares with `==`: signup (`users/registration.py` `identity_taken`), the app's rename
(`routers/auth.py` `_rename`), the panel's rename (`routers/admin/users.py` `_clean_username`), sign-in
(`users/credentials.py` `find_account`), the deleted-name cooldown (`users/credentials.py` `username_on_cooldown`),
the admin sign-in (`users/admin_login.py`), `users/admin_accounts.py` and the Renar import (`users/renar_import.py`
`_account_id`). So `Alice`, `alice` and `alice ` (trailing space, the `Username` type in `schemas/common.py` doesn't
trim) can be three accounts, and `аlice` with a Cyrillic `а` passes as a fourth. Anyone can take a name that looks
exactly like someone else's and comment or share as them. Found 2026-12-08 when the owner asked how a free username
is checked at signup; the owner chose to do it after the 0.28.0 release.

**Goal:** a username that differs from an existing one (or one in its 30-day cooldown) only by letter case, by
surrounding spaces or by look-alike letters is refused as taken. Each account keeps the spelling its owner typed
for display, and signing in works with any case.

### Behaviour
- Signup, the app's rename and the panel's rename trim surrounding whitespace before any check; the trimmed name is
  what is stored.
- `bob` is refused when `Bob` exists (409 "Username or email already taken" at signup, "Username already taken" on a
  rename), and the same for a name released less than `username_cooldown_days` ago in any case.
- A name that mixes scripts (Latin with Cyrillic or Greek) or that is confusable with an existing name under the
  Unicode skeleton of UTS #39 (`аlice` vs `alice`) is refused like a taken one.
- An account renamed to a different case of its own name (`bob` to `Bob`) is allowed.
- Sign-in with `BOB` opens `bob`'s account; the e-mail address still wins over a username, as today.
- Two signups racing for `Bob` and `bob` at the same moment: one is created, the other gets the 409 (the database
  index decides, through `_conflict_as_409`).
- Existing accounts that already clash keep working until the operator resolves them; the migration refuses to add
  the index while clashes remain and lists them.

### Out of scope
- Changing the allowed length (3-50) or the "no `@`" rule.
- Renaming existing accounts automatically.
- Search (`routers/social.py` already uses `ilike`).

### Implementation
1. `src/renar_backend/users/username_key.py` (new): `username_key(name: str) -> str`, which returns the UTS #39
   skeleton of `name.strip().casefold()` after NFKC, and `mixed_script(name: str) -> bool`. Use a maintained
   confusables library, checked against its official docs and pinned with `uv add`; if none fits, vendor the
   Unicode `confusables.txt` mapping with its version and licence noted. Log nothing (it runs on every check).
2. `src/renar_backend/models.py` `User`: add `username_key: Mapped[str] = mapped_column(String(50), unique=True,
   index=True)`; `ReleasedUsername`: add `username_key` (indexed, not unique). Keep `username` unique too.
3. `alembic/versions/<rev>_username_keys.py`: add both columns nullable, fill them with `username_key()` row by row,
   query for duplicate keys in `users`; if any, raise with the list of clashing usernames and ids and tell the
   operator to rename one of each pair in the panel (Users, edit; `user-rename` arrives with item 71) and run the
   upgrade again; then set
   NOT NULL and add the unique index. Downgrade drops the columns. Within the clean-code limits (helpers per step).
4. `src/renar_backend/schemas/common.py` `Username`: strip surrounding whitespace before the length checks
   (`StringConstraints(strip_whitespace=True)`, as `TrimmedStr` does), and refuse `mixed_script()` names with a clear
   message in `constants.py` next to `USERNAME_NO_AT`.
5. Compare by key everywhere: `registration.identity_taken`, `routers/auth.py` `_rename` (allow the user's own key),
   `routers/admin/users.py` `_clean_username` (strip, mixed-script check, key), `credentials.find_account`,
   `credentials.username_on_cooldown`, `users/admin_login.py`, `users/admin_accounts.py`,
   `users/renar_import.py` `_account_id`, `_test_server.py`. Set `username_key` wherever `username` is set
   (`registration.new_user`, both renames, `users/accounts.py` where `ReleasedUsername` is written).
6. Grep `User.username ==` and `ReleasedUsername.username` again afterwards; none may be left outside display code.

### Tests
- `tests/test_username_key.py`: the key folds case, trims, maps `а` to `a`, leaves distinct names distinct; mixed
  scripts detected; a property test that the key is idempotent.
- `tests/test_auth.py` (or a new `tests/test_username_uniqueness.py`): signup refused for `bob` after `Bob`, for
  ` bob ` (stored trimmed when free), for `bоb` with a Cyrillic `о`; rename to another case of one's own name
  allowed, to another account's name in any case refused; sign-in with `BOB` works.
- `tests/test_username_cooldown.py`: a released `Bob` blocks `bob` until the cooldown ends.
- `tests/test_admin_users.py`: the panel rename trims, refuses a clash in any case.
- The race: two threads register `Bob` and `bob`; exactly one 201, one 409.
- `tests/test_migration_*`: upgrade fills keys; with a clash seeded it stops and names both accounts; downgrade
  works (use `_migration_helpers.ScratchSchema`).

### Docs
- `README.md` (account rules) and `docs/design-decisions.md`: a section "Usernames compare by a key" with the reason
  (impersonation), the library chosen and why.
- Changelog: "Usernames that differ only by letter case, surrounding spaces or look-alike letters count as the same
  name: signup and rename refuse them, and sign-in accepts any case".

### Done when
- [ ] Every path in Behaviour has a passing test.
- [ ] The migration stops on a seeded clash and names both accounts, and runs clean without one.
- [ ] No `User.username ==` comparison is left outside display code.
- [ ] Ruff, the limits test and the full suite with the coverage gate pass.

## 79. Answer "is this username free?" for the signup's live check

[Blocking for 1.0]

Area: Auth / Accounts

**Why:** the signup learns that a username is taken only after **Create account**: `POST /auth/register`
(`routers/auth.py` `register` → `_require_identity_free` → `users/registration.py` `identity_taken`) answers 409
"Username or email already taken", without saying which of the two, and the person guesses and submits again. The
owner chose on 2026-12-08 to check the username as it is typed, like GitHub's signup, after weighing the load: one
indexed lookup per check, a handful per signup. renar-frontend item 69 shows the result under the field. Do it after
item 78, whose comparison key this check uses.

**Goal:** `GET /auth/username-available?username=<name>` tells the app, without signing in, whether the name can be
registered right now, with the same rule as the signup itself.

### Behaviour
- Free name: `200 {"available": true, "reason": null}`.
- Taken in any case, spacing or look-alike spelling (item 78's key), or released less than `username_cooldown_days`
  ago: `200 {"available": false, "reason": "taken"}`. Taken and cooling down give the same answer, so the cooldown
  isn't revealed.
- A name the signup form would refuse (under 3 or over 50 characters after trimming, containing `@`, mixed scripts,
  a NUL byte): `200 {"available": false, "reason": "invalid", "message": "<the form's own message>"}`.
- Missing parameter: 422 as FastAPI gives it.
- Each IP gets `username_check_per_minute` checks a minute (default 60, an admin-panel setting next to the other
  anti-abuse limits); over it, 429 with `Retry-After`, and the request is not counted against the login and
  registration budget (`_AUTH_PATHS`), so typing never blocks the submit. An exempt IP isn't limited.
- The answer carries `Cache-Control: no-store`. The e-mail address is never checked here.
- Logging: DEBUG per check (no name logged at INFO: it is typed text), WARNING when an IP hits the limit.

### Out of scope
- Suggesting free alternatives.
- The registration rules themselves (item 78).
- A Bloom filter or other in-memory set in front of the database (considered 2026-12-08): the check is one indexed
  lookup of about a millisecond; a Bloom filter can't drop names whose cooldown ended, still needs the database for
  every "maybe", must stay in step with every signup, rename, deletion and restart across processes, and sent to the
  app it would let anyone test which names exist. Revisit only if metrics show these checks as real load.

### Implementation
1. `src/renar_backend/schemas/auth.py`: `UsernameAvailability` (`available: bool`, `reason: Literal["taken",
   "invalid"] | None`, `message: str | None`).
2. `src/renar_backend/users/registration.py`: `username_availability(name, db) -> UsernameAvailability`, validating
   through the `Username` type (the same messages as the form) and then item 78's key against `users` and the
   cooldown; reuse it inside `identity_taken` so the two can't drift.
3. `src/renar_backend/routers/auth.py`: the route, `response_model=UsernameAvailability`.
4. `src/renar_backend/models.py` `SiteSettings`, `config.py`, `site_settings.py` defaults, the admin settings form
   and an Alembic migration: `username_check_per_minute` (default 60).
5. `src/renar_backend/users/security.py`: a per-IP counter for `/auth/username-available` in the middleware, apart
   from `auth_hits`, answering 429 over the limit, skipping exempt IPs.
6. `tests/snapshots/api_surface.json`: accept the new route (`UPDATE_SNAPSHOTS=1`).

### Tests
- `tests/test_username_available.py`: free, taken in another case, taken with spaces, look-alike, cooling down
  (same answer as taken), each invalid reason with the form's message, missing parameter 422, `no-store` header.
- The limit: with the guard on, the 61st check in a minute is 429 and a following `POST /auth/register` from that IP
  still goes through; an exempt IP is never limited.
- A property test: for any string, `username_availability(...).available` is true exactly when a register with it
  (and a fresh e-mail) succeeds.
- Contract test picks up the response model; `-m integration` smoke-calls the route on the live server.

### Docs
- `README.md` API list and `docs/anti-abuse.md` (the new per-IP limit and why it is separate from the login budget).
- `docs/environment-variables.md`: `USERNAME_CHECK_PER_MINUTE`.
- Changelog: "`GET /auth/username-available` tells the signup whether a username is free as it is typed, with its
  own per-address limit".

### Done when
- [ ] Every Behaviour case has a passing test.
- [ ] The register route and the check use one function, proven by the property test.
- [ ] Ruff, the limits test and the full suite with the coverage gate pass.

## 80. Count requests in memory and write the counters in batches

**Why:** `UsageTrackingMiddleware` (`users/usage.py`) runs `_record` after every
tracked response: it opens its own session from the pool (5 + 10 overflow,
`database.py`), upserts the `endpoint_stats` row for (method, route, user) and,
for signed-in calls, the `request_days` row, then commits. Every anonymous call
to one route shares a single row (`UNIQUE NULLS NOT DISTINCT`), so a burst of
anonymous traffic (the image proxy, `/auth/login`) queues on that row's lock
while each waiting request holds a pool connection and one of the 80 worker
threads. Found by the 2026-12-08 sweep; not measured yet.
**Goal:** request counting costs no database round trip per request, and the
admin usage dashboard shows the same numbers, at most a few seconds late.

### Behaviour
- A request adds 1 to an in-memory counter keyed by (method, route template,
  user id or none, day); nothing is written during the request.
- A background flusher writes all pending counters every 5 seconds in one
  transaction (one upsert per key with `count = count + n`), and once more at
  shutdown.
- A failed flush is logged at ERROR with the number of hits it held and
  retried with the next batch (the hits are added back, not lost); after 3
  failed flushes in a row the oldest batch is dropped with an ERROR naming its
  size, so memory stays bounded.
- A deleted user's pending hits are attributed to no one, as today.

### Out of scope
- What is counted and how the dashboard reads it.

### Implementation
1. Measure first: run `uv run be` locally, fire 500 concurrent anonymous
   requests at one route (a short script with httpx and a thread pool), and
   write down the p95 latency and pool waits before the change.
2. `users/usage.py`: replace `_record` per request with a thread-safe
   `_Pending` map (a lock around a dict of counts) and a `flush()` that
   swaps the map out under the lock, then upserts outside it.
3. `main.py` lifespan: start the flusher task (every 5 s, `anyio` sleep loop)
   and call `flush()` once at shutdown, before the engine is disposed.
4. Repeat the step-1 measurement and record both numbers in
   `docs/design-decisions.md` (usage tracking section).

### Tests
- `tests/test_usage.py`: 50 calls produce one upsert of 50 after a flush;
  anonymous and signed-in keys stay apart; a failing flush keeps the hits for
  the next one; shutdown flushes; a deleted user's hits go to no one.

### Docs
- `docs/design-decisions.md`: the batching, the 5-second delay and the
  measurements. Changelog: "Request counting no longer writes to the database
  on every request".

### Done when
- [ ] The before/after measurements are in the design doc.
- [ ] The tests above pass with the full suite and its coverage gate.

## 81. Put time limits on database statements and idle transactions

**Why:** the app engine (`database.py`) sets only `connect_timeout=5`. A
runaway query, or a transaction left open by a bug, holds a pooled connection
(and its locks) until the server restarts. Found by the 2026-12-08 sweep.
**Goal:** a statement that runs too long, or a transaction idle too long, is
ended by Postgres and the request answers 503 with a logged error, while the
legitimately long jobs keep working.

### Behaviour
- Request handlers: `statement_timeout` and
  `idle_in_transaction_session_timeout`, values chosen in step 1.
- Background jobs that legitimately run long (imports, title merges, the
  account purge, backups, Alembic migrations) use a session or engine without
  the statement limit, or a larger one, named in the code with the reason.
- A timeout raises in the request; it is logged at ERROR with the route and
  answered 503 "The server is busy, please try again", never a 500.

### Out of scope
- Making slow queries faster (separate items if step 1 finds any).

### Implementation
1. Measure: turn on `log_min_duration_statement = 1000` on the dev database
   for a day of normal use, and time the long jobs above; pick limits about
   10 times the slowest normal request statement.
2. `database.py`: pass the limits through
   `connect_args={"options": "-c statement_timeout=... -c idle_in_transaction_session_timeout=..."}`
   for the request engine; add a second engine (or `SET LOCAL` per job) for
   the long jobs.
3. `main.py`: an exception handler for `sqlalchemy.exc.OperationalError` with
   SQLSTATE 57014 (query_canceled) that logs and answers 503.

### Tests
- A request running `SELECT pg_sleep(...)` past a lowered limit answers 503
  and logs; a long job's session is not limited; an idle transaction is ended.

### Docs
- `docs/design-decisions.md` and `docs/environment-variables.md` if the limits
  are configurable. Changelog: "Database statements and idle transactions have
  time limits".

### Done when
- [ ] The measured numbers and chosen limits are in the design doc.
- [ ] The tests pass with the full suite and its coverage gate.

## 82. Sign-check git-mode self-updates and check both forges

[Blocking for 1.0]

**Why:** a git checkout updates by fast-forwarding `origin/master` with no signature and no checksum check. `update_check.py` fetches `origin master` (lines ~183-184) and passes the commit range to the helper (lines ~212-218); `self_update.py` line ~194 runs `git merge --ff-only`. Tarball installs, by contrast, must carry a minisign signature from a built-in key and match a BLAKE3 sum (see item 69). A compromised or hijacked remote therefore becomes code the server runs, with no check. `docs/design-decisions.md` (section "Self-update: git checkouts fast-forward, everything else installs release tarballs") records this as deliberate; this item reverses that decision. The update feed also reads one source only: `update_release_url` in `config.py` (line ~122) points at GitHub's API alone, while the in-app updater spec requires GitHub and GitLab.
**Goal:** a git-mode update moves the code only when the release it moves to is signed by the built-in release key, and the update check reads GitHub and GitLab, so one forge being unreachable or lying does not decide the update.

### Behaviour
- Git mode fast-forwards to a target only when that target is a published release whose signed source archive matches the commit. Chosen approach: for the release tag, `git archive <tag>` must produce the same file contents as the release's `renar_backend-<version>.tar.gz`, and that tarball must pass the existing minisign check (`release_signature.py`) and the `.b3` BLAKE3 sum. Plain `master` commits that have no signed release are refused with a message saying so.
- The check runs before any file moves. A failed check changes nothing and reports `failed` at a step named `verify-source`.
- The update check queries the release list on GitHub and on GitLab (both configured URLs, in `config.py`). It offers the newest release that both forges report with the same tag and commit. If they disagree on the newest tag, it offers nothing and shows "the forges disagree about the latest release; try again later".
- One forge unreachable: the other one decides, with a log line naming the unreachable forge. Both unreachable: "Couldn't check for updates", retryable, as today.
- Tarball mode is unchanged.

### Out of scope
- Signing individual git commits or tags with GPG; the release key and the tarball signature remain the one trust root.
- Changing the release process itself (item 69 owns signing the releases).

### Implementation
1. `src/renar_backend/config.py` (line ~122): replace `update_release_url` with a list of feed URLs, GitHub's and GitLab's `releases` API, one per forge, with a `.env` override.
2. `src/renar_backend/update_check.py` (lines ~170-220, and the git branch near ~681): query every feed, pick the release both forges agree on, and log a WARNING per unreachable forge.
3. `src/renar_backend/self_update.py` (the git path, before `git merge --ff-only` at line ~194): fetch the release tarball for the target tag, run `release_signature.py` and the BLAKE3 check, compare `git archive <tag>` with the tarball's contents, and raise a `verify-source` failure on any mismatch.
4. `docs/design-decisions.md` (section "Self-update: git checkouts fast-forward, everything else installs release tarballs"): replace the "deliberate" statement with the approach above and its reason.
5. `docs/environment-variables.md`: document the feed override variable that replaces `UPDATE_RELEASE_URL`.

### Tests
- `tests/test_self_update_git.py`: a target without a signed release is refused and nothing moves; a valid signed release moves; a tarball whose contents differ from `git archive` is refused; a bad minisign or BLAKE3 sum is refused. Each refusal reports `failed` at `verify-source`.
- `tests/test_update_check_git.py`: one forge down still offers the release from the other; the two forges naming different newest tags offer nothing; both down reports the retryable error.
- `tests/test_update_check.py`: the configured feed list is read in order, and an empty list is refused at start-up.

### Docs
- `docs/design-decisions.md`: the new git-mode rule and why it replaces the old one.
- `docs/environment-variables.md`: the feed list variable.
- Changelog: "Git-checkout updates check the release signature before moving the code, and the update check reads GitHub and GitLab".

### Done when
- [ ] A git checkout refuses an unsigned `master` commit and says why, with no file changed.
- [ ] A checkout with a signed release updates, and the update log names the forge that answered.
- [ ] One forge being down still lets the update check answer.
- [ ] The tests above pass, and the design doc no longer calls the old behaviour deliberate.
