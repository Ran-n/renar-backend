<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 17:53:32.774258
+ Revised: 	2026/12/29 18:33:53.364344
-->

# API reference

[README](../README.md) · [User guide](user-guide.md) · [Development guide](development.md) · **API reference** · [Environment variables](environment-variables.md) · [Anti-abuse](anti-abuse.md) · [Design decisions](design-decisions.md) · [Data safety audit](data-safety-audit.md)

Every route the Renar server answers, for anyone writing a client. New here? Start with
`POST /auth/login`, then `GET /media`.

[Endpoints](#endpoints) · [Paging](#paging)

Interactive API docs: only the Python server has them, at http://127.0.0.1:8000/docs with `ENABLE_DOCS=true` in `.env`
(off by default). The Rust server has no `/docs`; this page is its reference.

## Endpoints

- `GET /app-releases/latest?platform=android-<abi>` — unauthenticated; newest
  APK for that ABI (`version`, `size_bytes`, `sha256`, `blake3`, `notes`,
  `signature` (null when none was uploaded: the app refuses such a release), `download_url`), 404 when none, 422 for an unknown platform
- `GET /app-releases/{id}/download` — unauthenticated; the APK, named
  `renar-<version>-<abi>.apk`
- `GET /auth/username-available?username=…` — unauthenticated; whether the signup would take the name now
  (`available`, `reason` `taken` or `invalid`, and the form's `message`), by the register route's own rule;
  its own per-IP limit (`USERNAME_CHECK_PER_MINUTE`)
- `GET /auth/registration-status` — unauthenticated; returns `registration_open` and
  `invite_only` so the signup screen can render the invite-code field before submission
- `POST /auth/register` — create account; needs `accepts_terms: true`, 422
  without it (also accepts `invite_code` when
  `site_settings.invite_only` is `true`)
- `POST /auth/turnstile-session` + `GET /auth/turnstile-token/{session_id}` — the register screen's
  Turnstile captcha: a one-time session, polled until the widget hands back its token; 404 while
  Turnstile is off
- `POST /auth/confirm-email` (username, password and the e-mailed code) or `POST /auth/confirm-email-session`
  (signed in) — confirm the account's e-mail; `POST /auth/resend-confirmation` / `-session` send the code
  again; `POST /auth/change-unconfirmed-email` / `-session` fix the address before it is ever confirmed (the
  credential route also takes `code`, needed when the account has an authenticator: 401 "Wrong authenticator code"
  without it; the `-session` one takes `current_password` and `code` as `PATCH /auth/profile` does). An address that somebody has is 409 "Email already taken", here and in `PATCH /auth/profile`, and each try
  uses up one of the three codes in five minutes, so the fourth is 429. The Rust server also mails an account at most 10
  codes a day and an address at most 8 (3 of them for one account that hasn't proven the address, and 3 for all accounts that
  want to move there), with the same 429 and `Retry-After`; signing up can get it too, and then makes no account. When the
  address that an account is moving to was taken meanwhile, `resend-confirmation` and the code answer
  409 "Email already taken" there and call the move off
- `POST /auth/login` — get JWT token (form fields: username, password; username also accepts email,
  and matches in any case). An account with an authenticator gets
  `401 {"detail": "code_required", "challenge": …}` instead, and one with a role but no authenticator
  `403 {"detail": "authenticator_required", "challenge": …}`; the challenge lives ten minutes and opens only
  its next step
- `POST /auth/login/code` — the second step: JSON `{"challenge", "code"}` (6 digits, or one recovery code
  `xxxx-xxxx-xxxx`) gives the token; a wrong or reused code is `401 "Wrong authenticator code"`, a dead
  challenge `401 "This sign-in has expired; sign in again"`, and spent code guesses 429
- `POST /auth/authenticator/begin` — a new secret to set up (`secret`, `otpauth_uri`), with the access token
  and the account's `current_password` (400 when it's wrong or missing), or an `authenticator_required` challenge
  alone; 409 while one is on. `POST /auth/authenticator/confirm` with a code
  from it turns it on: the ten recovery codes, shown once, plus `access_token` when it finishes a sign-in. In the Rust
  server it also ends every other session of the account (401 from then on); the token that asked stays good
- `GET /auth/authenticator` — `enabled`, `required` (the account has a role) and `recovery_codes_left`;
  `POST /auth/authenticator/recovery-codes` (a current code) makes ten new ones;
  `POST /auth/authenticator/disable` (a current code) turns it off, 409 for an account with a role.
  A wrong code on these signed-in routes is 400, never 401 (which would sign the app out)
- Usernames: 3-50 characters after trimming, no `@`, no invisible characters, one alphabet (Latin may go
  with Japanese, Chinese or Korean). Two names that differ only by case, spaces or look-alike letters are the
  same name (`users/username_key.py`; the Rust server also takes `Ada Lovelace` and `AdaLovelace` for one), so only one
  account can hold it; each keeps the spelling its owner typed
- `GET /auth/me` — current user; `DELETE /auth/me` — ask to delete the account: it stays usable for the
  site's grace period (`deletion_grace_days`), then the account and all its data are purged; 409 for the
  last admin. `POST /auth/me/cancel-deletion`, or signing in again, stops it
- `PATCH /auth/profile` — update username / email / language / avatar; also sets
  `show_original_titles`, home screen preferences (`home_hero_enabled`,
  `home_on_launch`, `home_progress_style`), and — with active premium —
  profile background image and UI theme (gruvbox is free; all other themes
  require a subscription); also sets `has_seen_welcome` and, in the Rust server, `shows_leaks`, whether episodes that got
  out before their air date count as out for this account (off at first; [why](design-decisions.md#episodes-that-got-out-before-their-air-date-decided-2026-12-29)). Another `email` needs `current_password`, and `code` when the
  account has an authenticator: 400 "Changing the email needs your password: update the app", "Current password is
  incorrect", "code_required" or "Wrong authenticator code". It waits in `pending_email` until the code mailed there is
  confirmed; then the address before gets a letter. The present address sent alone calls the change off, without a
  password. In the Rust server another username draws on the budget of
  `username-available` (429), and a body over 1 MB, here and where a list or a title gets a picture, is answered 503 with
  `Retry-After` when an account sends more than two at once or there is no room, and 408 when it takes over 3 minutes
- `POST /auth/change_password` — change password; an account with an authenticator also sends a current
  `code`. The web account-deletion page (`/auth/account-deletion`) asks for the code too
- `GET /media` — list your items (filters: `media_type`, `status_filter`,
  `search`, `favorites_only`; [paged](#paging), at most 60 a page for free
  accounts and 240 for premium ones; optional `lang` (`en`, `gl`, `pt`, `es` or `eo`, 422 otherwise)
  returns localized title display names from cached TMDB translations,
  warming missing translations in the background, 15 a request at most).
  Every answer with an entry, `GET /feed` too, counts a show's regular episodes (no specials): `total_episodes`, every
  one announced; `episodes_aired`, those out by today (UTC); `episodes_left`, those out and not watched, 0 for a
  completed entry. The last two are null for films and books, and while the show's episodes aren't known. An episode can be
  marked up to 14 hours before they count it, where that day has begun already (`X-UTC-Offset`)
  `current_season_total_episodes` and `next_season_total_episodes` count the season's aired episodes, and never
  fewer than there are up to the episode watched last or next.
  `next_air_date` is the official day of the next episode, null when there is none or it has no day, and `next_leaked` says that
  it got out before that day, which hasn't come where the caller is (`X-UTC-Offset`). For an account with `shows_leaks` an episode that leaked is out: all these
  counts have it, and it can be marked. For the others `next_leaked` is always false, and so it is in what one account sees
  of another's library
- `POST /media` — save a film, series or book (`media_type` `film`, `tv_show` or `book`): a catalog title by its
  `title_id`, or `media_type` and `title` for one the catalog doesn't know. A show saved as `completed` gets its
  aired episodes marked watched, as a later `PATCH` to `completed` does. Private `notes` hold at most 10,000
  characters (422 past that, on `PATCH` too)
- `GET /media/{id}` / `PATCH /media/{id}` / `DELETE /media/{id}`
- `GET /media/keys` — `media_type`, `title_id`, `url`, `title`, `entry_id`, `status`, `episodes_aired`,
  `episodes_left`, `pages_read` and `pages_total` of every library entry, unpaged, for the "already in my library"
  marks and their progress bars; the episode counts are as in `GET /media`, the pages null for what isn't a book;
  optional `lang` as in `GET /media`, for `title`. In the Rust server only, like `lang` in `GET /upcoming` and its `/history`,
  `GET /lists/{id}`, `GET /feed` and `GET /users/{id}/media`; without it the names are the stored ones.
  The name is in `title`, or in `display_title` where the answer has whole entries
- `GET /media/ratings?title_id=...` (or `media_type` and `title` for a title the catalog doesn't know) — community average rating for a title
- `POST /media/ratings/batch` — community average rating for up to 100 `title_ids` at once
  (Explore's result grid, one request per page instead of one per card)
- `POST /media/{id}/rewatch` / `DELETE /media/{id}/rewatch` — log or undo the
  latest rewatch of a whole item or one episode; the first watch is never undone here (404 "No rewatch to
  undo" when there is no rewatch)
- `PATCH /media/{id}/watch-date` — set or correct the date of a first watch: `{season, episode, watched_at, utc_offset_minutes}`; without season and episode, a film's newest watch. 404 when not watched, 422 for a date that can't be a watch (no time zone, before 1900, more than 5 minutes ahead, or out of order with rewatches)
- `PATCH /media/{id}/rewatch-events/{event_id}` — set or clear the rating of one watch-through
- `PATCH /media/{id}/rewatch-events/{event_id}/date` — set the date of one watch: `{watched_at, utc_offset_minutes}`
- `PUT /media/{id}/watch-place` — where an episode's first watch (or, without season and episode, a film's newest watch) happened: `{season, episode, screen, provider_id}`; `screen` is `tv`, `computer`, `tablet`, `phone`, `cinema` or null, `provider_id` a platform from `GET /streaming/providers` or null, each on its own. 404 when not watched, 422 for an unknown platform or field, or a show without an episode
- `PUT /media/{id}/rewatch-events/{event_id}/place` — the same for one watch-through: `{screen, provider_id}`
- `GET /streaming/providers` — the streaming services TMDB lists, then the other platforms (a TV channel, a disc, a file, pirated, Jellyfin, Emby, Kodi, other; marked `own`, as is Plex), `[{id, name, logo_url, own}]` with `logo_url` a path of this server (`/images/artwork/{id}?size=w92`) or null, merged from its movie and TV lists and kept 24 hours (fetched once however many requests find it expired); `?country=ES` (repeatable, up to 10) puts the services offered there first, without leaving any out; with TMDB down, the stored services, by name, and the other platforms, marked by the header `X-Catalog-Partial: 1`
- `PUT /media/{id}/episodes/{season}/{episode}`, `POST /media/{id}/episodes/bulk` and `POST /media/{id}/rewatch` take an optional `watched_at` (with `utc_offset_minutes`); on an episode already watched, `PUT` ignores it. `PUT`'s `rating` replaces the episode's grade: leaving it out (or null) clears it
- `GET /media/{id}/status-history` — every status the title has had, newest first, with the moment each was set (`changed_at`, null when unknown; `limit`, `offset`)
- `GET /media/{id}/rewatch-events` / `DELETE /media/{id}/rewatch-events/{event_id}`
  — list individual watch events, the first watch (`is_initial`) included, newest first, or remove one of them
- `PUT /media/{id}/poster` / `DELETE /media/{id}/poster` — premium: set a custom
  poster (TMDB alternate or upload) on one owned entry, or clear it back to default
  (clearing needs no premium)
- `PUT /media/{id}/backdrop` / `DELETE /media/{id}/backdrop` — premium: same as
  above for the landscape backdrop/banner image; clearing needs no premium
- `PUT /media/{id}/episodes/{season}/{episode}/still` /
  `DELETE /media/{id}/episodes/{season}/{episode}/still` — premium: per-episode
  custom still override; same shape as the item-level poster/backdrop
- `GET /catalog/search?q=...&type=film|series|book&language=en|gl|pt|es|eo` — titles of one kind, 10 films or series
  from TMDB (the titles Renar holds when TMDB is down) or 20 books from [Open Library](https://openlibrary.org) (no key
  needed). Each result is `{id, type, title, year, poster_url, overview, authors: [{name}], page_count}`, where `id` is
  the Renar title id to keep and `poster_url` an `/images/` URL. Requires `TMDB_API_KEY` in `.env` for films and series
  (free key from https://www.themoviedb.org/settings/api — v3 key or v4 read token both work)
- `GET /catalog/trending?type=...` / `GET /catalog/popular?type=...` — Explore feeds (books: Open Library's daily and
  yearly trending, the same shape)
- `GET /catalog/{id}?language=...` — a title's details for any type: `{id, type, title, year, poster_url, backdrop_url,
  overview, genres, authors, page_count, original_title, runtime_minutes, total_episodes, total_seasons, tagline,
  vote_average, vote_count, show_status, last_air_year, seasons, release_date}`; fields a kind lacks are null
  (`poster_url` is a premium user's own poster when they set one, as in search; the shared one otherwise)
- `GET /catalog/{id}/credits` — a film's or series' cast, crew and directors (or creators), each with `id` (the Renar
  person id) and `profile_url`
- `GET /catalog/{id}/seasons/{season}?language=...` — a series' episodes of one season, with guest stars and `still_url`.
  `leaked_at` is when an episode that is still to air where the caller is (`X-UTC-Offset`) got out, for an account with `shows_leaks`; null for every other
  episode and account
- `GET /catalog/{id}/artwork?kind=poster|backdrop` — a film's or series' alternate posters or backdrops, the list a
  custom picture is picked from: `[{artwork_id, preview_url, url}]`
- `GET /catalog/{id}/seasons/{season}/episodes/{episode}/stills` — the alternate stills of one episode, same shape
- `GET /catalog/{id}/editions?language=...&offset=0` — a book's editions, 50 a page (a shorter page is the last), the
  language's first, then newest first: `[{edition_id, isbn_13, isbn_10, page_count, publisher, publish_year, language, poster_url}]`
- `GET /catalog/{id}/adaptations` — a book's films and series, or a film's or series' books, from Wikidata:
  `[{id, type, title, year, poster_url, match: direct|part|whole, in_library}]`, stored and refreshed after 30 days;
  Wikidata down on a first look is 503 "Adaptations are unavailable right now"; Open Library down while a
  film's or series' books are first looked up is 502 "The book catalog is unavailable"
- `GET /catalog/isbn/{isbn}?language=...` — the book an ISBN-10 or ISBN-13 names (hyphens allowed):
  `{title: <details>, edition: <edition>}`; a bad check digit is 422 "Not a valid ISBN", an unknown one 404
  "No book with that ISBN". A book entry's `edition` (and `edition_source`: `guess|picked|isbn`) is guessed
  in the app language on `POST /media` (`language`), or set there and on `PATCH /media/{id}` with
  `edition_id` (the Renar edition id; null clears it) or `isbn`; an edition of another book is 422
  "That edition belongs to another book"
- `GET /images/titles/{id}/poster?size=`, `GET /images/titles/{id}/backdrop?size=`,
  `GET /images/titles/{id}/seasons/{season}/episodes/{episode}/still?size=`, `GET /images/people/{id}?size=`,
  `GET /images/artwork/{artwork_id}?size=`, `GET /images/editions/{id}?size=`, `GET /images/covers/{id}?size=` (the
  cover a book search result shows) — public pictures, stored once; sizes
  `w92`…`w1280` or `original`, a size outside them is 404
- `GET /media/by-title/{title_id}` — the caller's entry for one title (a title id from the catalog)
- `GET /stats` — watch time, films/episodes watched, shows completed, books read (`books_read`, rereads included), books being read (`books_reading`), pages read (`pages_read`), favorites, top genres; `utc_offset` (minutes east of UTC, default 0) is the caller's clock for watches without their own. Watch requests may send `X-UTC-Offset: <minutes>` so each watch keeps its local day (see design-decisions.md, "Each watch keeps the clock it was made on").
- `GET /stats/ranking/metrics` — premium: list of available leaderboard metrics
- `GET /stats/ranking?metric=...` — premium: percentile rank on one metric
  (defaults to the metric the user ranks best on)
- `GET/PUT/POST /media/{id}/episodes...` — per-episode watched/rating tracking
  (`PUT .../episodes/{season}/{episode}`, `POST .../episodes/bulk`); responses include
  overall grade, episode average and combined score, plus `season_completed`
  when the write just finished a season
- `PUT/DELETE /media/{id}/seasons/{season}/rating` — grade (1-100) for a season;
  only once every aired episode of it is watched (409 otherwise)
- Finishing a series (`POST /media` or `PATCH /media/{id}` with `"status": "completed"`) marks every aired episode. The
  Rust server waits 3 seconds at most for seasons it doesn't know: `episodes_watched` in the answer counts those known by
  then, the others are marked afterwards, and `library_changed` on `/events` says when
- `GET /media/episode-ratings?title_id=&season=&episode=` — community average of one episode;
  `GET /media/episode-ratings/show?title_id=...` — community average of every
  rated episode of a show, in one call; both answer 422 for a title that isn't a show
- `GET /diary?page=&page_size=&type=film|episode|book&from=&to=&utc_offset=&utc_offset_to=` — the
  account's watch log, newest first: one dated row per watched episode,
  completed film or finished book. `from`/`to` are UTC days unless `utc_offset` (minutes east
  of UTC, at the start of `from`; `utc_offset_to` at the end of `to`) gives
  the caller's own; `lang` takes the same languages as `GET /media`
- `GET /users/search`, `GET /users/{id}[/followers|/following|/media]`,
  `POST/DELETE /users/{id}/follow`, `GET /feed` — social graph and activity feed
  (`/media` and `/feed` are [paged](#paging) and take the same `lang` as `GET /media`). A banned
  account's profile and sub-endpoints answer `410 Gone` ("This account is suspended"),
  and it is left out of search, the feed, follower and following lists
- `POST/DELETE /users/{id}/block`, `GET /users/blocked` — block a user (neither
  side sees the other's comments, reviews, profile or library, and a blocked
  profile answers 404 like a missing one), undo it, and list your own blocks
  ([paged](#paging))
- `POST/DELETE /users/{id}/report`, `POST/DELETE /media/reviews/{id}/report` —
  report a profile or a review to the moderators (optional `reason`), or take
  the report back; `reported_by_me` on the profile and review responses
- `GET/POST /comments`, `DELETE /comments/{id}`, `POST/DELETE /comments/{id}/like` and `.../dislike`,
  `POST/DELETE /comments/{id}/report` — comments (global per title, by its title id)
  with likes, nested replies and retractable reports; a reply's title/season/episode
  scope is resolved from its thread root, not stored per-reply. A comment on a film or book takes
  no `season` or `episode`; one on a show names both or neither (422 otherwise). `GET /comments`
  takes `sort=desc|asc` (newest or oldest thread first; default `desc`) and is [paged](#paging) by top-level
  comment, each page with at most 1000 of their replies, oldest first.
  Comments, reviews, ratings and list items answer 422 "That title is of another media type" for a
  `title_id` whose title has another media type than the request's
- `GET/POST /media/reviews?title_id=...` (or `media_type` and `title`), `PATCH/DELETE /media/reviews/{id}` —
  reviews of a title (`text` up to 10000 characters, `rating` 1-100), newest first and unpaged; one per
  user and title (409 for a second), written only by admin-whitelisted reviewers
- `POST/DELETE /media/reviews/{id}/like` and `.../dislike` — like or dislike a
  review; a user holds at most one of the two per review
- `GET/POST /lists`, `GET/PATCH/DELETE /lists/{id}`, `POST /lists/{id}/items`,
  `DELETE /lists/{id}/items/{item_id}`, `PUT /lists/{id}/items/reorder` — the account's own lists (`name` up to
  100 characters; an item is a catalog `title_id`, or `media_type` and `title`; 409 for a title already in the
  list); reorder takes every `item_ids` of the list in the new order, at most 2000. `GET /lists` is
  [paged](#paging); `GET /lists/{id}` takes the same `lang` as `GET /media`
- `GET /favicon.ico` — the renar icon, for the browser tab on the API root and
  the admin panel
- `GET /premium/palette` — suggested color swatches for every premium color picker
  (not an enforced allowlist — any well-formed hex is accepted)
- `PATCH /premium/style` — premium: set avatar ring color / username color /
  Home season & series progress colors / per-tier Upcoming countdown-pill colors
  (`countdown_colors`, keyed `urgent`/`soon`/`later`/`past`) / per-status Library
  colors (explicit null clears one; `countdown_colors` and `status_colors` merge
  per-key)
- `POST/DELETE /premium/verification-request` — request or withdraw the verified-badge
  request (withdrawal needs no active premium; granting is admin-only, see below)
- `GET /notifications` (+ `/unread_count`, `POST /{id}/read`, `POST /read_all`,
  `DELETE /{id}`, `DELETE /notifications` for all of them) — new-episode notifications for tracked shows,
  newest first, [paged](#paging)
- `GET /badges/catalog` (public): every badge with its subject and `thresholds`, the count each level needs, lowest first. `days` is
  within how many days each has to be reached, for `binge`, and empty for the rest. `GET /badges/mine`: the caller's
  shelf and daily streak; `GET /users/{id}/badges` — the same for a profile the caller may see, where
  the streak goes on or not by the clock of its owner's newest watch, else by UTC. The badge of a year (`year`,
  its tier is the year, for a watch tapped in each of its 12 months) also has `most_watched`, the ids of up to 6 titles its picture is made of
- A badge's `tier` goes by the levels, from 1: Unranked, Wood, Iron, Bronze, Silver, Gold, Platinum, Emerald, Ruby, Diamond. The daily
  streak's is its days, and its level is `rank` (null for the others). `days` is within how many days a level of `binge` was reached (null
  for the others). For a badge about a show, `top_tier` is the highest level its regular episodes are enough for (null for the others), and
  `is_complete` says that this is the badge of that level and that its owner has every episode aired so far: seen within a day of
  airing (`on_air`), or all in one window of that level (`binge`). The lower levels of the same show never say it
- `GET /badges/streak/days?from=&to=&utc_offset=` — the days behind the caller's daily streak, both ends included and at
  most 42 days (422 otherwise): `days` has those with something on them, in order, each with `watched` (the lines
  `GET /diary` has on it) and `counts` (whether it counts for the streak); `earlier` says if anything was watched before `from`.
  `utc_offset` is the clock of watches without one, for `watched` only: the streak counts those in UTC. Only the Rust
  server has it
- `GET /badges/unseen`, `POST /badges/seen` — the badges whose full-screen card is still to show, and marking them shown
- `GET /badges/progress`, `PUT /badges/showcase`: premium. How close every next level is, and up to 6 badges to show first. `next_threshold` is
  null when the show has no episodes for another level, or there is none; `next_days` is within how many days, for `binge`. When a better
  level of a showcased badge is earned, it takes the place
- `GET /events` — server-sent events for the caller's other sessions; the
  token is checked again every 5 minutes, at most 10 streams per account
- `GET /upcoming` (+ `/history`) — countdown feed: next episodes and film premieres
  for tracked titles, soonest first and [paged](#paging), plus a history of past ones (its pages go back by date:
  `before`); both take the same `lang` as `GET /media`
- `POST /export/data` (202; 409 while one is being built), `GET /export/data/status`, `GET /export/data/download`
  — build the account's Renar export in the background, follow it, and download it while it is ready (404
  otherwise; the download is the whole file, no HTTP range requests); works for a banned account too
- `GET /t/{title_id}`: a web page about a title for someone without an account, in the first language of
  `Accept-Language` it speaks (`en`, `gl`, `pt`, `es`, `eo`). A 404 is a page too. Only the Rust server has it.
- `GET /health` — `{"status": "ok"}` while the server answers; `GET /` — the same, with a
  message and the server's version
- `GET /import/sources` — the importers (`kind`, `label`) for the file picker
- `POST /import` (multipart `file`, optional `claimed_kind`) + `GET /import/status` — import a file in the
  background; the status endpoint reports progress. The kind is read from the file: a TV Time GDPR export
  zip, or a Renar export (a 7z archive with a
  `manifest.json` of format version 3). Titles in it are named by `source`, `ref`, `title`
  and `year`, and a series also by `other_ref`, its number at TheTVDB if it has one, never by a Renar title id; an export of another version is answered 422
  "This export is from an older version of Renar and can't be imported". One import per account at a time,
  whatever its kind (409 while one runs). A Renar export brings back everything but its `activity.json`, its
  `badges.json` (a file can be edited, so badges are only exported), the followers and the account's own identity (name, e-mail, premium); reviews only for an account on the reviewer
  whitelist and premium pictures only while subscribed, both counted as skipped otherwise. In both kinds, a file that unpacks to more than an import may read is 413 "This file is
  too large to import.", a damaged one 422 "This file is damaged and can't be read.", and a reader that can't
  start 503. The Rust server also refuses one with over 100,000 titles ("This file has too many titles to import: 100,000 is
  the most.") or over 20,000 comments ("This file has too many comments to import: 20,000 is the most."), and stops an
  import after 6 hours ("The import took too long and was stopped. What it had imported by then is kept."): these come
  as the `error` of the status, with the `summary` of what was done. `GET /import/status` shows a running import before
  a finished one. At its end, also a failed one's, the account's other sessions get the live event `library_changed`, and
  `settings_changed` once its profile changed
- `GET /images/{hash}` — content-addressed stored files (avatars, profile
  backgrounds, custom posters, custom backdrops, episode stills)
- `GET/POST /svc/bans`, `POST /svc/strikes` — machine-to-machine, guarded by
  `INTERNAL_SERVICE_SECRET` (not the admin session): lets the frontend's own
  web-server anti-abuse guard share this server's persisted ban/strike state
  (see [anti-abuse.md](anti-abuse.md)); deliberately not under `/internal/`,
  which is honeypot bait. The Rust server bans an IPv6 address with its whole /64 network: in `temp_bans` the key is the
  network (`2001:db8:1:2::`), in `ips` the address that earned the ban, so compare the first 64 bits
- `GET /admin` — the HTML admin panel, for people: see [The admin panel](user-guide.md#the-admin-panel)

## Paging

Every list that can grow takes `limit` (1-500, default 60) and `offset` (default 0), answers 422 outside those
bounds, and says the size it used in the `X-Page-Size` header. A page shorter than that is the last one. An entry's
own short histories (`/media/{id}/status-history`, `/media/{id}/rewatch-events`) take the same two, up to 200 at a
time and 200 by default. `GET /diary` has numbered pages (`page`, `page_size`) because the app shows their count.
