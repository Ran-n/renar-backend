<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/07/07 13:28:52.145659
+ Revised: 	2026/12/28 03:01:07.121400
-->

<div align="center">

<img src="assets/renar-mark.svg" alt="The Renar mark: a line spiralling out from a point, inside two rings" width="160">

# Renar Backend

### The server behind Renar, and yours to run

Renar keeps track of the films, series and books in your life. This is its server: it holds the accounts, the
libraries and the ratings, and every Renar app talks to it. Use Renar's own server, or run one for you and your friends.

<a href="#install-on-a-server"><img src="assets/badges/install.svg" alt="Run your own Renar server" height="40"></a>

[![GitHub-releases](assets/badges/github-releases.svg)](https://github.com/Ran-n/renar-backend/releases)
[![GitLab-releases](assets/badges/gitlab-releases.svg)](https://gitlab.com/Ran-n/renar-backend/-/releases)

[![Latest version](https://img.shields.io/github/v/release/Ran-n/renar-backend?label=version)](https://github.com/Ran-n/renar-backend/releases/latest)
[![Runs on Linux and Windows](assets/badges/platforms.svg)](#install-on-a-server)
[![Status: pre-release](assets/badges/status.svg)](CHANGELOG.md)
[![License: PBL v2.1](assets/badges/license.svg)](LICENSE)

[Why](#why-run-your-own) · [A closer look](#a-closer-look) · [How a watch is saved](#how-a-watch-is-saved) · [Install](#install-on-a-server) · [Getting started](#getting-started) · [Privacy](#privacy-and-your-data) · [Questions](#questions) · [Run from source](#run-from-source)

</div>

> [!NOTE]
> Pre-release: Renar's own server runs this code, but anything may still change before 1.0. What's planned:
> [TODO.md](TODO.md). What changed: [CHANGELOG.md](CHANGELOG.md). Only here for the app? It's in
> [renar-frontend](https://github.com/Ran-n/renar-frontend), and needs no server of yours.

---

## Why run your own?

Trackers close, and years of history can go with them. A server of your own keeps that history on a machine you
control, and the Renar app works with it as it does with ours.

- **Your data on your machine.** Accounts, libraries, ratings and pictures live in your database and your folder.
- **You decide who gets in.** Open the registration, close it, or hand out invite codes.
- **Looked after from a web page.** Users, reports, settings and updates have an admin panel, and nearly every action has a command too.
- **Updates in one click.** The panel finds a new release, checks its signature, installs it, and goes back by itself if it fails.
- **Guards itself.** Rate limits, bans and traps for scanners are on from the first start.
- **Easy to leave.** Anyone can export what they saved, and import it on another Renar server.

---

## A closer look

| Part | What it's for |
|---|---|
| **The API** | What the apps talk to: library, search, ratings, comments, lists, stats, badges, imports and exports |
| **The admin panel** | A web page for the people who run the server, behind a password and an authenticator code |
| **The server commands** | The panel's actions from a terminal, for scripts or a server with no admin yet |
| **The background tasks** | New episodes, release dates, clean-ups; each can be switched off or given another interval |

A quick check that a server is up:

```console
$ curl http://127.0.0.1:8000/health
{"status":"ok"}
```

On a phone, the panel has its own app: [renar admin](https://github.com/Ran-n/renar-admin) opens it with your
fingerprint.

---

## How a watch is saved

1. You search for a series in the app. The server asks The Movie Database, keeps what it learns, and sends the results with its own copies of the posters.
2. You add the series. Your library gets an entry of its own: your status, rating and notes, apart from the facts everyone shares.
3. You mark an episode as watched. The server keeps the moment and your clock at that time, so your diary stays right when you travel.
4. Your stats and your followers' feeds pick it up, and your other devices show it without a reload.
5. When the next episode airs, a background task notices and leaves you a notification.

---

## Install on a server

The server is one program, for an x86_64 Linux with systemd. It needs a [PostgreSQL](https://www.postgresql.org/) database,
version 15 or newer, and nothing else. The [user guide](docs/user-guide.md#install-the-rust-server-on-linux) goes through
each step, with the commands to copy:

1. Make the database.
2. Download `renar-server-<version>-linux-x86_64` from the [newest release](https://github.com/Ran-n/renar-backend/releases/latest),
   check it, and put it in `/opt/renar/`.
3. Write its two settings, `DATABASE_URL` and `SECRET_KEY`.
4. Let it install its services, and start it.
5. Put it behind HTTPS.

Later versions install from the admin panel's **Server Update** page.

| File of a release | What it is |
|---|---|
| `renar-server-<version>-linux-x86_64` | **The server, and what the panel's Update button installs.** |
| `renar_backend-<version>.tar.gz` | The code, with the older server in Python, which stays until it is removed ([how to run it](docs/user-guide.md#install)) |
| `renar_backend-<version>-py3-none-any.whl` | The Python server as a package, without the database migrations |

### Check a download

<details>
<summary><b>Check that a download is genuine</b></summary>

The program and the code archive come each with a `.b3` checksum and a `.minisig` signature. With
[b3sum](https://github.com/BLAKE3-team/BLAKE3) and [minisign](https://jedisct1.github.io/minisign/):

```sh
b3sum --check renar-server-<version>-linux-x86_64.b3
minisign -Vm renar-server-<version>-linux-x86_64 -P <key>
```

For the code archive, put its name in both lines. `<key>` is the first of these two release keys. The second is kept offline and only signs a change of key:

```
RWTAcOZEC+huyKZs2t/qdB0c/ICCnEtyVUEhmq03hy20bk3AUAlBTrX3
RWSdWd9Evx6J7NrIz0fL6K5FDbtgwzDmNkU/JlH3j35T4Qi+w/Ems1ID
```

The panel's **Update** button checks every release the same way before it installs it.

</details>

---

## Getting started

1. Install the server as above and open `http://127.0.0.1:8000/`: it answers with its version.
2. Make your account: `sudo renar user-create <username> <email>`.
3. Give it the panel: `sudo renar admin-grant <username> admin`.
4. Open `http://127.0.0.1:8000/admin`, sign in, and scan the code with an authenticator app.
5. Put the server behind HTTPS, then [point your Renar app at it](docs/user-guide.md#connect-the-app).

Everything else, from backups to moderation: the [user guide](docs/user-guide.md).

---

## Privacy and your data

- **No ads, no trackers.** The server has no advertising and no third-party analytics.
- **What it asks others.** Titles, posters and books come from The Movie Database, TheTVDB, Open Library and Wikidata; they get the search or the title, never who asked.
- **E-mail and the human check are optional.** Confirmation codes go out through Brevo and the sign-up check is Cloudflare Turnstile, only if you give the server their keys. Without Turnstile's, switch the check off, or nobody can sign up ([how](docs/user-guide.md#install-the-rust-server-on-linux)).
- **Passwords can't be read back.** They are stored only as salted hashes, and authenticator secrets are encrypted.
- **People can take their data or delete it.** Each account can ask for its export, and deleting it removes its data after a grace period you set (30 days unless you change it).

What is kept, why and for how long: the [data safety audit](docs/data-safety-audit.md). The policy of Renar's own
server: [privacy policy](docs/privacy-policy.md).

> [!WARNING]
> Back up the database, the `media/` folder and `admin.key`, the key apart from the other two. Without the key, every
> authenticator has to be set up again.

---

## Questions

<details><summary><b>Is it free?</b></summary>

Yes, for personal and non-commercial use. Commercial use needs a revenue-share agreement, as the
[PayBack License (PBL) v2.1](LICENSE) explains.

</details>

<details><summary><b>Do I need this to use Renar?</b></summary>

No. The app works with Renar's own server as soon as you make an account. This is for people who want to run one.

</details>

<details><summary><b>Do I need any key?</b></summary>

A free one from [The Movie Database](https://www.themoviedb.org/settings/api) to search films and series. Books need
none, and the one for e-mail is optional. The check of who signs up needs two free ones of Cloudflare's, or to be
switched off.

</details>

<details><summary><b>Which computers does it run on?</b></summary>

Linux on x86_64, with systemd and glibc 2.31 or newer (Debian 11, Ubuntu 20.04 or later), and PostgreSQL. The older server
in Python also runs on Windows, but its database can't be shared with the new one.

</details>

<details><summary><b>Can people bring their history from TV Time?</b></summary>

Yes. Each user imports their own TV Time export from the app, and the server matches the titles.

</details>

<details><summary><b>How do I update it?</b></summary>

Open **Server Update** in the admin panel and press **Update**. It checks the release's signature, and puts the old
version back if the new one doesn't start.

</details>

<details><summary><b>It stops as soon as it starts</b></summary>

Read the last lines it prints: usually `SECRET_KEY` still holds the placeholder, or `DATABASE_URL` doesn't reach the
database. More in the user guide's [Troubleshooting](docs/user-guide.md#troubleshooting).

</details>

<details><summary><b>What does the name mean?</b></summary>

*Ren* is the journey, *-ar* the vessel that keeps it. It is an invented word, made to sound Gallaecian; the whole story
is in [the name and the mark](https://github.com/Ran-n/renar-frontend/blob/master/docs/name-and-mark.md).

</details>

<details><summary><b>How do I report a problem?</b></summary>

See [Reporting Bugs](CONTRIBUTING.md#reporting-bugs) and open an issue on
[GitHub](https://github.com/Ran-n/renar-backend/issues) or [GitLab](https://gitlab.com/Ran-n/renar-backend/-/issues).

</details>

---

## Run from source

The server is in `rust/`; [its guide](docs/rust-server.md#running-it) says how to run and change it. The older one in Python
needs [uv](https://docs.astral.sh/uv/) and a local [PostgreSQL](https://www.postgresql.org/):

```sh
git clone https://github.com/Ran-n/renar-backend.git
cd renar-backend
uv sync
cp .env.example .env                       # then set DATABASE_URL and SECRET_KEY in it
uv run alembic upgrade head
uv run be                                  # restarts itself when the code changes
```

**Test it:** `uv run pytest`

**Build it:** `uv build --sdist`

The [development guide](docs/development.md) covers the layout, the database schema, the tests and releases.

---

## Contributing

Contributions are welcome; [CONTRIBUTING.md](CONTRIBUTING.md) explains how. Contributors are recorded in
[CONTRIBUTORS](CONTRIBUTORS), which is also the license's revenue-share record.

---

## Technical details

| Document | What's in it |
|---|---|
| [User guide](docs/user-guide.md) | Installing, updating, backups, the admin panel, every command, troubleshooting |
| [Development guide](docs/development.md) | Layout, set-up, schema changes, tests, releases |
| [API reference](docs/api.md) | Every endpoint |
| [Environment variables](docs/environment-variables.md) | Every setting |
| [Anti-abuse](docs/anti-abuse.md) | How rate limits, bans and traps work |
| [Design decisions](docs/design-decisions.md) | Why it is built the way it is |
| [Data safety audit](docs/data-safety-audit.md) | What personal data is kept, and for how long |
| [TODO.md](TODO.md) and [BACKLOG.md](BACKLOG.md) | Planned work, and ideas not yet scheduled |
| [CONTRIBUTING.md](CONTRIBUTING.md) | How to contribute |
| [CHANGELOG.md](CHANGELOG.md) | What changed in each version |
| [CONTRIBUTORS](CONTRIBUTORS) | Who contributed, and the revenue-share record |

**Built with** Rust, axum, sqlx and PostgreSQL; the older server with Python, FastAPI, SQLAlchemy and Alembic.

**Credits:** film and TV data and images from [The Movie Database (TMDB)](https://www.themoviedb.org) (this product
uses the TMDB API but is not endorsed or certified by TMDB); show lookups during TV Time imports from
[TheTVDB](https://thetvdb.com); books, authors and covers from [Open Library](https://openlibrary.org), a project of the
Internet Archive; which films and series come from which books from [Wikidata](https://www.wikidata.org) (CC0); badges
made with [shields.io](https://shields.io), with forge logos from [Simple Icons](https://simpleicons.org) (CC0).

---

## License

[PayBack License (PBL) v2.1](LICENSE): free for personal and non-commercial use; commercial use needs a revenue-share agreement with the founder.

---

<div align="center">

<a href="https://breren.com"><img src="assets/breren-logo.svg" alt="Breren logo" width="56"></a>

Made by **[Breren](https://breren.com)**

</div>
