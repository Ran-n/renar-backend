<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 17:53:32.557730
+ Revised: 	2026/12/29 18:33:53.687185
-->

# User guide

[README](../README.md) · **User guide** · [Development guide](development.md) · [API reference](api.md) · [Environment variables](environment-variables.md) · [Anti-abuse](anti-abuse.md) · [Design decisions](design-decisions.md) · [Data safety audit](data-safety-audit.md)

How to install, update, back up and look after a Renar server. New here? Start with
[Install](#install), then [give your account the admin role](#setting-up-admin-sign-in).

[Install](#install) · [The Rust server](#install-the-rust-server-on-linux) · [Connect the app](#connect-the-app) · [Updating](#updating-the-server) · [Backups](#backups) · [The admin panel](#the-admin-panel) · [Admin sign-in](#setting-up-admin-sign-in) · [Server commands](#server-commands) · [Troubleshooting](#troubleshooting) · [Help](#help)

## Install

This is the older server, in Python. It stays in the repository until it is removed. For a new server, take
[the Rust server](#install-the-rust-server-on-linux): Renar's own runs it.

You need [uv](https://docs.astral.sh/uv/) (it fetches Python 3.14 itself), Git and a PostgreSQL server.

1. Create an empty database and a role that owns it:

   ```sql
   CREATE ROLE renar LOGIN PASSWORD 'choose-a-password';
   CREATE DATABASE renar OWNER renar;
   ```

2. Get the code and its packages:

   ```sh
   git clone https://github.com/Ran-n/renar-backend.git
   cd renar-backend
   uv sync --no-dev --locked
   cp .env.example .env
   ```

3. In `.env`, set `DATABASE_URL` to that database and `SECRET_KEY` to a long random value (the file says how to make
   one; the server refuses to start with the placeholder). Add a free `TMDB_API_KEY` to search films and series; books
   need no key. Every setting: [environment variables](environment-variables.md).
4. Create the tables and start the server, on port 8000:

   ```sh
   uv run --no-dev alembic upgrade head
   uv run --no-dev be
   ```

5. Open `http://127.0.0.1:8000/`: it answers with the server's version.
6. Make your account and give it the panel: `uv run --no-dev user-create <username> <email>`, then
   `uv run --no-dev admin-grant <username> admin`.

`uv run be` serves plain HTTP. For a server others reach, put it behind a reverse proxy that holds the HTTPS
certificate, and run it as a service that starts with the machine (under systemd, `ExecStart=` runs
`uv run --no-dev be` in the project folder).

## Install the Rust server on Linux

The [Rust server](rust-server.md) is one program, with nothing else to install but PostgreSQL. Releases carry it
from 0.33.0 on. It took the place of the [Python server](#install).

You need an x86_64 Linux with systemd and glibc 2.31 or newer (Debian 11, Ubuntu 20.04 or later), PostgreSQL 15 or
newer (it is tested with 17) with its client programs (`pg_dump`, `pg_restore`, `psql`) of the same version or a later one, and a
name that points at the computer, for HTTPS.

The client programs must be 17.6, 16.10, 15.14 or a later release of these versions, or any 18. Older ones
can be made to run commands by what is in the database when it is restored
([CVE-2025-8714](https://www.postgresql.org/support/security/CVE-2025-8714/),
[CVE-2025-8715](https://www.postgresql.org/support/security/CVE-2025-8715/)), so the updater refuses an update that would
need them. `pg_restore --version` says which one you have.

PostgreSQL also needs its extension `pg_trgm`, for searching people. It is in the contrib package: Debian and Ubuntu bring it
with the server, Fedora and Red Hat have it apart (`sudo dnf install postgresql-contrib`). The server adds it to the database
itself. This says whether it is there, with one line for yes:

```sh
sudo -u postgres psql -c "SELECT name FROM pg_available_extensions WHERE name = 'pg_trgm'"
```

1. Create the database and a role that owns it, with `sudo -u postgres psql`:

   ```sql
   CREATE ROLE renar LOGIN PASSWORD 'choose-a-password';
   CREATE DATABASE renar OWNER renar;
   ```

2. From the [newest release](https://github.com/Ran-n/renar-backend/releases/latest), download
   `renar-server-<version>-linux-x86_64` with its `.minisig`, and
   [check that it is genuine](../README.md#check-a-download). Later versions are checked for you.
3. Put the program where only root can change it:

   ```sh
   sudo install -D -m 0755 renar-server-<version>-linux-x86_64 /opt/renar/renar-server
   ```

4. Make the file with its settings, which only root reads, and open it with `sudoedit /etc/renar/renar.env`:

   ```sh
   sudo install -d -m 0700 /etc/renar
   sudo install -m 0600 /dev/null /etc/renar/renar.env
   ```

   It needs two lines. `openssl rand -base64 48` prints a good `SECRET_KEY`:

   ```sh
   DATABASE_URL=postgresql://renar@127.0.0.1:5432/renar
   SECRET_KEY=<the long random value>
   ```

   In the address, put a colon and the password of step 1 between `renar` and `@`. In a password, write `@` as `%40`,
   `:` as `%3A`, `/` as `%2F` and `%` as `%25`. Keep `127.0.0.1`: the updater isn't the account `renar`, so a local
   socket wouldn't let it in. For a database on another computer, see
   [TLS with the database](#tls-with-the-database). Every other setting, such as `TMDB_API_KEY` for films and series:
   [environment variables](environment-variables.md).
5. Install what runs and updates the server, and start both:

   ```sh
   sudo /opt/renar/renar-server units
   sudo systemd-sysusers renar-accounts.conf
   sudo systemd-tmpfiles --create renar-update.conf
   sudo systemctl daemon-reload
   sudo systemctl enable --now renar-server.service renar-update.path
   sudo systemctl enable renar-update-recover.service
   ```

   The second line makes the account the server runs as, `renar`, and `renar-postgres`, which runs PostgreSQL's
   programs for the updater. The first start makes the tables. `curl http://127.0.0.1:8000/` answers with the version.
6. Make your account and give it the panel:

   ```sh
   sudo renar user-create <username> <email>
   sudo renar admin-grant <username> admin
   ```

7. The server answers only on its own computer, so that nothing goes over the network unencrypted. A reverse proxy
   brings the others, over HTTPS. With [Caddy](https://caddyserver.com/docs/install), which gets the certificate
   itself, this is all of `/etc/caddy/Caddyfile`:

   ```
   renar.example.org {
       reverse_proxy 127.0.0.1:8000
   }
   ```

   Then sign in at `https://renar.example.org/admin`. The server takes each visitor's address from the
   `X-Forwarded-For` of a proxy on its own computer, which Caddy sends by itself, so leave **Trust X-Forwarded-For** in
   **Site Settings** off: that is for a server that Cloudflare calls directly. A proxy on another computer isn't believed:
   behind one, everybody would count as one visitor, and one person's mistakes would lock out all.
8. Let people sign up. The server asks Cloudflare Turnstile whether each of them is a person, and that needs two keys.
   **Without them nobody outside this computer can register** (the answer is a 503). Do one of these:
   - Make a free widget for your name at [Cloudflare Turnstile](https://dash.cloudflare.com/?to=/:account/turnstile), put
     its keys in `/etc/renar/renar.env` as `PROD_TURNSTILE_SITE_KEY` and `PROD_TURNSTILE_SECRET_KEY`, and run
     `sudo systemctl restart renar-server`.
   - Go without the check: `sudo renar site-setting turnstile_enabled off`, or **Turnstile captcha** in **Site
     Settings**. Then only the limits per address hold back who registers with a script.

**Where things are**

| Place | What it is |
|---|---|
| `/opt/renar/` | The program, and the one from before the last update (`renar-server.old`) |
| `/etc/renar/renar.env` | The settings. `sudo systemctl restart renar-server` after a change |
| `/var/lib/renar/` | The uploaded pictures and the logs. Back it up with the database, but without `admin.key` |
| `/var/lib/renar/admin.key` | What opens the admins' and users' authenticator secrets in the database. Keep its copy apart from the database's: whoever has both can make their codes |
| `/var/lib/renar-update/backups/` | The database as it was before each update, for 14 days |

**Another port or address:** put `SERVER_PORT=8100` or `SERVER_HOST=192.0.2.10` in `/etc/renar/renar.env` and restart the
server. The updater reads them there too, to see whether a new version answers. Don't put `--port` or `--host` in the
service: the updater wouldn't know, and refuses to update a server it can't find.

**The certificate of Renar's own server:** `api.renar.app` speaks HTTPS itself, without a proxy, with a certificate that
certbot renews at night. The server only looks for one of that name, so any other needs the proxy of step 7. From the
repository, once certbot's folder is where [the notes on it](rust-server.md#what-is-left) say:

```sh
sudo install -m 0644 scripts/deploy/certbot-renar.service scripts/deploy/certbot-renar.timer /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now certbot-renar.timer
```

`systemctl list-timers certbot-renar.timer` shows the next run, and `systemctl --failed` one that failed. `units --replace`
doesn't renew these two files: run the first two commands again after an update that changes them, as 0.35.0 does.

To change a service, use `sudo systemctl edit renar-server`, which keeps your lines apart from ours. Any
[server command](#server-commands) runs as `sudo renar <command>`.

### TLS with the database

To a database on the same computer (`127.0.0.1`, `localhost`, `::1` or a socket) the server speaks without TLS. To any
other it speaks with TLS when the database offers it, and without when it doesn't. `sslmode` at the end of
`DATABASE_URL` decides otherwise, for the server, its commands, the updater and PostgreSQL's programs alike:

| The address ends in | What it does |
|---|---|
| `?sslmode=disable` | Never TLS |
| `?sslmode=require` | Always TLS, whoever answers |
| `?sslmode=verify-full&sslrootcert=/etc/renar-tls/ca.crt` | Always TLS, and only with a server that has a trusted certificate for that name; the file is the certificate of the authority that signed it. Use it over a network you don't control |

**When the connection fails and the message names `?sslmode=`:** the database offers TLS that can't be used, such as
with an old certificate (X.509 version 1), or its `pg_hba.conf` lets the server in only with TLS (`hostssl`) or only
without (`hostnossl`). Unlike `psql`, the server doesn't try the other way by itself. Say which one with `sslmode`.

**Files named in the address** (`sslrootcert`, `sslcert`, `sslkey`) are read by the server, which is the account `renar`,
and by PostgreSQL's programs, which are `renar-postgres`: both must be able to read them, or updates are refused. They
can't be in `/etc/renar` or a home folder, which are closed to them, and PostgreSQL's programs take a private key only
when root owns it and nobody but its group can read it. Once step 5 has made the accounts:

```sh
sudo install -d -m 0755 /etc/renar-tls
sudo install -m 0644 ca.crt client.crt /etc/renar-tls/
sudo install -o root -g renar-postgres -m 0640 client.key /etc/renar-tls/
sudo usermod -aG renar-postgres renar
sudo systemctl restart renar-server
```

### Updating the Rust server

The panel's **Server Update** page shows the newest release, and **Update** installs it. The page follows it and then
says how it ended. The same by hand:

```sh
sudo renar update
```

It checks the release's signature, keeps the program there was, dumps the database, and stops the server only for the
change itself, usually a few seconds. A new version that doesn't answer in two minutes is taken back, with the database
as it was. After a power cut in the middle, the computer finishes or undoes the update when it starts.

**An update that changes the database ends every other connection of the server's role to it**, once the server is
stopped. That includes a `psql` you opened as `renar`, a backup that runs as `renar` and a `sudo renar` command: wait for
them first, or use another role, such as `postgres`.

| What the page or `journalctl -u renar-update` says | What to do |
|---|---|
| "This server has no updater installed" | Do step 5 above |
| "the updater didn't start" | `journalctl -u renar-update -u renar-update.path` says why; after many attempts in a short time, `sudo systemctl reset-failed renar-update.service renar-update.path`, then `sudo systemctl start renar-update.path` |
| "nothing was changed: space" | Make room; the dump, the old and the new program need it |
| "renar-server.new failed (exit status: 1)" | The new version can't use a setting; `journalctl -u renar-update` names it. See [From 0.34 to 0.35](#from-034-to-035) |
| "nothing was changed: database" | The database isn't as this version left it, or `renar` doesn't own all of it; the message says which |
| "the server that runs isn't found" | It listens somewhere else than `SERVER_HOST` and `SERVER_PORT` say; see "Another port or address" above |
| "is too old to restore a database safely" | Install newer client programs of PostgreSQL, see the start of this section |
| "there is no account renar-postgres" | `sudo /opt/renar/renar-server units`, then `sudo systemd-sysusers renar-accounts.conf` |
| "What … left in the database is kept" | The new version ran for a moment and may have saved something. It isn't in the database any more, but in the dump of that name in `/var/lib/renar-update/backups/`, for 14 days. The page says so until the next update |
| "`?sslmode=` in DATABASE_URL says whether to use TLS" | See [TLS with the database](#tls-with-the-database) |
| "server version mismatch" | `pg_dump` is older than the database: install the client programs of its version |
| "must belong to the account that updates" | Another account may write in the folder it names: `sudo chown root:root` it, and `sudo chmod go-w` |
| "going back failed" | The message says at which step; at `keep`, there was no room to keep what the new version saved, so nothing was put back yet. Mend that, then `sudo systemctl reset-failed renar-update-recover` and `sudo systemctl start renar-update-recover`. Without the first, systemd refuses the second once it was tried too often. The first may say that the unit isn't loaded, which does no harm |

An update replaces the program only, not the files that run it: systemd's units and the command `renar`. When a release
brings newer ones, `sudo /opt/renar/renar-server units` names those that differ from yours, and with `--replace` writes
over them. What you added with `systemctl edit` stays; what you wrote in the files themselves is lost.

**Without systemd**, or with other places: start the server with whatever you use, make `/var/lib/renar-update/asked`
(another folder with `UPDATE_DIR`), and run `renar-server update --control <program>` as root, who has to
own the program and that folder. It also needs an account `renar-postgres`, which may own nothing. Your program is called with `stop` or `start` and has to wait until that is done. Whenever
`asked/now` changes, somebody pressed the button. `renar-server update --help` lists the rest.

#### From 0.34 to 0.35

This update makes the first changes of the database that only the Rust server knows: the Python server can't be started
on it afterwards, nor can 0.34.0 ([going back](#going-back-to-0340)). Three things can stop it. Then the server goes on with the version you had and the database as it was:

- **A setting that the new version can't use.** The page says "renar-server.new failed (exit status: 1)", and
  `journalctl -u renar-update` names the setting. `EXEMPT_IPS` may hold IP addresses only now, no ranges or names. It is
  only the first value of **Exempt IPs** in **Site Settings**, so on a server that has run already you can delete its line
  from `/etc/renar/renar.env`. Then update again.
- **It names `pg_trgm`.** Install PostgreSQL's contrib package (above), then update again. If it still says that the account
  may not add the extension, do it as an administrator: `sudo -u postgres psql -d renar -c "CREATE EXTENSION pg_trgm"`.
- **Two accounts count as the same now.** The page says only "Update failed at migrate; rolled back to 0.34.0". The reason
  is in `journalctl -u renar-update`, and ends in pairs of account numbers:
  - "rename all but one of these accounts with the server you had, their names differ only by spaces: 12 = 40".
    Give one of each pair another name: `sudo renar user-edit <username> --username <new>`.
  - "give one of these accounts another address with the server you had, theirs look the same: 12 = 40".
    Give one of each pair another address: `sudo renar user-edit <username> --email <new>`.

  `sudo renar user-list` shows whose the numbers are. Tell the owner of the account you changed, and update again.

**After the update**, bring the units and the command `renar` up to date too. Without this, an update that was cut off is
given up after 20 attempts, and `sudo renar update --recover` doesn't work:

```sh
sudo /opt/renar/renar-server units --replace
sudo systemctl daemon-reload
```

#### Going back to 0.34.0

A failed update goes back by itself. After a good one, 0.34.0 can't be started any more: it refuses the changed database
("which this server doesn't know"). Only the dump that the update made brings it back, and **everything written since the
update is lost**: new accounts, watches, ratings, comments. The dump is
`/var/lib/renar-update/backups/renar-0.34.0-<date>-<time>.dump`, and it is deleted after 14 days. To be able to go back later,
copy it to another folder that only root reads.

1. Look for the dump and for the old program:

   ```sh
   sudo ls /var/lib/renar-update/backups
   /opt/renar/renar-server.old schema
   ```

   The second has to say `"version":"0.34.0"`. It is the program from before the last update: if you have updated again
   since, download 0.34.0 and check it as in [the installation](#install-the-rust-server-on-linux), and name that file in
   step 4.
2. Stop the server, and put the dump in a database of its own. Write the name of your dump in the last line:

   ```sh
   sudo systemctl stop renar-update.path renar-server
   sudo -u postgres createdb -O renar renar_back
   sudo sh -c 'runuser -u postgres -- pg_restore --exit-on-error --no-owner --role=renar -n public -d renar_back \
       < /var/lib/renar-update/backups/renar-0.34.0-20270101-120000.dump'
   ```

3. When that said nothing, let the two databases change places. The newer one stays, as `renar_newer`:

   ```sh
   sudo -u postgres psql -c "ALTER DATABASE renar RENAME TO renar_newer" -c "ALTER DATABASE renar_back RENAME TO renar"
   ```

   "is being accessed by other users" means that a `psql` or a backup still has it open: end that and try again.
4. Put the old program back and start it. The last line has to say 0.34.0:

   ```sh
   sudo install -m 0755 /opt/renar/renar-server.old /opt/renar/renar-server
   sudo systemctl start renar-server renar-update.path
   curl http://127.0.0.1:8000/
   ```

5. The panel offers the newer version again: don't press **Update** until you want it. Once you need nothing from the newer
   database, `sudo -u postgres dropdb renar_newer` deletes it for good.

## Connect the app

The released Renar apps use Renar's own server. To point an installed app at yours, tap the name **Renar** on the
sign-in screen ten times in quick succession: a **Server** field appears. Released apps accept only `https://`
addresses. The web version always uses the server it was started with (`RENAR_API_URL`).

## Updating the server

This is about the Python server only. Renar's own server isn't one any more: [the Rust server's updates](#updating-the-rust-server)
are above.

The admin panel's **Server Update** page (`<ADMIN_PATH>/update`) shows the
running version and what's newer, and its **Update** button installs it.
Every page load checks again; **Check now** re-runs the check on demand
(it reads **Retry** after a failed lookup), and *Checked* shows when the
last check ran, in your own time zone.
Both kinds read the latest release from every forge in `UPDATE_FEEDS`
(GitHub and GitLab): one forge that can't be reached is left out, and when
two name different newest releases nothing is offered until they agree.
The source depends on the project directory:

- **Git checkout** (`.git` present, e.g. the dev PC): the latest release's
  tag, never plain `master` commits. Before anything moves, the update
  downloads that release's signed tarball (the same signature and BLAKE3
  checks as below) and checks that the tag holds exactly its files (a symbolic link counts as unsigned), so a
  hijacked remote can't hand the server unsigned code. The update stages the new `pyproject.toml`, `uv.lock`
  and `alembic/`, runs `uv sync --locked` and `alembic upgrade head`, then
  fast-forwards the checkout. Rollback is `git reset --hard` to the old
  commit, so the button only works on `master` with no uncommitted changes
  and no commits the release lacks, and `git fetch` has to work.
- **Anything else** (a tarball deploy): the latest release from
  `UPDATE_FEEDS` (GitHub's and GitLab's releases by default) and its notes. The
  update first checks the release's `.tar.gz.minisig` (signed with this
  project's release key, stating the version, the file and its BLAKE3 sum),
  then downloads `renar_backend-<version>.tar.gz`, checks it against that
  signature and the `.tar.gz.b3` BLAKE3 sum next to it and unpacks it into
  `.self-update/stage`. It then moves the new `pyproject.toml`, `uv.lock`,
  `alembic/` and the rest into place, syncs, migrates, and finally swaps
  `src/`. Rollback moves the old files back from `.self-update/previous`,
  where they also stay after a success until the next update. The release
  needs all three assets: one without a valid signature shows "Blocked: the
  release isn't signed with this server's key".

Either way uvicorn's reloader picks up the new code; the server process is
never stopped, so this works the same under systemd or a console. `.env`,
`media/`, `logs/`, `certs/` and `.venv/` are never touched. If any step
fails, or the new code doesn't come up within 2 minutes, it rolls back
(migration downgraded, old files back, `uv sync`) and the page says so,
with the log path (`logs/self-update-<timestamp>.log`).

The button is also disabled, with the reason, unless the server runs under
`uv run be` and no other update is running. The whole project directory
must be writable by the server's user (under systemd with
`ProtectSystem=strict`, `ReadWritePaths=` must cover it, not only `media/`
and `logs/`). A migration must not import app code (it runs before the code
swap). On Windows, `uv sync` can't replace a compiled package the running
server has loaded; such an update rolls back and has to be done by hand.

By hand, from a git checkout:

```powershell
git pull --ff-only origin master
uv sync --locked              # --no-dev on prod
uv run alembic upgrade head
# uv run be reloads by itself; otherwise restart it
```

**`deploy-prod` is for the Python server only.** On a computer that runs the Rust server, as Renar's own does today, it
refuses and changes nothing: there, use `sudo renar update` or the panel's **Update** button. For a server that still runs
the Python one, when the button can't do it (for example a release that changes `.env`), from this checkout on the build PC:

```powershell
uv run deploy-prod v1.2.3 --check   # read-only: the tag, which server runs there, its health and DB ownership
uv run deploy-prod v1.2.3
```

It backs up the database and code to `/root/renar-backups/`, unpacks the
tagged release beside the project, then stops the service, swaps the files,
runs `uv sync --no-dev --locked` and `alembic upgrade head`, starts it and
waits up to 2 minutes for `GET /` to report the new version. A failure
or Ctrl+C after the stop rolls back (stop, downgrade, old code from the
backup, sync, start). It exits 0 when deployed, 1 when prod was left on or put back on
the old version, and 2 when the rollback failed too. It only deploys a release newer than
the one prod runs: going back is a restore from the backups, not a deploy. The host is the SSH
alias `renar-prod` (`--host` or `RENAR_PROD_HOST`). Never unpack files
under the running server: its reloader restarts mid-install and crashes.

## Backups

Prod dumps its database every night at 03:30 UTC: `renar-backup.timer`
runs `/usr/local/bin/renar-backup` (source: `scripts/backup/`), which writes
`/var/backups/renar/renar-<date>.dump` (`pg_dump -F c`) with a BLAKE3
`.b3` beside it and keeps 14 days. It needs `b3sum`: on Debian 12 or later `sudo apt install b3sum`,
elsewhere a program from [its releases](https://github.com/BLAKE3-team/BLAKE3/releases), put at
`/usr/local/bin/b3sum`. Old dumps are deleted also on a night that fails, but never the newest one. The build PC holds the off-host copy: the
scheduled task **Renar prod backup pull** runs `uv run backup-pull --dest <folder>`
(default `~/backups/renar-prod`) daily at 09:00, or at the next start if the
PC was off. It copies each new dump (refused unless its BLAKE3 matches),
mirrors `media/` into `media/` (without `exports/` and `transfers/`, which hold
people's exports and imports under way), moves images deleted on prod into
`media-deleted/<date>/`, and prunes both after 14 days. It fails and prunes
nothing when prod's newest dump is over 2 days old, and sets no image aside
when more than half of them are gone from prod at once. If such a mass
deletion was real, move the local `media/` away and run it again. It reaches the VPS
through the SSH alias `renar-prod` in `~/.ssh/config` (override with
`--host` or `RENAR_BACKUP_HOST`), and logs to `backup-pull.log` in the
destination. A call to the VPS that hasn't finished in 5 minutes (30 for a dump)
is ended, and a failed pull is tried once more a minute later.

Install or update the VPS side from the repo root:

```bash
scp scripts/backup/renar-backup renar-prod:/usr/local/bin/
scp scripts/backup/renar-backup.{service,timer} renar-prod:/etc/systemd/system/
ssh renar-prod 'chmod 755 /usr/local/bin/renar-backup; systemctl daemon-reload; systemctl enable --now renar-backup.timer'
```

Check it: `systemctl list-timers renar-backup.timer` shows the next run, and a
failed run shows in `systemctl --failed`; on the PC, the task's *Last Run
Result* is 0 and `backup-pull.log` ends with `backup-pull done`.

Restore a dump into a database of its own first. `-O renar`, `--no-owner` and `--role=renar` make everything in it
`renar`'s, or the next update would refuse it:

```bash
sudo -u postgres createdb -O renar renar_restore
sudo -u postgres pg_restore --exit-on-error --no-owner --role=renar -d renar_restore /var/backups/renar/renar-<date>.dump
sudo -u postgres psql -d renar_restore -c "SELECT count(*) FROM users"     # does it look right?
```

Then let the two change places. The one you had stays, as `renar_before`:

```bash
sudo systemctl stop renar-server
sudo -u postgres psql -c "ALTER DATABASE renar RENAME TO renar_before" -c "ALTER DATABASE renar_restore RENAME TO renar"
sudo systemctl start renar-server
```

**The updater's own dumps**, in `/var/lib/renar-update/backups/`, hold only the server's schema, without PostgreSQL's
extensions. So a dump of 0.35.0 or later needs `pg_trgm` made first, by hand, and `-n public`, which leaves out the
schema that a new database has already. Only root reads that folder, so root opens the file:

```bash
sudo -u postgres createdb -O renar renar_restore
sudo -u postgres psql -d renar_restore -c "CREATE EXTENSION pg_trgm"
sudo sh -c 'runuser -u postgres -- pg_restore --exit-on-error --no-owner --role=renar -n public -d renar_restore \
    < /var/lib/renar-update/backups/renar-0.35.0-20270101-120000.dump'
```

A server only starts on a database of its own version: with a dump of an older one, run `sudo renar migrate` before you
start it.

For a dump from the PC, `scp` it to the VPS first; restore the images with
`scp -r` of the matching `media/` folders into `/var/lib/renar/media`
(owner `renar`).

## The admin panel

- `GET /admin` — HTML admin panel behind a login page (password, then the
  authenticator code on a second page, then an 8-hour session cookie; Log out
  on every page);
  returns 503 until an account is granted a role with `sudo renar admin-grant`
  (see [Setting up admin sign-in](#setting-up-admin-sign-in)).
  Tiles:
  - **User manager** (`/users`) — per-user usage stats (logins, requests, last
    login/active), ban/unban, delete. Clicking a username opens a **detail page**
    (`/users/{id}`) with account actions (edit username/email, set a new password,
    ban, delete, grant/revoke premium days, verify/unverify —
    `POST /users/{id}/edit`, `/password`, `/premium`, `/premium/revoke`, `/verify`,
    `/unverify`), inline-SVG per-day charts
    (requests / connections / watches / comments / library-adds over 30 days, with
    hover tooltips showing each day's value), and library breakdowns by type and
    status. The requests-per-day chart links to a full per-endpoint breakdown
    (`/users/{id}/endpoints`); each library breakdown row drills into the titles
    behind it (`/users/{id}/library`); each endpoint into its site-wide callers.
  - **Usage & analytics** (`/usage`) — site-wide **requests-by-endpoint** graph
    (populated by `UsageTrackingMiddleware`, keyed by route template so cardinality
    is bounded), plus connections- and signups-per-day. Each endpoint drills into
    its callers (`/usage/endpoint?method=&path=`), which link back to user pages.
  - **Comment manager** (`/comments?user_id=...`) — full comment text with
    per-comment delete (a reason from the Terms is required) and "Dismiss
    reports" on reported ones.
  - **Moderation Decisions** (`/decisions`) — every removal and restriction
    with its reason, whether it followed a report, and whether the
    statement-of-reasons e-mail reached the user ("Send again" when it
    didn't); kept until 6 months after the measure ends. See
    [anti-abuse.md](anti-abuse.md#moderation-by-people).
  - **Banned IPs** (`/bans`) — review and lift honeypot bans.
  - **Leaks** (`/leaks`): the episodes that got out before their air date. One that a single source shows waits here to be
    opened or refused; one that two agree on is open already and can be closed. Once an episode airs it goes from the list. An episode can also be added by hand, with its
    series (name or number), season and number. Only accounts that turned the setting on see any of it.
  - **Site Settings** (`/settings`) — toggle registration open/invite-only and tune
    all anti-abuse limits (rate limits, flood threshold, login backoff, probe
    detection, ban duration/escalation) without a restart.
    Its **About** card at the bottom shows the version and build, the author, the
    publisher Breren with its logo, the license (readable in place), every
    runtime package with its license, and a link to report a problem.
  - **Periodic Tasks** (`/periodic-tasks`): turn each periodic task on or off, choose how often it runs, and see how
    its last run went. Site Settings links to it.
  - **Invite Codes** (`/invites`) — generate random invite codes with
    configurable max-uses (single/5/10/25/unlimited/custom) and optional expiry;
    revoke active codes on-page.
  - **Server Update** (`/update`) — one-click update (git checkout:
    the latest signed release's tag; otherwise the latest release tarball, signature- and BLAKE3-checked)
    with automatic rollback, see [Updating the server](#updating-the-server).
  - **App Releases** (`/app-releases`) — every uploaded Android APK per ABI,
    newest first, with a Latest pill and a delete button. Uploads come from
    renar-frontend's `uv run build apk --split --publish`, which calls
    `POST <ADMIN_PATH>/app-releases` (multipart `file`, `platform`, `version`,
    optional `notes` and `signature` (at most 2048 characters, kept as sent); 201 new, 200 identical re-upload
    (a missing signature is filled in, a stored one is kept), 409 same version with
    different bytes, 413 over 200 MiB, 422 not an APK).

## Setting up admin sign-in

Only renar accounts with a role sign in; there is no shared login in the settings.
On the server host (over SSH on prod; on the Python server, `uv run` in place of `sudo renar`):

1. Register an account in the app (or use yours), or make one on the server
   with `sudo renar user-create <username> <email>`, then
   `sudo renar admin-grant <username> admin`.
2. Sign in at `<ADMIN_PATH>/login` with that username and password. Every
   admin needs an authenticator: the first time, the next page sets one
   up: scan the QR
   code with an authenticator app (Aegis, Google Authenticator, 1Password, …)
   and type the code it shows. It then shows ten one-time recovery codes
   once; save them. From then on, the page after the password asks for
   the authenticator code (or one recovery code), within ten minutes.
   It is the account's one authenticator: the app's sign-in asks for the
   same code, and an admin who signs in to the app first sets it up there.
3. For `--publish` uploads, also set `ADMIN_API_TOKEN` (see
   [environment-variables.md](environment-variables.md#admin-panel)).

## Server commands

Everything the panel can change can also be changed from the server shell
(over SSH on prod), with one `sudo renar <command>`: a fresh prod with no admin
yet, a broken panel, a script. On the [Python server](#install) the same commands are `uv run <command>` in its
folder; the last three of the table only exist there, for the developer's PC. Each command calls the same function as the
panel's button, so the two can't drift; the actor it records is `shell`. A
command prints its result on stdout; a refusal is one line on stderr and
exit 1 (a usage error exits 2), and `--help` lists its options. A password is
never an argument: it is typed twice on a terminal, read as one line from
stdin when piped, or made with `--generate-password` and printed once.
`user-delete`, `invite-delete` and `app-release-delete` ask you to type the
username, code or id again (`--yes` for scripts). A moderation measure takes
`--reason <rule>` (`harassment`, `spam`, … see `--help`) and `--details`,
and its e-mails go out before the command ends. A setting, task or perk
changed from the shell reaches the running server within 5 seconds; an IP
unban needs a restart (`sudo systemctl restart renar-server`).

| Command | What it does | Example |
|---|---|---|
| `user-create` | Make an account with the register form's rules but none of a stranger's gates (human check, invite, closed registration, e-mailed code); the address counts as confirmed (shown as bypassed), no Terms acceptance is recorded | `sudo renar user-create ada ada@example.com` |
| `user-password` | Set a new password (paired admin phones go with the old one) | `sudo renar user-password ada --generate-password` |
| `user-edit` | Change the username and/or e-mail; with `--reason` a rename is a moderation measure | `sudo renar user-edit ada --username ada_l` |
| `user-list` | Every account with its titles, reviews, comments, lists, sign-ins of the last 400 days, last activity, role and state; `--unused` keeps only accounts holding nothing and with no role (test accounts to tidy before `user-delete`) | `sudo renar user-list --unused` |
| `user-delete` | Delete the account and all its data; with `--reason` it is closed for a breach; never the last admin | `sudo renar user-delete ada --reason spam` |
| `user-cancel-deletion` | Stop a pending self-deletion | `sudo renar user-cancel-deletion ada` |
| `user-reset-onboarding` | Show the welcome screens again | `sudo renar user-reset-onboarding ada` |
| `user-verify` / `user-unverify` / `user-verify-deny` | Give or take the verified badge, or turn a request for it down | `sudo renar user-verify ada` |
| `user-premium` | Add days, set an end date, give forever, or take premium away | `sudo renar user-premium ada --days 30` |
| `tester-add` | Closed-test testers: lifetime premium and the tester mark for each address, given when its account confirms the e-mailed code, or at once if it already has | `sudo renar tester-add ada@example.com bea@example.com` |
| `tester-list` / `tester-remove` | Show the testers and the addresses still waiting; take an address off, or the mark off its account (premium stays) | `sudo renar tester-remove ada@example.com` |
| `user-ban` / `user-unban` | Suspend the account (signed out, reasons e-mailed) or lift it | `sudo renar user-ban ada --reason spam` |
| `user-review-unwhitelist` / `user-review-whitelist` | Take or give back the right to post reviews | `sudo renar user-review-unwhitelist ada --reason spam` |
| `comment-delete` / `review-delete` | Remove a comment or review and e-mail its author the reasons | `sudo renar comment-delete 42 --reason harassment` |
| `comment-dismiss` / `review-dismiss` / `profile-dismiss` | Keep the content, clear its reports, tell the reporters no rule was broken | `sudo renar profile-dismiss ada` |
| `decision-resend` | Send a failed, unsent or lost statement of reasons again | `sudo renar decision-resend 7` |
| `invite-create` / `invite-list` | Make an invite code (`--max-uses`, `--expires`) and print it; list every code | `sudo renar invite-create --max-uses 5 --expires 2027-01-31` |
| `invite-revoke` / `invite-restore` | Stop a code, or undo that | `sudo renar invite-revoke <code>` |
| `invite-reset-uses` / `invite-restore-expiry` | Set the use count back to 0; give an expired code a new expiry (none without `--expires`) | `sudo renar invite-restore-expiry <code> --expires 2027-06-30` |
| `invite-delete` | Remove a code for good | `sudo renar invite-delete <code>` |
| `site-setting` | List the site settings, show one, or change one with the Settings page's bounds | `sudo renar site-setting ban_minutes 30` |
| `site-task` / `site-task-interval` | List the background tasks, switch one on or off, set its interval in minutes | `sudo renar site-task episode_check off` |
| `leak-list` | List the episodes that got out before their air date: those that wait for a decision and those that are open | `sudo renar leak-list` |
| `leak-open` / `leak-refuse` | Count an episode as out for whoever shows leaks, found or not; refuse one that waits, or close an open one (watches stay, the badges it gave go). Only on the Rust server | `sudo renar leak-open "The Amber Tide" 1 4` |
| `badge-backfill` | Award the badges already earned by the watches in the database, silently; safe to repeat. After an update that changes the badges the server works everybody's out again by itself, up to a thousand accounts a minute; this does it at once | `sudo renar badge-backfill` or `sudo renar badge-backfill --user 42` |
| `site-premium` | List the premium perks, or switch one on or off for everyone | `sudo renar site-premium ranking off` |
| `legal-notices-send` | Tell every account not told yet that the legal texts changed | `sudo renar legal-notices-send --owner-approved` |
| `app-release-list` / `app-release-delete` | List the uploaded APKs with their ids; remove one and its file | `sudo renar app-release-delete 3` |
| `admin-grant` / `admin-revoke` / `admin-list` | Give an account a panel role (`admin` or `moderator`) or change it, take it away, show who has one; never leaves no admin | `sudo renar admin-grant ada admin` |
| `admin-reset-totp` | Clear a lost authenticator (and its recovery codes) of any account, with a role or not, and remove its paired phones; the password alone signs in again, and an account with a role sets one up again at the next sign-in | `sudo renar admin-reset-totp ada` |
| `admin-unban` | Lift every ban and strike on an IP; restart the server afterwards | `sudo renar admin-unban 203.0.113.9` |
| `backup-pull` | Copy prod's database dump and images here ([Backups](#backups)) | `uv run backup-pull --dest <folder>` |
| `deploy-prod` | Deploy a release of the Python server to a computer that still runs it; refuses where the Rust server runs ([Updating the server](#updating-the-server)) | `uv run deploy-prod v1.2.3` |
| `renar-backend-sign` | Make and check release signatures ([Releases and their signature](development.md#releases-and-their-signature)) | `uv run renar-backend-sign verify <tarball>` |

To tidy test accounts, take a dump first (`ssh renar-prod 'sudo -u postgres pg_dump -Fc renar >
/root/renar-backups/pre-cleanup-$(date +%Y%m%d-%H%M%S).dump'`), see what is unused with
`user-list --unused`, then `user-delete <name> --yes` each one. Never delete the account Google Play's
reviewers sign in with, nor an account with a panel role.

Two panel actions have no command: the sign-in rate-limit reset lives only
in the running server's memory (restart the server to clear it), and the
admin's own sign-in, authenticator, recovery codes and phones belong to the
browser session (`admin-reset-totp` covers a lost phone).
`tests/test_panel_commands.py` fails when a new panel action has neither.

The role commands refuse an unknown account and any change that would
leave no admin, and `admin-grant` also refuses a banned or leaving account
(taking a role or an authenticator away from one is allowed); the last admin account also can't be
deleted. The Security page (`<ADMIN_PATH>/security`) shows how
many recovery codes are left and makes new ones after an authenticator code.
The Phones page (`<ADMIN_PATH>/devices`) pairs a phone with the renar admin
app: type an authenticator code, then scan the QR code it shows within five
minutes. The phone then signs in with a key that never leaves it, up to five
phones per account; each can be removed alone, and all of them go when the
account's password changes, it is banned or its role is revoked. A paired
phone can do everything its admin can, pairing another phone included.
For a week after a pairing the dashboard says "New phone paired"; press
**It was me** to hide it for that phone. From a phone that takes an
authenticator code, so a phone someone else paired can't hide its own warning.
The phone side is the open-source Android app
[renar-admin](https://github.com/Ran-n/renar-admin): it keeps the panel signed
in behind the phone's fingerprint or screen lock.

A `moderator` opens only Moderation, Reports, Moderation Decisions, Users and
its own Security and Phones pages; on a user it can ban, unban, manage review rights,
verification and the sign-in limit, reset the onboarding and cancel a pending deletion, but not reset the password, change the
username or e-mail, grant premium or delete the account, and it can do
nothing to an account that holds a role, nor to its comments and reviews. Anything else answers 403 and is
left off its dashboard.

Authenticator secrets are sealed with the key in `ADMIN_KEY_FILE`
(`/var/lib/renar/admin.key`, or next to the Python server's `.env`; created on first use); back it up apart from
the database. The server refuses to start while its settings still hold the
retired shared login (`ADMIN_USERNAME`, `ADMIN_PASSWORD_HASH`,
`ADMIN_PASSWORD`, `ADMIN_TOTP_SECRET`): grant your account first, then
delete those lines.

On prod the admin path can also sit behind Cloudflare Access; see
[anti-abuse.md](anti-abuse.md#cloudflare-access-in-front-of-the-admin-path).
Every admin reply carries `Cache-Control: no-transform` so Cloudflare leaves the HTML alone: its Email
Address Obfuscation turned addresses into "[email protected]" and decoded them only on a full page load,
so the tables' Refresh button showed the placeholder (fixed in 0.31.0). Keep that header if the
security-headers middleware changes.

Every failed admin sign-in is an abuse strike (temp ban, then a permanent
ban), except from an IP in Exempt IPs; the app's sign-in only slows a wrong
password down. Locked yourself out? `sudo renar admin-unban <ip>` lifts the
stored bans on that IP (on an IPv6 address, those of its whole /64 network);
restart the server afterwards so it forgets its in-memory copy
(`sudo systemctl restart renar-server`). From a checkout of the Python server
the command is `uv run admin-unban <ip>`.

TMDB and Open Library responses are cached in memory for 6 hours. Open
Library failing answers 502 "The book catalog is unavailable", never an empty
list.

Background tasks (episode check, episode history sync, film release check,
strike cleanup, e-mail confirmation cleanup, export cleanup, TMDB metadata
resync, account purge, title cleanup, unmatched title retry, adaptations
refresh and book edition guess) each run on their own schedule and can be independently enabled/disabled and rescheduled from
`<ADMIN_PATH>/periodic-tasks`.

## Troubleshooting

The settings are in `/etc/renar/renar.env`, and `sudo systemctl restart renar-server` reads them again after a change. The
Python server has them in `.env` in its folder, and there every `sudo renar <command>` is `uv run <command>`.

| What you see | What to do |
|---|---|
| The server stops at start-up and names `SECRET_KEY` | The settings still hold the placeholder or fewer than 32 characters: put a long random value there (`openssl rand -base64 48`) |
| The server stops at start-up and names `ADMIN_USERNAME` or a similar line | That shared login is retired: give your account a role with `sudo renar admin-grant <username> admin`, then delete those lines from the settings |
| The panel answers 503 | No account has a role yet: `sudo renar admin-grant <username> admin` |
| Searching finds no films or series | `TMDB_API_KEY` is empty or wrong; books don't need it |
| Pictures don't load in a browser, but do in the app | Add the web app's address to `CORS_ORIGINS` in the settings and restart |
| Nobody gets the confirmation e-mail | `BREVO_API_KEY` is empty, so no mail is sent; set it, or make accounts with `sudo renar user-create <username> <email>` |
| You are locked out of the panel | `sudo renar admin-unban <ip>`, then `sudo systemctl restart renar-server` |
| The server or an update stops and names `pg_trgm` | PostgreSQL's contrib package is missing; see [Install the Rust server](#install-the-rust-server-on-linux) |
| An update fails at `migrate`, and `journalctl -u renar-update` says "rename all but one of these accounts with the server you had, their names differ only by spaces" or "give one of these accounts another address with the server you had, theirs look the same" | See [From 0.34 to 0.35](#from-034-to-035) |
| An update changes nothing and says "renar-server.new failed (exit status: 1)" | The new version can't use a setting, such as a range in `EXEMPT_IPS`; `journalctl -u renar-update` names it. See [From 0.34 to 0.35](#from-034-to-035) |
| After an update, the old version says that the database is at a revision "which this server doesn't know" | See [Going back to 0.34.0](#going-back-to-0340) |
| Nobody can register, and the answer is a 503 or "Turnstile is enabled but has no secret key for this host" | Give the server its Turnstile keys or switch the check off: step 8 of [the installation](#install-the-rust-server-on-linux) |
| **Update** is greyed out | The page says why; see [Updating the Rust server](#updating-the-rust-server), or [the Python one](#updating-the-server) |

For a report, `logs/renar-backend-errors.log` in `/var/lib/renar/` holds the warnings and errors, and
`logs/renar-backend.log` every request (the Python server has `logs/` in its own folder).
They contain IP addresses and may contain usernames: remove those before you share them.

## Help

Open an issue on [GitHub](https://github.com/Ran-n/renar-backend/issues) or
[GitLab](https://gitlab.com/Ran-n/renar-backend/-/issues); [CONTRIBUTING.md](../CONTRIBUTING.md#reporting-bugs) says
what to include.
