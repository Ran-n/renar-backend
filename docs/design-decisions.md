<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/07/09 08:10:01.809974
+ Revised: 	2026/12/29 23:41:39.771072
-->

# Design decisions

[README](../README.md) · [User guide](user-guide.md) · [Development guide](development.md) · [API reference](api.md) · [Environment variables](environment-variables.md) · [Anti-abuse](anti-abuse.md) · **Design decisions** · [Data safety audit](data-safety-audit.md)

Non-obvious architectural and tuning choices, grouped by area, with the
reasoning behind each so future changes don't accidentally re-break the
original problem. Running a server is in the [user guide](user-guide.md);
`.env` reference in [environment-variables.md](environment-variables.md).

## Data model

### Titles vs. library entries

`titles` holds the shared, catalog-sourced facts about a film/show
(title, year, poster, genres, TMDB id) — one row no matter how many users
track it. `library_entries` (formerly `media_items`) holds one user's
personal state against a title: status, rating, notes, progress, favorite.

**Why:** ratings, comments and "how many people are tracking this" are
naturally community-scoped (per title), not per-tracking-row. Keeping
catalog metadata on the entry would mean N duplicate copies of the same
poster URL for N users, and updating a title's metadata would require a
bulk update across every user's row instead of one write.

### Addresses: Python trims all whitespace, the database checks spaces only

`credentials.normalize_email` strips every whitespace character (`str.strip`)
and lower-cases; every writer of `users.email` and `pending_email` goes through
it. The check constraints (`ck_users_email_normalized`, from migration
95aea857ab64) say `lower(btrim(email))`, which trims spaces only. Python's
trim is a superset, so every stored value passes the check. Narrowing the
Python trim to spaces would let a pasted address with a tab or line break reach
the constraint and fail there, so the asymmetry stays. The migration itself
is shipped and isn't edited.

### An airing show is never completed

`catalog/progress.py` owns the watch-status rules every progress path
shares (per-episode toggles, `PATCH status=completed`, TV Time and Renar
imports). An entry whose every aired episode is watched becomes
`completed` only when its show has ended (`show_status` in
`constants.ENDED_STATUSES`), or when the status is unknown. A still-airing
show stays `watching`. When a TMDB refresh changes `show_status`
(`tmdb_store.sync_title_details`), `refresh_title_entries` re-resolves
that title's `watching`/`completed` entries: a show that ends completes
its caught-up entries, and a revived one reopens them. Migration
`c4e8a1d07f52` moved existing completed entries on airing shows back to
`watching`.

A refresh leaves a user's own completion of an *ended* show alone when no
episode is counted (`apply_status(keep_user_completion=True)`): nothing was
auto-promoted, so there is nothing to undo, and a Renar-created or imported
completion with no episode rows survives later TMDB syncs. An airing show
still reopens: a completed entry with nothing counted goes to `watching`, never
`want_to_watch`, because the show is still on the air. Unmarking the last episode goes
through `resolve_status` without the flag and reverts an auto-promotion to
`want_to_watch`, as before.

**Why:** "completed" means nothing left to watch, which an airing show
can't promise. Auto-completing it (formerly labelled "Caught up") dropped
it out of every "In progress" filter until the notifier happened to catch a
new episode within 7 days of airing.

**Imports:** a Renar import applies the same rule to every entry it touches
(`users/renar_import_library.py`, `_sync_progress`): a `completed` entry on
a still-airing show becomes `watching`, which also corrects exports written
before airing shows stopped auto-completing. Episodes that finish an airing
show otherwise go through `caught_up_status`, as in the TV Time import.

Specials (season 0) are counted in `episodes_watched` like any episode, but
finishing a show neither needs them nor may use them in place of a regular
episode: TMDB's episode total leaves them out, so three specials used to
complete a show with three regular episodes left (`regular_episode_count`,
`aired_episode_total`).

### Only aired episodes count as left to watch

An entry answers `episodes_aired` and `episodes_left`, counted in `catalog/progress.py` by the rules above, beside
`total_episodes`, which stays every announced episode. The season totals count aired episodes too, but never fewer than
there are up to the episode they are shown beside, which can be one still to air.

**Why:** the apps divided by TMDB's total, which holds announced episodes, so a reader who was up to date still saw
episodes "not seen" and a bar that never filled. The status can't tell them either: an airing show stays `watching`
when caught up. The server answers the counts, not a ready-made "up to date", so that a bar and a number come from
the same two fields.

**Speed:** a page's entries are counted in one query (`prefetch_episode_counts`), and `GET /media/keys` counts the
whole library in one. Only single entries are counted on their own.

### Rating scale: 1-100

Ratings on library entries and per-episode watches use a 1-100 integer scale. What would previously have been entered as "8" on a 1-10 scale is now "80"; fractional values like "7.9" that couldn't be expressed before can now be entered as "79".

**Why:** 100 points of resolution lets users express fine-grained preferences without requiring floats. With 100 distinct values, displayed averages are rounded to the nearest whole integer (no decimal) — the extra resolution makes a decimal redundant and the display cleaner. The `GET /stats` rating distribution is bucketed into deciles (10 bins: "1-10", "11-20", ..., "91-100") for display purposes; this keeps the chart readable regardless of how sparse individual values are. TV Time imports are rescaled from 1-5 stars to 1-100 (multiplier ×20); TMDB's 0-10 `vote_average` float is rescaled to 0-100 (×10, rounded to int). Historical data was migrated by multiplying existing 1-10 values by 10 (migration `b5f3a1c9d7e2`).

### Title identity: `tmdb_id`, falling back to a normalized key

A title's identity is its `tmdb_id` when TMDB has a match; otherwise a
normalized `title_key` derived from the entered title. This lets manually
entered items (no TMDB match) still dedupe and share a `Title` row across
users, instead of every user's manual entry creating its own untracked
title.

### Clients name titles by Renar id (item 84, 2026-12-10)

**Why:** the public API must not name its suppliers (TMDB, Open Library, TVDB, Wikidata), so a client cannot
address a result by `tmdb_id` or `openlibrary_work_id` once item 85 removes them from the API. Every title the API
shows therefore has a `titles` row and a stable Renar id from the first answer that shows it.

**How:**
- **Stubs on first sight.** Search, trending, popular and details write one `titles` row per result, from the
  supplier's own answer only (name, year, poster, type, supplier id): no extra supplier call. `catalog/title_seen.py`
  `upsert_seen_titles(db, kind, results)` is one `INSERT ... ON CONFLICT` per answer on the partial unique index of the
  supplier id, so concurrent answers for one title make one row. It never renames an existing row, only fills a
  missing year or poster, and commits. Details of a title no answer showed first create the stub after the fetch,
  so that first payload is not cached; the next details call caches it.
- **Seen, not kept.** Each answer sets `titles.last_seen_at`; in the Rust server only when that is over a day old. A stub is not a library title: the search fallback
  (`search_local_titles`, used while TMDB is down) lists only titles someone has in a library.
- **Filling on add.** An add onto a stub (or a title first named by a comment) takes the caller's runtime, episode
  count, poster, year and genres wherever the row lacks them (`catalog/titles.py` `fill_from_spec`). A book is filled
  from Open Library only (`catalog/book_titles.py`); while Open Library is down the title is a stub of the caller's name and
  the work id only (no year, poster, author, page count or genres) until the next add or details call completes it.
- **Redirects on merge.** `merge_titles` writes `title_redirects(old_id -> new_id)` before it deletes the loser and
  repoints the redirects that named the loser, so chains stay flat and every redirect names a live title.
  `old_id` is not a foreign key: its row is gone by design. `catalog/title_ids.py` `resolve_title(db, id)` follows one
  hop and raises 404 "Not found" otherwise.
- **Cleanup.** The daily `title_gc` task (`catalog/title_gc.py`, 1440 minutes, batches of 1000) deletes a title when
  nothing references it (library entry, comment, review, list item, grade of an episode, redirect into it, or a
  book <-> screen link to a title that is kept) and it was last seen, or created when never seen, 30 days ago. Rows
  without a cascade go first (cached TMDB payloads, episodes, genres, people, companies, networks, countries); editions,
  authors and links cascade. In the Rust server a total of episode grades that nobody gives any more
  (`rating_count = 0`) keeps no title, and goes with it. People no title links are deleted in the same run once no answer has named them for 30
  days (`people.last_seen_at`, set by every upsert): a credits or season answer gives out person ids without linking
  them to a title, and deleting those at once would let the next answer hand out another id for the same person.
- **Supplier ids stay.** `tmdb_id`, `tvdb_id`, `openlibrary_work_id`, `imdb_id` and `wikidata_id` remain in the database,
  which the server needs to talk to the suppliers; only the API stops showing them (item 85).

**Races:** each batch locks its rows and checks the references again before it deletes, so a reference committed
after the selection keeps its title (or person). A request that is about to reference a title it found takes
`SELECT … FOR KEY SHARE` on that title row first (`catalog/titles.py` `lock_for_reference`, used by
`find_or_create_title`, `book_title_for` and `routers/title_query.py`): the cleanup's delete then waits for the
request's commit and its re-check sees the new reference, and a title the cleanup already deleted reads as gone (a new
stub, or 404 for a title id).

**Upstream answers are read with a ceiling:** pictures stop past 6 MB (`http_body.IMAGE_MAX_BYTES`) and Open Library
and Wikidata JSON past 8 MB (`JSON_MAX_BYTES`), read in pieces, so an oversized answer is refused as the catalog being
unavailable without ever being held whole. A Wikidata answer cut at its 200-row limit stores what it has without
removing the links past the cut.

### One catalog router, no supplier in the API, no aliases (item 85, 2026-12-10)

**Why:** the API named its suppliers in its paths (`/tmdb/*`, `/books/*`, `/media/by_tmdb`, `/media/by_openlibrary`,
`/media/based-on`), its fields (`tmdb_id`, `openlibrary_work_id`, `openlibrary_edition_id`, `tmdb_url`) and its picture
URLs (TMDB file names). The owner decided (2026-12-10): one `/catalog` router for films, series and books, clients name
titles by the Renar title id from item 84, and the old names are removed, not aliased. There are no users before 1.0,
so no compatibility is kept: no old route answers, no redirect, no alias field.

**How:**
- **`routers/catalog.py`** (search, trending, popular, details), **`catalog_screen.py`** (credits, seasons, artwork,
  stills), **`catalog_books.py`** (editions, adaptations, ISBN). `type` is `film`, `series` or `book`; a series is a
  `tv_show` row. Every route after the list routes takes a Renar `title_id` (`/catalog/{title_id}/...`). The catalog's
  own key (TMDB id, Open Library work id) is read by `catalog/title_ids.py` `catalog_key` and never written into an
  answer; a title with no catalog entry (one a user made up) is 404 there.
- **Answers carry Renar ids only.** Results and details are `{id, type, title, year, poster_url, ...}`; people in
  credits carry `people.id`; editions carry `editions.id` as `edition_id` (an edition listed or named is stored
  first, so it has one). `routers/_catalog_answers.py` is the only place that shapes them.
- **Pictures under `/images/`.** `/images/titles/{id}/poster|backdrop`, `/images/titles/{id}/seasons/{n}/episodes/{e}/still`,
  `/images/people/{id}`, `/images/artwork/{artwork_id}`, `/images/editions/{id}` and `/images/covers/{id}` (the cover a
  book search result or a work's details show, by the catalog's cover number: such a result has no edition row yet),
  beside the store's `/images/{hash}`. A cover Open Library fails to answer is a 404 that is asked again next time,
  not remembered as missing (only Open Library's own 404 is).
  `routers/_picture_sources.py` finds the catalog file behind an id; `routers/catalog_images.py` serves it through the
  same guards as the old image proxy (size list, per-IP budget for new pictures, remembered misses, a limiter of its
  own, stored once). Pictures are stored under the catalog's own file names, so existing stored copies still serve.
- **Artwork ids.** An alternate poster, backdrop or still is named by `artwork_id`: the URL-safe base64 (no padding) of
  the catalog's file path (`/abc.jpg`). It needs no table and can only name a picture the decoder accepts
  (`image_urls.py`). A custom poster, backdrop or still takes `artwork_id` instead of a catalog URL.
- **Stored poster values keep their format.** A title's stored `poster_url` is still the catalog URL (or the Open Library
  cover in its storage form `/books/cover/{id}?size=M`), so no migration was needed. That string is a storage format,
  never a route: no API answer shows it.
- **Title ids in every other route.** `POST /media` takes `title_id` (or `title` and `media_type` for a title the
  catalog doesn't know); `PATCH /media/{id}` relinks with `title_id`; `GET /media/by-title/{title_id}` replaces the
  two `by_*` routes; `/media/keys`, ratings, the ratings batch (`title_ids`, up to 100, keyed by the id asked for, a
  merged title's old id answers under its survivor), episode ratings, reviews, comments, list items, the feed, the
  diary and upcoming use `title_id`. The book's edition is named by `edition_id`.
- **Removed:** `/tmdb/*`, `/books/*`, `/media/by_tmdb`, `/media/by_openlibrary`, `/media/based-on`, and the fields
  `tmdb_id`, `openlibrary_work_id`, `openlibrary_author_id`, `openlibrary_edition_id`, `tmdb_url`, `tmdb_ids`,
  `openlibrary_work_ids`, `custom_*_source_url`. The search and trending results lost `vote_average` and
  `vote_count`; the details keep them.
- **Errors name the catalog, not the supplier** (item 87): "The film catalog is unavailable", "The book catalog is
  unavailable", "Adaptations are unavailable right now". `tests/test_supplier_names.py` fails on any supplier name in a
  public path, schema name or field, and in any error detail built in the backend.
- **Media type is checked on every title id.** A comment, review or list item naming a title id of another media
  type than its own `media_type` answers 422 "That title is of another media type", the check `POST /media` uses
  (`routers/title_query.py` `check_media_type`).
- **Picture errors are not remembered.** A catalog server error answers 404 but is not put in the miss cache
  (`PictureUnavailable`), so the next request asks again; only a picture the catalog says is missing is remembered.
- **Relinks refresh the new title.** `PATCH /media/{id}` with a `title_id` refreshes that title's details from the
  catalog, as an add does, best-effort.
- **Owner-only pages keep supplier names** (the admin panel), and the privacy policy and the attribution texts keep
  naming the sources (their terms require it).

**Not done by this item:** the Renar import reads the supplier ids of an export (`renar_import*.py`); that is the file
format, not the API, and it stays.

### Books are back (2026-12-06)

Books were tracked once (Open Library, 2026-07) and taken out on 2026-07-19
(migration `a3f8c1e97b52`) together with YouTube, only to focus on films and
TV first, not because of a flaw. The owner brought them back on 2026-12-06.
They return through a new forward migration (`7a1b1bf45f01`), since
`a3f8c1e97b52` can't be undone; its downgrade deletes every book with all
its rows and rebuilds the enum without `book`.

- **Identity is the Open Library work id** (`titles.openlibrary_work_id`,
  `OL45883W`, unique per media type with `uq_title_openlibrary`). A work is
  the book across all its editions, so one book is one title, the way one
  TMDB id is one film; an edition id would split a book into one title per
  printing. A book with no Open Library match falls back to `title_key`
  like a manual film.
- **Authors are tables** (`authors`, `title_authors` with `position` in
  Open Library's order), not a text column: an author's name depends on the
  author, not the book, and a book can have several (BCNF). An author with
  an Open Library id is that id; one typed by hand is the same author only
  by the same name after NFC, trimming and collapsing whitespace
  (`uq_author_name_unlinked`). Case is kept, since an author's own spelling
  is part of the name (`bell hooks`).
- **`media_items.pages_read` is its own column**, not a reuse of
  `episodes_watched`, so episode stats, the feed and the hero card never
  count pages as episodes. It may pass the page total (a miscounted
  edition); the cap is `MAX_PAGES_READ`. Reading a page of a Planned book
  moves it to In progress, as a first episode starts a show; setting it
  finished fills `pages_read` up to the known total so "Read" and the
  progress bar agree.
- **`media_items.edition_pages`** is the reader's own copy's length (a
  fact about the entry, not the title). `pages_total` is `edition_pages`,
  else `titles.page_count` (Open Library's `number_of_pages_median`).
- **Statuses stay the same `WatchStatus` values**; the app words them for
  reading. A book is read as a whole, like a film: status changes create
  its whole-item watch event (`WHOLE_ITEM_TYPES` in
  `routers/_media_fields.py`), so a finished book is a diary entry and a
  reread is `POST /media/{id}/rewatch`.
- **A book's year may be far older than 1880** (down to -3000); films and
  shows keep the 1880 floor.
- **The backend proxies Open Library** (`/books/*`, item 73), as it does
  TMDB: the app never calls Open Library itself, so there is one cache (6 h,
  `openlibrary/openlibrary_http.py`), one identifying User-Agent
  (`Renar/<version> (+https://renar.breren.com)`, which Open Library asks
  API clients to send) and covers from one host. Covers are fetched once
  into the image store (`external_images`, source `openlibrary`, key
  `<cover id>-<size>`) with `?default=false`, so a cover Open Library lacks
  is a 404, not a blank 1x1 image. The cover route is public like
  `/tmdb/image`, since an image widget can't send a token; the same guards
  apply (numeric id, `S`/`M`/`L` only, a per-IP budget for new covers,
  remembered misses, a limiter of its own). The owner confirmed on
  2026-12-10 that covers stay public.
- **A cover is never narrower than the size asked for** (2026-12-20). Open Library's S, M and L are about 40, 180 and up
  to 500 pixels wide: `w92`, `w154` and `w185` get M, wider sizes L, and S is never used. S used to answer `w154`, which
  a phone then stretched to about 360 pixels.
- **"Popular" is Open Library's yearly trending list**: Open Library has no
  popular list, and a year of trending is the nearest steady one.
- **The server refetches a work on create**: `POST /media` with an
  `openlibrary_work_id` nobody has added yet fills the shared Title (title,
  year, authors, pages, cover, description, subjects) from Open Library, not
  from the body, so a client can't plant a wrong author or page count on a
  Title every reader shares (as TMDB-linked titles are filled from TMDB). An
  unknown work is a 404; while Open Library is down the body's values are
  used and a WARNING is logged, so adding still works. A merged work (Open
  Library's `/type/redirect`) is stored under the work it was merged into.
- **Outages are errors, not empty lists**: Open Library down, timing out or
  failing is `OpenLibraryUnavailable`, a 502 "Open Library is unavailable"
  from main.py's handler, logged at WARNING with the path.
- **Books in stats, lists, ratings and the feed** (item 74). `GET /stats`
  adds `books_read` (finished readings, rereads included), `books_reading`
  and `pages_read` (every book's `pages_read`, plus each reread's whole
  `pages_total`). Books add no watch time: they have no runtime, the
  watch-minutes trigger already returns 0 for any type but film and show,
  and the rankings rank watch time only (a reading metric would need its own
  column and trigger). A finish is an activity day for the streak (the
  event of a finished book, or a reread), never a page update. Since the
  owner's decision of 2026-12-10 a finished film counts the same way (its
  watch event once completed, or a rewatch; `catalog/book_stats.py`'s
  `whole_item_finishes`), as episodes always have; a film or book only
  started is no streak day. A
  finished book is a `type: "book"` diary row. A title is addressed by
  (`media_type`, `tmdb_id` | `openlibrary_work_id`) in ratings, the ratings
  batch (`openlibrary_work_ids`), reviews, comments and list items
  (`routers/title_query.py`): a book named by a `tmdb_id`, or a film or show
  by a work id, is a 422. `/media/keys` and list items return the work id;
  `GET /media/by_openlibrary` is the book's counterpart of `/by_tmdb`.
- **Every two-type branch was checked** (grep of `MediaType.film`,
  `MediaType.tv_show` and `"tv_show"` in `src/`, 2026-12-10). Made
  explicit, raising on any other type: the stats tally and the from-scratch
  watch minutes (`match`), the upcoming entry, `sync_title_details`,
  `sync_title_people`, the TMDB country codes, the notifier's fetcher choice
  (`tmdb_fetch_for`) and its match. Filtered to films and shows: the TMDB
  resync and the unmatched-title retry (before this, the retry would have
  searched TMDB's films for every book and linked one). Correct as they are:
  the TV Time import (films and shows only), the episode, season and
  episode-rating routes (shows only, 422 otherwise), the status rules of
  `catalog/progress.py` (shows only), Home's watch-next filter (every
  non-show is kept, so a book being read is up next), the feed's watch
  minutes (`else 0`), `/tmdb/*` (its `media_type` pattern is
  `film|tv_show`), the watch-date and watch-place routes (a book takes the
  whole-item path, like a film) and the diary's episode rows.
- **Book <-> screen links come from Wikidata** (item 75): neither TMDB nor
  Open Library holds them, and Wikidata states them: a film or series item
  says "based on" (`P144`) a literary work, which carries its "Open Library
  ID" (`P648`); films carry "TMDB movie ID" (`P4947`), series "TMDB TV
  series ID" (`P4983`). The queries also follow "part of" (`P361`) and "has
  part(s)" (`P527`) one step, so *The Fellowship of the Ring* (2001) links
  to *The Lord of the Rings* with `match: "part"` (said from the book's
  side: `direct`, `part`, `whole`). Property ids checked on their Wikidata
  pages on 2026-12-10 (`wikidata/adaptation_queries.py`); ids reach a query
  only after a full-match check, so no request text changes a query.
  Coverage is partial (WikiProject Movies counted `P144` on about 4 % of
  film items, mostly well-known adaptations), so "no link" is normal.
- **Stored, refreshed after 30 days**: one `title_adaptations` row per
  (book, screen title) pair, read from both sides, plus
  `titles.adaptations_checked_at`. The first view fetches (10-second
  timeout; Wikidata down is a 503 "Adaptations are unavailable right now", which the app
  shows as "try later", and nothing is stored); an empty answer is stored as
  checked. That first view creates at most 5 titles Renar doesn't hold yet
  (`SYNC_NEW_TITLES`; each costs Open Library or TMDB calls, and a page
  mustn't wait on up to 200 of them): titles already stored link at no cost,
  and the rest are created by a background refresh right after the response
  (one queued per title at a time, at most 64 queued). Every query ends in an
  `ORDER BY`, so a cut answer (200 rows) is the same every run, and logged; a
  title whose refresh fails is due again a day later, behind the titles due
  now, so one failing work can't hold the head of the daily queue. Any other
  error on one title is logged with its traceback, that title is deferred the
  same way and the rest of the run goes on; the run then raises, so it is
  recorded as failed. A link whose title was deleted since it was found is left
  out (not stored, not stamped), and a title being refreshed deleted meanwhile is a 404;
  rows 30 days old are refreshed after the response and by the
  daily `adaptations_refresh` task (oldest first, 200 a run), so a page never
  waits on Wikidata after the first time. The titles at the other end are
  created from TMDB (an id TMDB no longer knows is dropped, logged at INFO)
  or Open Library. Etiquette: Renar's User-Agent (Wikimedia requires an
  identifying one), at most 2 queries in flight, answers cached 6 hours.
  Merging two titles moves their links to the survivor.
- **Links aren't user-submitted (yet)**: Wikidata is open to edit, so a
  missing link can be added there and Renar picks it up within 30 days.
- **The HTTP clients are not closed at shutdown**, like TMDB's: they are
  module-level and the process exit frees them; closing them in the
  lifespan would break every later in-process app start (the test suite's).
- **Each reader's edition is a row of its own** (item 76): `editions` holds
  one row per Open Library edition someone has (page count, ISBN-13 and
  ISBN-10, publisher, year, MARC language, cover id), shared by its
  readers and deleted with its title; `media_items.edition_id` points at
  one (`SET NULL` when it goes) and `edition_source` says how it was chosen
  (`guess`, `picked`, `isbn`). `pages_total` is `edition_pages`, else the
  edition's page count, else the title's. Changing the edition keeps
  `pages_read`; clearing it (`edition_id: null`) is kept as
  `picked` with no edition, so the daily guess doesn't bring one back.
  Merging two titles moves their editions to the survivor.
- **One ISBN is one edition, kept as 13 digits** (`catalog/isbn.py`): an
  ISBN-10 becomes its ISBN-13, hyphens and spaces go, a wrong check digit is
  a 422 before Open Library is asked: "Not a valid ISBN" on the ISBN lookup
  (`GET /catalog/isbn/{isbn}`), the field's validation message on
  `POST /media` and `PATCH /media/{id}`. `editions.isbn_13`
  is unique; Open Library has a few duplicated records, so an ISBN another
  edition already holds is stored only on the first one.
- **The guess**: when a book is added without a named edition, among the
  work's editions in the app language (`en` eng, `es` spa, `gl` glg, `pt`
  por, `eo` epo) that have a page count, the one published most recently,
  a cover breaking a tie; with none in that language, the same over the
  English editions; with none there either, no edition (the title's count
  applies, and the guess isn't tried again). Never a third language: the
  first rule took the newest edition of any language, which gave a
  Galician or Esperanto reader of *Pride and Prejudice* a 2024 Romanian
  edition; the owner decided on 2026-12-10 that English is the only
  fallback, for the add-time guess and the daily task alike. The newest is the one most
  likely on sale today. Compared on 2026-12-10 with Open Library's search
  API pick (`q=key:/works/X language:spa&editions.sort=new`, one newest
  edition) over 5 works x 4 languages: the two agreed in about 7 of 12
  comparable cases, and in about 6 the search pick had no page count, which
  the guess exists to give, so the guess reads `/works/{id}/editions.json`.
  Three of the works had no Galician edition at all. A work's first 1000
  editions stand for it (Pride and Prejudice has about 4000); the list is
  cached mapped for 6 hours. Known limit, kept by the owner's decision of
  2026-12-10: an edition past the first 1000 is neither listed nor
  guessed, though an ISBN or a picked id still finds it.
- **Open Library down when a book is added**: the book is added with no
  edition (logged at WARNING) and the daily `book_edition_guess` task
  (oldest first, 200 a run) guesses later
  in the reader's account language. A picked edition or an ISBN needs Open
  Library, so it answers 502 then; it is checked before anything is
  stored, so a wrong or unknown edition adds nothing. The Rust server's
  task passes a book that Open Library fails on and stops after three in a
  row. One that failed goes behind all the others (`tried_at` in
  `unguessed_books`), so a few that always fail neither end every run at
  its start nor use up its 200. The Python server's stops at the first
  failure. `adaptations_refresh` goes by the same three, and a title that
  failed waits a day.
- **A Renar export re-imports books whole** (item 83,
  `users/renar_import_books.py`): a book row finds its entry by its work id
  (two books called "Emma" stay two), its Title comes from Open Library as
  on `POST /media` (the file's values only while Open Library is down), and
  a new entry takes `pages_read` and `edition_pages`; one already there
  keeps the larger `pages_read`. A malformed work id, or one Open Library no
  longer has, falls back to the title text; a work Open Library merged
  into another lands on the entry the reader already has for it. The edition is looked up again
  on Open Library by its id and kept only when it is one of the work's: a
  file can't write facts onto an `editions` row other readers share. While
  Open Library is down the run stops asking: an edition already stored here is
  used, and any other the reader chose waits in `media_items.wanted_edition_id`
  for the daily `book_edition_guess` task, which gives it as `picked`.

### Import reconciliation keys on the raw source name, not the resolved title

`_process_show`/`_process_movie` (`users/tvtime_import.py`) look up whether
a row is already in the user's library using an identity built from the
*raw* TV Time export name (`title_key_of(name)`), not the title TMDB
resolved this run (`final_title`).

**Why:** when a row's TMDB match fails, the created `Title` has no
`tmdb_id`, so its `title_key` is `title_key_of(name)` — `final_title
== name` in that branch (see `_process_show`'s fallback). A later re-import
where TMDB *now* resolves a match produces a `final_title` that's TMDB's
own text — routinely a different language, punctuation, or capitalization
(TV Time's "Aqui no hay quien viva" vs. TMDB's "No One Could Live Here").
Looking the row up by that resolved text missed the existing unmatched
entry entirely, so re-importing after a transient failure cleared up didn't
heal the row — it silently created a duplicate `LibraryEntry` for the same
show. `name` is stable across re-imports of the same account, so keying on
it instead finds the earlier unmatched row reliably; a genuinely new title
still gets created under its resolved identity as before, since the lookup
just misses `existing_map` in that case too.

`backfill_title_tmdb_id` (`catalog/titles.py`) also now takes an optional
`title` and overwrites the row's stored title unconditionally (not just
filling a gap, like its other metadata params) when given — an unmatched
row's title is only ever the raw source text, and a newly resolved
`tmdb_id` means the caller's resolved title is strictly better information,
not just a fallback. Without this, a reconciled row kept displaying its
original raw/untranslated name forever even after gaining a `tmdb_id`.

When the `tmdb_id` is already another `Title`'s, `merge_titles`
(`catalog/title_merge.py`) folds the unmatched row into it: entries,
comments, reviews, list items and episodes move over, and
where a user, list or episode already has one on the surviving title, that
one is kept. The rating totals are left to the triggers, which follow the
moved entries. The cached payloads of the row that goes are deleted: two titles
never have one TMDB number, so they aren't about the one that stays.

### A TV Time row matches a title by its id; a name matches only a title with no id (decided 2026-12-15)

`_load_existing_titles` (`users/tvtime_import.py`) keys a title the user
already tracks by its TMDB id and its TVDB id, and by its name only when it
has neither. The name rule is the one `renar_import_library._LibraryIndex.find`
follows.

**Why:** two titles with different ids can share a name: "Dune" (1984) and
"Dune" (2021) are two films. Merging a row into the other one put a new
film's import onto the user's existing entry, with its watches, rating and
episode history. An entry with no id is the one case a name may stand for
the title: an earlier import that TMDB did not match, which a later run heals
when TMDB resolves it (the existing `existing_map` test covers it).

**A film row no catalog matched** carries no id that could tell it apart from
a tracked title of the same name, so it joins that title's entry whatever ids
the title has (the `any_name` keys in `existing_map`), instead of becoming a
second, id-less entry of the same film. A show row never takes this path: its
TheTVDB id (TV Time's `tv_show_id`) is its identity and always gives it a TVDB
key, so a show with another TVDB id is another show even when the name matches.

**Consequence:** a tracked, unwatched film that has a TMDB id is searched
again on each re-import, since the skip for unwatched films needs a name key.

### An import never merges two titles, and numbers only its own (decided 2026-12-26)

A title without a TMDB or TVDB id is shared by its name. A TV Time row pairs a
name with a series id, both written by whoever made the file, so it could give
everybody's title the id of another series, or merge a made-up title, with its
episodes and TVDB id, into a famous one. Now `catalog/title_claims.py` lets an
import number a title only when no other account has an entry, comment (replies
included), review or list item on it and no other title holds the number.
Otherwise both titles stay as they are and only the importer's own entry, review,
badges, list items and comment threads move to the numbered title
(`title_merge.move_own_rows`). A thread somebody else replied in stays where it
is, because the replies aren't the importer's. The same rule holds for a title
known by its TVDB id alone. Two titles are merged only by the daily
`unmatched_title_retry`, which asks TMDB itself, and by a book's page.

An entry that moves keeps its notes and all its episode watches, also those of
episodes the numbered title doesn't list: they stay in the history and the watch
time and are exported, but the title's episode list doesn't show them, and they
don't count towards finishing it (see "Episodes a catalogue takes back"). When the importer already has an
entry on the numbered title, that one stays and the other goes with its watches,
as in a merge; the import then adds the watches in the file to the one that stays.
The title given up is left to the daily title cleanup once nobody uses it.

The TVDB id of a row is stored on a shared title only when it led to the match,
through TMDB's `/find` or TheTVDB's own names for the series. A match by the
row's name alone says nothing about the id, so the title gets the TMDB id only
(its details sync adds TMDB's own TVDB id later), and a title already known by its
TVDB id doesn't take a TMDB id found that way. A re-import finds such a title by
the TMDB id, or by its name while TMDB doesn't answer.

**Consequence:** a shared title without a number is no longer completed for
everybody by one person's re-import. The daily match still does that, and everyone
who imports the series lands on the same numbered title anyway. A title matched by
a name that differs from TMDB's is not found again while TMDB is down, so a
re-import at that moment adds the series a second time.

### The catalogue names a title, not the first file that numbered it (decided 2026-12-26)

An import that names a title by its number creates it with the file's name when
the catalogue doesn't answer, and that name used to stay for everybody. The first
details that arrive now replace it: TMDB's English name (`tmdb_store._sync_text`),
Open Library's for a book, when it is added or its page opens
(`book_titles.fill_book_gaps`, `named_as_stored`), TheTVDB's for a series
only it knows (`tvtime_import._store_tvdb_facts`). `title_key` isn't touched: a
numbered title has none, so a new name can't collide with another title.

### Episodes a catalogue takes back, and episodes another one lent (decided 2026-12-28)

Storing a season only ever added episodes. One that TMDB deleted or renumbered stayed, so a series could never be
finished, and one whose episodes came from TheTVDB kept them beside TMDB's once it got its TMDB number.

- **A season's answer replaces its list** (`Work::replace_season`) when it is of today, every row of it could be read
  and it isn't empty. An old copy, given because TMDB is silent, a damaged one and an empty one only add: what they lack
  may be there. A season that has more episodes than the series' details count is asked for again, even when it was over.
- **A list from another catalogue is only lent** (`borrowed_episodes`) once its title gets a TMDB number, from an import,
  the daily match or by joining two titles. It stays until every season of TMDB's own has been answered. Then TMDB's list
  takes its place in one transaction, and what isn't in it goes, seasons and specials too (`Work::end_borrowing`). Until
  then the reader sees the old list, not none. Of the answers there are before that, only a season with the same episode
  numbers in both lists takes the names, days and lengths (`Work::refresh_lent_season`): any other would mix two ways to
  number them.
- **A season that can't be read whole is answered all the same.** Its readable episodes are TMDB's last word, so it
  doesn't keep the old list for ever. Only silence does, and then nobody asks for all the seasons again for 6 hours
  (`borrowed_episodes.tried_at`), except for a finished series that waits to be marked, which has a pace of its own.
- **A series finished while its list is lent has nothing marked** until TMDB's own is there, or a day has passed: marks in
  both numberings would both stay. It is `completed` meanwhile, with nothing left to see, and `late_seasons` marks it.
  Nothing makes it unfinished while it waits, except its owner.
  Joining two titles no longer mixes their lists: the one that stays keeps its own, or takes the other's when it has none.
- **What people did stays.** Watches, grades and events of an episode that went stay in the history, the watch time and the
  exports. They no longer count as seen episodes of the list, so what is left to watch is right, and none can stand
  in for an episode nobody saw. A series that somebody finished isn't unfinished by a renumbering, nor by marking more.
  It is when they take a mark off a listed episode: then the marks that aren't listed don't count (`Cause::Unmarking`).
- **Which old lists are TheTVDB's** is told by the update from the season copies in `tmdb_cache`: a season without an
  English one came from elsewhere. 0.34.0 also stored such a copy when somebody opened a season's page, so a series whose
  seasons were all opened passes for TMDB's and keeps TheTVDB's list, as it did before. It loses nothing by that.
- **Locks:** whoever changes a list holds the title only, and notes its entries to be settled afterwards
  (`unsettled_titles`), because whoever holds a title takes no entries.

A last season that TMDB drops whole isn't noticed when the list was TMDB's own: nobody asks for a season
that the details don't count.

### TV Time special episodes and rewatch counters (decided 2026-12-15)

- A name that is not matched to a title is tried as "show - episode" only
  when there is evidence of a watch: a movie the export reports watched, or
  a show row whose export holds episode watches of that show. An unwatched
  movie stays unmatched.
- Each special is attached in its own savepoint. An already-watched episode
  is found in the database as well as in this run's set, so a re-run does
  not insert it again. A failed attach is a counted error and the run goes on.
- A rewatch count is compared with the rewatches (`is_initial` is not true),
  not with the first watch.
- Nothing maintains `episodes_watched` or the current position from episode
  rows, so the rewatch pass syncs the entries that gained an episode row
  after it writes them.

### TV Time comment ids are scoped to their file; a list's titles resolve before its lock

TV Time numbers each comment file's rows on its own, so `show_comment.csv`,
`episode_comment.csv` and the movie comments can share an id. `tvtime_import.py`
keys each comment id by its file (`_file_scoped_id`, e.g. `show:1`), and a reply's
parent is looked up only within its own file. No test fixture has a reply whose
parent sits in another file, so the choice is unconfirmed: if TV Time ever
numbers ids across files, a cross-file reply is dropped here, not misfiled.

A list row's objects are resolved to titles first (TMDB and TVDB calls, no lock
held), and only then does `lock_list_for_add` take the list's row lock for the
dedupe, the cap check and the inserts. Holding the lock across the network calls
made the user's own add to the same list wait until it timed out.

### Renar-export reconcile locks the row and commits per entry, not once at the end

`users/renar_import_library.py`'s `import_library` fetches each already-tracked
`LibraryEntry` with `with_for_update` and commits right after reconciling
it, instead of batching every row into one transaction committed at the
very end of the file.

**Why:** without the lock, two writers touching the same entry concurrently
— most plausibly a live `PATCH /media/{id}` edit landing while a large
import is still running in the background, since `POST /import` only
blocks a *second import* for the same account (`routers/imports.py`'s
`is_running` check), not an ordinary API edit — would each read the row's
pre-change state and write back their own version; whichever session
committed last silently discarded the other's already-applied change, a
classic lost update. Locking serializes the two: the later writer's
`SELECT ... FOR UPDATE` (or, for a plain `UPDATE`, Postgres's own implicit
row lock) blocks until the earlier one commits, so it always merges on top
of the fresh row instead of a stale snapshot. Committing per row (rather
than once at the end) keeps each lock's hold time to a single entry instead
of the whole file. Mirrors the same pattern `tvtime_import.py`'s
`_upsert_library_entry` already used for exactly this reason.

### A Renar import keeps one first watch per scope

`users/renar_import_watches.py`'s `WatchImport.events` gives each scope (a
film, or one season and episode) at most one first watch (`WatchEvent.is_initial`).
The readers in `catalog/watch_dates.py` take one (`.first()`), so two would
make the date of the first watch depend on row order.

A file row marked `is_first_watch` is added as the first watch only when its
scope has none: neither an existing event of the entry nor an earlier row of
the same file. Otherwise it is added as a rewatch (`is_initial` NULL). An
existing first watch is never demoted or replaced, even when the file's first
watch is earlier: the same rule as a TV Time import's film first watch
(`tvtime_import.py`'s `_stamp_film_watch`), which keeps the entry's own.

**Known consequence:** a rewatch stored from the file can then be dated before
its scope's first watch. The app refuses that for a user's own edit
(`catalog/watch_dates.py`'s `check_rewatch_date`); the import does not check it.
Swapping the two when the file's watch is earlier would keep the order, at the
cost of changing a date the entry already had. Not done yet.

### TheTVDB as a genuine fallback identity, not just a name source

Before this, TheTVDB v4 API (optional, `TVDB_API_KEY`) was only ever used to
fetch a show's name/aliases and retry them as a TMDB *search query* —
every path still dead-ended at TMDB, so a real TMDB outage (or a title TMDB
simply doesn't carry) left the row fully unmatched no matter what TVDB had.
Now, when every TMDB avenue for a show has failed (`_match_show` in
`users/tvtime_import.py`: crosswalk by tvdb_id, TVDB-name retry, plain
title search), TVDB's own extended record and episode list are fetched
directly and used to track the show under `Title.tvdb_id` instead —
poster, overview, status, runtime, and a real episode list, all sourced
from TVDB.

**Why this is safe to add as a second identity dimension:** `tvdb_id` sits
between `tmdb_id` and `title_key` in priority (`catalog/titles.py`'s
`find_title`/`find_or_create_title`) — `uq_title_tvdb` mirrors
`uq_title_tmdb`'s partial-unique-index shape exactly. It's always None for
films (TV Time only supplies a TVDB id for shows), and a Title with a
`tmdb_id` is never touched by the TVDB path at all (`title_claims._lacks`:
a TVDB id is given only to a title with neither identity). TMDB always
wins the moment it resolves — `backfill_title_tmdb_id` upgrades a
TVDB-only Title in place (tmdb_id set, `title`/poster/episodes refreshed
from TMDB, `tvdb_id` just left in place afterward as a harmless crosswalk,
never read again).

**Why TV Time's `tv_show_id` is used as the identity even when the TVDB
fetch itself fails:** it *is* a TheTVDB series id — a stable per-show
identifier TV Time exports on every row, independent of whether this
particular run's TVDB API call happened to succeed. Keying the
`existing_map` lookup on it (rather than only on a successfully-fetched
`tvdb_fallback`) is what lets a later run that resolves straight to TMDB
find the entry an earlier TVDB-fallback run created — see the comment on
`resolved_tvdb_id` in `_process_show`. Without this, only two TVDB-fallback
runs in a row would reconcile with each other; a TVDB-fallback run
followed by a straight-to-TMDB run would not, recreating the exact
duplicate-on-reimport bug this feature exists to avoid.

**Deliberately thin, not a second catalog source:** `tvdb/tvdb_store.py`
fetches only what's needed to stop an entry from being fully blank —
name, poster, overview, status, runtime, and the first page of episodes
(TVDB paginates that endpoint; a show large enough to need page 2 still
gets its early seasons instead of none, and the rest once TMDB resolves).
No genre list, no alternate artwork picker, no persistent cache layer like
`tmdb_store.py`'s `tmdb_cache` table — TVDB here is a stopgap, not a
parallel catalog to maintain.

`social/notifier.py`'s `retry_unmatched_titles` (below) also prefers the
TMDB `/find` crosswalk by `tvdb_id` over a plain name search whenever a
title already has one — more reliable, and it's the identity TV Time gave
us in the first place.

### Unmatched titles retry automatically — no dependency on the user re-importing

`unmatched_title_retry` (`task_runs.py`'s `TaskSpec`, implemented as
`retry_unmatched_titles` in `social/notifier.py`) is a periodic background
task, every 6h by default, that re-attempts a TMDB match for every shared
`Title` still unmatched (`tmdb_id IS NULL`) — regardless of which user's
import created it, and regardless of whether that user ever imports again.

**Why:** the other two mitigations for an unmatched title both depend on
something happening again — `tmdb_get`'s retry/backoff only covers a blip
*within* one import call, and the raw-name-keyed reconciliation (above)
only fires on a *later re-import*. A user who imports once, hits a genuine
TMDB outage for one show, and never imports again would otherwise have that
one entry stuck broken forever, with "Link to catalog" as the only way out
— fine as a manual escape hatch, not acceptable as the *only* path to a fix
for something that isn't the user's fault. Since a `Title` is shared across
every user tracking it (see "Title identity" above), one successful match
here fixes every affected library entry at once, not just the account that
happened to hit the failure.

**Why a periodic sweep and not a retry queue:** the codebase already has a
periodic-task mechanism (`task_runs.py`) used identically by
`tmdb_metadata_resync` and friends — independently enabled/scheduled,
admin-visible run status, no new infrastructure. A dedicated retry queue
(scheduled backoff per failed title, exponential intervals, ...) would
handle a persistently-unmatched title more efficiently, but a title that
never matches is rare enough (most failures are transient) that re-scanning
the full unmatched set every 6h is simple and cheap enough not to justify
that complexity — the same trade the existing periodic tasks already make.

**What it still can't do:** heal a *pre-existing duplicate pair* (an
unmatched entry and an already-correctly-matched entry for the same show,
both already in a user's library) — resolving the same `tmdb_id` a second
time hits `uq_title_tmdb` and is skipped, same as the manual relink's (`_relink_catalog`) 409 path.
See `TODO.md`'s note on this. It also skips a movie that now
resolves as a TV show (or vice versa) rather than rewriting `media_type` in
place — a real media-type correction, left for manual relink.

### TV Time lists import: name fallback, identity reconciliation, and item resolution

`users/tvtime_import.py`'s lists pass reads `lists-prod-lists.csv` and maps
each `type="list"` row into `List`/`ListItem` rows. Several non-obvious choices:

**Name fallback chain.** TV Time's per-row `name` field is frequently blank —
observed on a real GDPR export where only 2 of 6 list rows had `name` populated
despite all 6 having human-chosen names visible elsewhere in the export. The
full `name` for each list is also present in the file's "collection" metadata row
(`s_key="collection"`, `type` blank), but that row's `lists` column is a
Go-`%v`-formatted array of free-text map entries whose value fields can contain
spaces — making safe tokenisation ambiguous without a proper parser for Go's
reflect-value format, which varies between versions. Parsing it would risk
silently misfiling items under the wrong list name (harder to notice than a
generic name). The chosen fallback chain is: (a) row's own `name` if non-blank;
(b) `"Favorite Movies"` / `"Favorite Shows"` for TV Time's two built-in
favorites lists (`s_key` = `"favorite-movies"` / `"favorite-series"`); (c)
`"Imported list (YYYY-MM-DD)"` using the row's `created_at` date otherwise.
This means some imported lists get a generic name instead of their real TV Time
name — a user can trivially rename an imported list by hand afterward, which is
far less risky than a subtly wrong parse that silently puts items in the wrong
bucket.

**List identity / reconciliation on re-import.** `List` has no external-key
column (only `id`, `user_id`, `name`). Adding one would require a new migration
and a BCNF review for a one-time-import case. Instead, lists are reconciled by
`(user_id, name)`: if a list with that exact name already exists for the user, new
items are merged into it; item-level deduplication checks `title_id` membership
before inserting (mirroring `routers/lists.py`'s own `already` check) to respect
the `uq_list_item` constraint without relying on `IntegrityError` for flow
control.

**`objects` column parsing.** The Go `fmt.Sprintf("%v", ...)` array format uses
`[map[k:v k:v] map[...]]` with no quoting or escaping — safe to split on
whitespace and on the first `:` per token because this specific column's values
never contain spaces, colons, or brackets (confirmed on a real export). The
separate "collection" junk row uses the same outer format but its map values
*do* contain spaces (list names and descriptions), which is why that row is
skipped entirely rather than parsed.

**Series item resolution.** Series items in `objects` carry an `id` key that is a
TheTVDB series id — the same numbering space as `tv_show_id` in
`user_tv_show_data.csv`. If that TVDB id was already processed in the show pass
(i.e. the user also tracked/followed it), the existing `LibraryEntry` is looked
up to get its `Title.id`. If the show was only listed (never followed), a fresh
TMDB crosswalk lookup (`_find_tv_by_tvdb`) is attempted, followed by a TVDB
fallback — in both cases only a `Title` row is created, no `LibraryEntry`,
because being in a list is not the same as tracking. `ListItem` only references
`Title`, so no code path accidentally also creates a `LibraryEntry` for a
list-only show.

**Movie item resolution.** Movie items carry only a `uuid`, not a name or TMDB id.
The uuid is cross-referenced against `tracking-prod-records.csv` (already loaded
as `movie_events`) where the same uuid appears on follow/watch rows and carries
`movie_name` + `release_date`. If the uuid has no matching row (the item was in a
list but was never followed or watched), it is skipped and counted in
`list_items_skipped` — we have no title identity at all. Otherwise the name is
normalized and looked up in `items_by_movie` (from the movie pass) first; on a
miss a fresh `_search_movie` call creates a `Title`-only row as above.

### Manual relink for an unmatched title: `PATCH /media/{id}` with `title_id`

An entry can end up with `tmdb_id = None` (no poster, no episode tracking)
when an import's TMDB lookup fails at the time — see `TODO.md`'s
"Transient TMDB failures permanently degrade an entry". `PATCH /media/{id}`
accepts an optional `title_id` to fix this by hand: `_relink_catalog` in
`routers/media.py` moves the entry onto the catalog title the user picked
(one that holds a TMDB id, or a book's Open Library work), locked against
the title cleanup (a title gone meanwhile is a 404), and refreshes that
title's details best-effort. A relinked book that names no edition gets an
edition guess, as a book added by its catalog title does. An entry already
linked to a catalog title answers 422. The frontend surfaces this as a "Link to catalog" search dialog
(`views/title/relink_dialog.py`) on the title page's empty episodes
section.

**Why not just let the import path fix itself eventually:** re-import only
backfills when the row's title text still matches exactly; a title that was
imported in one language and would now resolve in another (or just never
gets re-imported) stays stuck forever with no way to fix it from the UI.

**Duplicate case is deliberately not auto-merged:** if the chosen `tmdb_id`
already belongs to a `Title` the user has a *different* `LibraryEntry` for
(the classic duplicate-on-reimport case), relinking would violate
`uq_user_title`. Rather than silently merging watch history, ratings, and
rewatch counts across two entries, `_relink_catalog` returns 409 ("You
already have this title tracked") and leaves the user to remove the duplicate themselves —
merging those tables correctly (which one's progress wins, whether
`EpisodeWatch` rows dedupe cleanly) is unimplemented and out of scope here.

### Normalized schema, enforced by a guard test

The schema is kept normalized (3NF for everything user- or catalog-shaped):
genres are `genres` rows linked through the `title_genres` association table
(never a comma-joined string), comments reference their `titles` row by
`title_id` FK (never re-stored `media_type`/`tmdb_id`/`title_key` copies),
and per-user usage counters (`login_count`, `last_login_at`,
`request_count`) do not exist as columns — they are derived from
`login_events` / `request_days` / `endpoint_stats` at read time.
Since 2026-12-27 the first two are kept for 400 days, so those counts are of that
time: a year, and what it takes to compare it with the one before.

**Why:** every one of those denormalizations existed once and caused the
classic anomalies — genre stats needed string-splitting, a comment thread
and its title could disagree about identity, and the login counter could
drift from the login event log (it did: one pre-`login_events` login was
unrecoverable at migration time).

**Enforcement:** `tests/test_normalization.py` fails the suite when a
`*_id` column has no FK, a count/total-shaped column is not registered with
a justification, a plural-named string column appears, a column duplicates
one reachable through the table's own FK, or any of the cured
denormalizations returns. Each rule is a mechanical proxy for a specific
textbook normal form — see the module docstring for the mapping — rather
than a house style invented independently of it:

- 1NF (atomic values): no plural-named string columns (`titles.genres` once
  held `"Drama, Crime"`; now `title_genres` links to `genres` rows).
- 2NF/3NF/BCNF (every non-key attribute depends on the whole key, and only
  the key): `test_no_copied_columns_across_foreign_keys` flags any column
  whose name also exists on a table reachable through one of this table's
  own FKs — the schema-level signature of a value copied from (or
  derivable through) another row instead of being an independent fact
  about this one. This is what would have caught `comments.tmdb_id`
  duplicating `titles.tmdb_id` before it was cured.

The registered exceptions are deliberate, not loopholes:
`endpoint_stats.count` / `request_days.count` / `strikes.count` are *bounded
upsert counters* whose normalized form would be an unbounded per-request log
(worse, by design — see Anti-abuse); `library_entries.episodes_watched`
is user-asserted coarse progress that is only *derived* (one write path,
`_sync_progress`) when per-episode rows exist; and `ALLOWED_COPIED_COLUMNS`
covers same-named columns that are genuinely different facts (e.g.
`episode_watches.rating`, a per-episode rating, vs. `media_items.rating`,
the show's overall rating) or a deliberate, documented redundancy (e.g.
`notifications.user_id` duplicating `media_items.user_id`, needed because
`media_item_id` is nullable so the recipient can't always be derived
through it). Widening any allowlist is a design decision and belongs in
this file.

Two entries were added with the review reactions and season grades:
`review_likes.user_id` vs. `reviews.user_id` (who reacted vs. who wrote the
review: different people, the same split `comment_likes` already has) and
`season_ratings.rating` vs. `media_items.rating` (a grade for one season
vs. the grade for the whole show).

Two more `titles` columns are registered here, both deliberate:
`titles.title_key` is a second identity, the normalized title that
`uq_title_key` enforces for rows with no TMDB id (manual or unmatched
titles), cut to the column's 300 characters (`title_key_of`, since
casefolding can lengthen a title); it is null for every matched title, so it is an alternate key, not
a copy of `title`. `titles.year` is a partial dependency on
`titles.release_date`: `tmdb/tmdb_store.py` fills it from the TMDB date, but
manual entries and imports (`catalog/titles.py`, `users/renar_import_library.py`)
set it on their own when no full date is known, so it is an independent fact
that happens to equal the date's year for matched titles. It stays stored
rather than derived at read time for that reason.

Facts cached from an *external* system (TMDB's `next_episode_air_date`,
`release_date`, etc. on `titles` — see [`/upcoming` reads pre-synced Title
columns](#upcoming-reads-pre-synced-title-columns-never-fetches-tmdb-live))
are not a normalization concern at all: they depend on the whole of
`titles.id` and nothing but `titles.id`, which is exactly what 3NF
requires. Staleness of an external cache and redundant storage of *our
own* data are different properties — the guard test only polices the
latter.

### Per-rewatch ratings: `WatchEvent.rating` as the source of truth

`WatchEvent.rating` (migration `a8f3c2e1d9b5`) is the authoritative per-watch-through rating — one row per watch, so "first watch: 70, rewatch: 90" is two rows with two ratings rather than one overwritten value. `LibraryEntry.rating` and `EpisodeWatch.rating` remain as denormalized **latest-rating caches** that the pre-existing `trg_media_items_rating`/`trg_episode_watches_rating` triggers read to maintain the community-aggregate running totals in `titles.rating_sum`/`rating_count` and `episode_rating_aggregates`.

**Why application code, not a trigger, keeps the cache in sync:** the triggers are delta-based — they compute `NEW.rating - OLD.rating` and apply that delta atomically. That model assumes one row per (user, title/episode): writing to `EpisodeWatch.rating` is one delta, the trigger applies it, done. A history table (`WatchEvent`) produces a *different* logical event — "latest value changed" — that doesn't fit a delta trigger without rewriting the trigger to do a subquery, which would turn every WatchEvent insert into an additional lookup. `_write_rating()` in `routers/media.py` is the single application-layer write path that determines which WatchEvent is "latest" and mirrors its rating onto the cache column exactly as the old code wrote the rating directly; from the trigger's perspective, nothing changed.

**`WatchEvent.is_initial`:** set to `True` for the first-watch event created by `set_episode`/`create_media`/`update_media`; `NULL` for rewatch events (including all pre-migration rows — treated as rewatches for backward compat). The rewatch_count display excludes events where `is_initial IS TRUE` so adding a first-watch WatchEvent doesn't inflate the count the user sees.

**Backfill (migration `a8f3c2e1d9b5`):** for every rated `media_items`/`episode_watches` row that had no prior WatchEvent, one initial-watch WatchEvent is inserted so the rating isn't orphaned from history. Items that already had rewatch WatchEvents (had been rewatched before the migration) are left as-is; their WatchEvent rows now have `rating = NULL` (unavailable) since ratings were never tracked per-event before this migration.

### `users.total_watch_minutes`: a stored aggregate, maintained by a database trigger, not application code

The watch-time leaderboard (`/stats/ranking`) needs every user's total
watch minutes to compute rank. Deriving that at read time means scanning
every user's library on every ranking request; caching it (in memory, on
a timer) means either a background job that runs whether or not anyone's
using the app, or an unlucky request eating a live recompute when the
cache expires. Both were tried and rejected in favor of storing the
total on `users.total_watch_minutes` (migration `a7c2e9f4b816`), so a
read is just an indexed `COUNT`. The index on that column is a **two-column
composite** `(total_watch_minutes, created_at)` — the second column serves
as the tiebreaker for the ranking query (`total_watch_minutes > :own OR
(total_watch_minutes = :own AND created_at < :own_ts)`), resolving ties
with a stable secondary key via a single index scan. (Since 2026-12-27 it is
`ix_users_ranking`, of the same two columns but only of the accounts that count,
confirmed and not banned: see "Ranking at large scale".) `models.py` declares
this explicitly in `User.__table_args__` so `alembic check` stays clean and
autogenerate cannot silently drop the second column.

**Why this doesn't repeat the `login_count` mistake:** the whole reason
per-user counters are normally derived at read time (see above) is that
a *previous* stored counter drifted from the truth because application
code was responsible for keeping it in sync and a code path didn't.
`total_watch_minutes` carries the identical drift risk if it's
maintained the same way — so it isn't. A Postgres trigger on
`media_items` (fires on insert/delete, and on update only when
`status`/`episodes_watched`/`user_id`/`title_id` actually changed) and on
`titles` (fires when `runtime_minutes`/`total_episodes` changes, fanning out to
every user with that title in their library) recomputes the affected
user's total atomically, in the same transaction as the write. There is
no "remember to call the recompute function" step for a future write
path to omit — the column can't drift from `media_items`/`titles`
because nothing can change those tables without the trigger running.
(Since 2026-12-27 a change of a title is not fanned out to anyone in that same
transaction, and one mistake can happen and is put right: see "A change of a
title is shared out in steps".)

`title_id` was missing from that list until migration `c4f1a8d2e6b3`: the
manual "Link to catalog" and a title merge repoint an entry at another
title and change nothing else, so its minutes kept the old title's runtime
and its ratings stayed counted under the old title (below). That migration
also rebuilt every total once from the rows.

**Trade-off accepted:** the aggregation logic now exists in two forms —
the SQL inside the trigger functions, and `_total_watch_minutes_by_user`
in `routers/stats.py` (kept only as an independent check the tests use to
verify the trigger got it right, not called from request-time code).
Adding a second ranking metric means writing its own trigger, not just a
Python callable — more upfront cost than the derive-at-read-time default,
justified here by how often `/stats` and `/stats/ranking` are hit.

### A change of a title is shared out in steps (decided 2026-12-27)

A catalogue that corrects the length of an episode changes the minutes of everyone who watched it, and a show that ends
finishes the entries of everyone who saw it all. With 200,000 people that was one transaction of 14 to 100 seconds, which held
all of their accounts: nobody of them could mark anything meanwhile.

- **Nobody has it in the transaction of the change, however few they are.** Whoever refreshes a title holds the title, and
  whoever grades it holds their entry and account and waits for the title: when the first also wanted the accounts, the two
  blocked each other and the database ended one of them, often the person's.
- **What each is owed is written down** (`owed_watch_minutes`) in the transaction of the change, and
  `keep_shared_out` adds it to the accounts within some 5 seconds, 250 at a time. The total and what is owed are always right together, so
  nothing is lost when the server stops, and nothing is counted twice: a line is deleted in the transaction that adds it.
  Until then a total is some seconds old. The profile and the ranking show it so; `/stats` counts from the library and is
  right at once.
- **`owed_watch_minutes` has no foreign key to the account**: a check of 200,000 accounts would hold each of them, which is what
  this is for. What a deleted account was owed is dropped when its turn comes.
- **The entries of a show that ends** are looked at a thousand at a time too, by number; `unsettled_titles` says up to which.
  Each is written only if it is still as it was read, so what someone chooses meanwhile stands.
- **The notices of a new episode** go out in transactions of a thousand entries, and a second scan finds what the first told.
  `told_episodes` remembers it for 30 days: the notice itself doesn't, because its owner may delete it, and was then told
  again at each check.
- **A mark made at the very moment a length changes** counts with the old length, and the change doesn't see the mark. Neither
  can hold the title for the other: a mark that shared the title and then graded it would block another that did the same.
  So the change notes the title and the oldest transaction under way (`new_lengths`), and once all of those are done the
  accounts whose entry was written since are counted anew from their library (`find_racers`, `recount_next`). An entry that was
  deleted or moved to another title at that moment isn't found so, and waits for the count of every total below.
- **Every total is counted anew once a day at most**, ten accounts every 5 seconds, less what is still owed. One that was wrong
  is corrected and a warning in the log names the account by number. It should never happen; until 2026-12-27 nothing would
  have told. With very many accounts a round takes longer than a day.
- **Each part of these chores fails by itself**: a title that can't be settled is logged and keeps no other waiting, and so is an
  account that can't be counted. When the database doesn't answer at all, the round waits at that account.
- **Measured** with a title of 200,000 people: a new length of the show took 101 s and takes 2.5 s, of a season's episodes 44 s and
  1.9 s, the number of episodes 14 s and 1 s. What remains is writing down who is owed.

### Bulk work gives way to requests (decided 2026-12-27)

Joining two titles, deleting an account, telling of an episode, settling a show and handing out minutes hold hundreds or
thousands of rows, some in another order than a request can. PostgreSQL ends one of two transactions that block each other after a second,
and it was as likely the person's. Now bulk work waits 400 ms for a lock at most (`Database::begin_giving_way`), so it is always
the one that stops, before the database looks. It is tried again up to four times (`renar_api_shared::patiently`), and what is left
is done by the next turn of its task.

- **Joining a title that many have** goes 250 entries at a time (`Database::join_step`). Between steps an owner has
  the entry on one of the two titles, both of which are whole. A page that finds two such titles answers at once, and they
  are joined after the answer; so are two that few have when somebody is at one of them.
- **Deleting many rows writes each total once** (`0011_statements_not_rows`): one update of the account, one of each title. Row
  by row, deleting an account with 200,000 watched episodes wrote its total 200,000 times.
- **Measured** (`tests/it/large.rs`, on a busy computer): a title with 50,000 people of ten graded episodes each goes over in 200
  steps, of half a second when it is new to them and an eighth when they have both titles. An account with 20,000 entries and
  200,000 graded episodes is deleted in 13 s.
- The order everybody else follows is in [rust-server.md](rust-server.md#the-order-of-locks).

### The most popular titles are read from the count that is kept (decided 2026-12-28)

While TMDB is away, Explore shows the titles most people here have. That counted every entry of every account at each
request, just when many ask at once. Now it reads `title_trackers`, which has the count of each title, in the order of an index
(`ix_title_trackers_trackers`). Each entry that is added or deleted writes that index too, which is little beside the rest.

### Followers are counted in a row of their own (decided 2026-12-27)

A profile and every list of people showed two counts that read each follower to leave out the suspended. `follow_counts` has both
numbers, kept by triggers on `follows` and on `users.banned`. A follow depends on whether either is suspended, and a suspension on who
follows whom, so those who change follows share a lock and a suspension takes it alone; suspensions are rare. An account that was never followed and
follows nobody has no row.

### What the panel counts of large tables is estimated (decided 2026-12-27)

`endpoint_totals` has the calls and callers of each route, kept by triggers, so the page about use never adds up
`endpoint_stats`. Accounts, entries, watches, comments and sign-ins are counted from a part of the table once it has more than about 50,000
rows (`TABLESAMPLE SYSTEM`), and the page says "about". Below that the counts are exact, as before.

The list of comments estimates their number too, and reads the reported ones and then the newest of the others by an index
(`ix_comments_created_at`), as many as it shows. It counted and sorted every comment there is. Those of one account are
counted exactly.

### `site_settings`: a singleton row for runtime-tunable settings

All twelve anti-abuse tunables and the two registration flags (`registration_open`,
`invite_only`) live in a `site_settings` singleton row (`id` always `1`,
`CHECK`-constrained, same pattern as `app_counters`) so the admin panel can change
them without a server restart or an `.env` edit.

`src/renar_backend/site_settings.py` exposes three callables:

- `get_site_settings(db)` — reads or creates the row; on first call it seeds
  it from the corresponding `config.py` / `.env` defaults so existing deployments
  keep their tuned values (upsert-on-read bootstrap, never an explicit `INSERT`
  at startup).
- `current()` — 5-second TTL in-process cache used by `AbuseGuardMiddleware`
  (which runs on every request) to avoid a DB hit per request.  The admin POST
  handler calls `invalidate()` after committing so the new values take effect
  within the TTL, not just after it expires.
- Defensive fallback: if the `site_settings` table doesn't exist yet (migration
  not run, fresh checkout) `current()` falls back to the config defaults and
  retries on the next call — the same pattern `security.py` uses for
  `_load_permabans`.

**Why a singleton, not individual settings rows:** the whole table is read as one
object on every call — an `id → value` key/value store would still do one read
(WHERE id IN (...)), but a typed ORM model gets IDE support, migration-tracked
schema, and column-level constraints for free.  The `id = 1` check constraint
prevents accidental second rows from misuse of the upsert path.

### Invite-only registration

When `site_settings.invite_only` is `true`, `POST /auth/register` requires a
valid `invite_code`.  Validity: not revoked, `uses < max_uses` (or `max_uses IS
NULL` for unlimited), and `expires_at` is `NULL` or in the future.

The `FOR UPDATE` lock on the `invite_codes` row before reading `uses` serializes
concurrent registrations with the same code — without it two simultaneous signups
could both read `uses = 0`, both pass `< max_uses = 1`, and both succeed,
producing two users from a single-use invite.  The use increment and the new user
row commit in the same transaction, so a crash can never consume a slot without
creating the user.

`max_uses IS NULL` means unlimited uses (a "join us" link).  The original
migration (`b9c3e1f84a2d`) created `max_uses` as `NOT NULL`; a follow-up
(`ae65f1be8d32`) immediately made it nullable.  The model has **no Python-side
default** for `max_uses` — a `default=1` would silently override an explicit
`None` at flush time, so every caller passes the value explicitly.

**A code can be both expired and exhausted; `last_used_at` decides which
label — and which restore action — the admin panel shows.** `expires_at`
and `uses >= max_uses` are checked independently
(`routers/admin/invites.py::_invite_state`), and when both are true the row
shows both pills rather than one hiding the other. But a single-pill
"which one" (used for the status filter/count, and for deciding whether
"Reset uses" or the combined "Restore" expiry-picker applies) needs an
order: `InviteCode.last_used_at` (set on every redemption,
`routers/auth.py::register`) against `expires_at` tells whether the code
was exhausted before or after it expired, falling back to "expired" when a
pre-migration exhausted code has no `last_used_at` to compare. Restoring a
time-expired code always resets `uses` to 0 too — a code that expired by
time may also have been at or near its use cap, so restoring only the date
would leave it falling straight back into "exhausted".

### Watch time counts each episode's own runtime, through corrections on the base total

`users.total_watch_minutes` (item 63) is still maintained by triggers. The base counts every watched episode at its
show's runtime, as before. For each watched episode whose own runtime is known, a correction adds the difference
(own runtime minus the show's effective runtime, else 40). The corrections come from the same SQL functions as the base,
so the column, `/stats`, the profile totals and `_total_watch_minutes_by_user` agree. The triggers keep corrections
current on watch, episode, title and entry changes, each as one set-based delta. A full recompute runs once when the
migration ships.

**Why:** correcting one row at a time keeps each trigger O(changed rows) and leaves the base triggers untouched.
The watch triggers are statement-level over transition tables, and `_watch_correction` is a plain SQL function the
planner inlines, so a 500-episode bulk mark stays within 20% of its time without the corrections
(`tests/test_watch_corrections_timing.py` times the real route, interleaved runs, best of each side).

### `app_counters.total_users`: the same pattern, for a different reason

`/stats/ranking`'s percentile needs `total_users` (the denominator)
alongside each user's rank. The obvious implementation —
`SELECT COUNT(*) FROM users` on every ranking request — has a property
that's easy to miss: `COUNT(*)` has no O(1) shortcut in Postgres, index
or not. MVCC means visibility must be checked per row, so counting the
whole table gets slower in direct proportion to how many users exist,
forever, on every single ranking read. This doesn't show up at small
scale (a seq scan over a few dozen rows is instant) — it's the kind of
cost that's invisible until the table is large, then becomes the
dominant cost of the endpoint.

`app_counters` is a singleton row (`id` is `CHECK`-constrained to always
be `1`) holding `total_users`, kept current by a trigger on `users`
(`AFTER INSERT OR DELETE`, incrementing/decrementing by exactly 1 — see
migration `a7c2e9f4b816`), same reasoning as `total_watch_minutes` above:
maintained atomically by the database, not by application code that
could forget to call an increment somewhere. Reading it is a single
primary-key lookup, `O(1)` regardless of how many users exist.

**Why a singleton row isn't a hot-lock problem:** every registration and
every account deletion serializes on updating that one row — a real
contention point if it happened at the same rate as, say,
`total_watch_minutes` updates (which fire on every watch action, from
every user, constantly). Account creation/deletion is orders of
magnitude rarer than that, by nature — nobody registers or deletes
their account repeatedly per second the way they mark episodes watched.
The same singleton-row pattern would be the wrong call for a
counter that changes as often as user activity does; that's exactly why
`total_watch_minutes` is a per-row counter (one row per user, no shared
lock across users) rather than a single site-wide total.

**Table creation ordering:** `app_counters` has no foreign key to `users`
(it's not a per-user fact), so SQLAlchemy's dependency-based table
creation order has nothing to anchor it to. `models.py` declares this
explicitly with `AppCounters.__table__.add_is_dependent_on(User.__table__)`
— the tool SQLAlchemy provides specifically for "must be created after,
but there's no real foreign key" — rather than relying on incidental
ordering that isn't actually guaranteed.

### `titles.rating_sum`/`rating_count` and `episode_rating_aggregates`: the same trigger pattern, for community ratings

`/media/ratings`, `/media/ratings/batch` and `/media/episode-ratings` (the
Renar community-average badges shown next to TMDB's own score) used to
recompute their average live, on every call — `title_ratings` was the
worst of the three: it pulled every individual `media_items.rating` value
for the title over the wire into Python and averaged it there, not even
`func.avg()` in SQL. That's invisible at small scale, but the cost scales
with exactly the number that grows fastest for a popular title — how many
people rated it — and it was paid again on every single read, not once.

Same fix, same reasoning as `users.total_watch_minutes` above: a running
total maintained incrementally by a database trigger (migration
`6eae4e5ba1c0`), so a read is an O(1) indexed point lookup regardless of
how many ratings feed it, and the total can't drift because nothing can
change `media_items.rating`/`episode_watches.rating` without the trigger
running in the same transaction. An entry repointed at another title takes
its own rating and its episode ratings along (migration `c4f1a8d2e6b3`).

**Two aggregate homes, not one:** `titles.rating_sum`/`rating_count` sit
directly on `Title` (a title's row always exists before any
`media_items.rating` can reference it, so a plain `UPDATE ... WHERE
id = title_id` always has a row to hit). Episode ratings instead get
their own table, `episode_rating_aggregates`, keyed by `(title_id, season,
episode)` — `episode_watches` only carries `media_item_id`, not a direct
link to a title or to the `episodes` catalog table, and a rating can
arrive before that episode's TMDB catalog row has ever been synced. The
trigger resolves `title_id` via one lookup into `media_items` and
`INSERT ... ON CONFLICT DO UPDATE`s the aggregate row into existence on
that episode's first-ever rating, rather than requiring one to already be
there.

**Same column names, different facts, both registered:**
`episode_rating_aggregates.rating_sum`/`rating_count` share their names
with `titles.rating_sum`/`rating_count` purely by convention (both are
"a rating total for the thing this row is about") — same shape as
`episode_watches.rating` vs. `media_items.rating` already is, and
registered in `tests/test_normalization.py`'s `ALLOWED_COPIED_COLUMNS`/
`ALLOWED_AGGREGATES` the same way.

**Backfilled, not left at zero:** the migration populates both from
existing `media_items`/`episode_watches` data with a one-time `GROUP BY`
aggregate before creating the triggers, so titles/episodes already rated
before this migration start with a correct total instead of silently
reading as unrated until their next rating change.

### Ranking at large scale: what's built, what's deferred, and why

**Since 2026-12-27 the rank is counted in `ix_users_ranking` alone**: the index holds only the accounts that count, and the
statement says `total_watch_minutes >= mine` first, so the scan starts there. The two conditions joined by OR made PostgreSQL
read every account: 1.3 to 2.9 s with a million of them, now 47 to 140 ms. It is still linear in how many are ahead. Keeping a
count for each range of minutes would make it constant, at the price of a write to a shared row for every mark; it isn't
worth that until the ranking is seen to be slow.

The trigger-maintained columns above make `/stats/ranking` O(1) for the
value itself and O(k) (k = users ahead of the viewer, via an index-only
scan) for rank — a deliberate stopping point, not the ceiling of what's
possible. Three further concerns were identified and intentionally left
as documented plans rather than built speculatively, because each
requires either infrastructure this repo doesn't provision or real
production numbers this app doesn't have yet. Building any of them now
would mean guessing at a shape (partition scheme, replica topology,
bucket granularity) against data that doesn't exist.

**Write throughput / WAL.** Each trigger firing is O(1), but at very
high concurrent write volume the bottleneck stops being any individual
query and becomes Postgres's write-ahead log — every transaction, however
small, appends to one serial log, so throughput eventually becomes
WAL-bound regardless of how cheap each write's own logic is. Two levers,
both Postgres/deployment configuration rather than application code (no
`postgresql.conf`, connection-pool config, or other infra file exists in
this repo to hold them):
- `synchronous_commit = local` or `off` trades a few ms of
  worst-case durability (data since the last flush, lost only on a hard
  crash) for meaningfully higher write throughput — a reasonable trade
  for "marked an episode watched," not for anything that must never be
  lost.
- Connection pooling (PgBouncer) — standard, far smaller a lift than
  anything below, and worth having independent of ranking specifically.

**Table size (`media_items`/`titles`).** At hundreds of millions to
billions of rows, B-tree lookups still scale logarithmically (not a
correctness concern), but *maintenance* — VACUUM duration, index
bloat — stops being tractable on one undivided table. Plan: hash-partition
`media_items` by `user_id` once that's an observed problem (`pg_stat_user_tables`
showing VACUUM taking too long, or index bloat trending up), not
preemptively — nearly every query already filters `WHERE user_id = X`,
so partition pruning would apply almost for free once partitioned. Doing
this on a table with a few dozen rows would mean picking a partition
count/scheme with no real data to size it against.

**Single point of failure.** One Postgres primary serving all reads and
writes is a ceiling regardless of query-level optimization. Plan:
streaming replication, with staleness-tolerant read traffic (`/stats/ranking`,
`/stats` overview — a leaderboard doesn't need read-your-writes
consistency) routed to a replica while writes stay on the primary.
Requires provisioning a second database instance, which is an operations
decision, not a code change available inside this repo.

**What would actually trigger building any of this:** production
numbers, not a guessed row-count threshold. `EndpointStat` (existing
usage-tracking table, see `UsageTrackingMiddleware`) currently records
request *counts* per route, not latency — there is no signal today that
would show `/stats/ranking` getting slow before users start noticing it.
Adding latency tracking (even just a p95/p99 sample per route) would be
the first real step toward knowing *when* any of the above is actually
needed, rather than guessing.

### Every FK queried on its own carries an index

Beyond the composite unique constraints, each foreign-key column that is
filtered on by itself has a plain btree index — including the "reverse
reference" scans: `users.avatar_id`, `users.background_id`,
`media_items.custom_poster_image_id`, `media_items.custom_backdrop_image_id`,
`episode_custom_stills.still_image_id`, and `external_images.image_id`
(all six counted by `gc_image()` on every image-attach or image-clear),
`notifications.media_item_id` (scanned by the ORM cascade whenever a
library entry is deleted) and `title_genres.genre_id` (the composite PK
only serves title-first lookups).

**Why:** Postgres does not index FK columns automatically, so every
un-indexed FK turns the referencing-side lookup into a sequential scan —
invisible at dev-data sizes, a per-write tax at real ones. The rule keeps
the decision mechanical: a new FK either gets an index or a written reason
why no query ever filters on it alone.

### Comment replies: adjacency list, whole-subtree cascade delete

Replies are ordinary `comments` rows with a self-referential `parent_id`
(arbitrary nesting depth). `GET /comments` returns only top-level rows
with replies nested under `replies` (loaded via the ORM relationship,
which walks `parent_id` alone — never the scope columns), chronologically.
Deleting a comment (owner or admin) deletes its entire reply subtree. A
moderator's deletion records a decision for each removed reply and sends its
author a statement of reasons (reason `parent_removed`) and its reporters the
outcome, in the same transaction. An account's deletion is different: see
[below](#deleting-an-account-keeps-other-peoples-replies).

**Why:** an adjacency list is the simplest tree encoding that supports
"reply to a reply, and so on" without a depth cap, and thread sizes here
(≤100 top-level rows per target) don't justify materialized paths.
Cascade delete over orphaned "deleted" placeholders keeps the model free
of tombstone state; a reply without its context is worthless anyway.

### One paging shape: `limit` and `offset` everywhere

Decided by the owner on 2026-12-23. Every list endpoint that can grow pages through `routers/_paging.py`: `limit` 1 to
500 (60 when omitted), `offset`, the size in `X-Page-Size`, and an order that ends in a unique column. `GET /media`
keeps its smaller cap per plan and answers the capped page instead of refusing. `GET /upcoming`, which used to answer
the whole library, sorts and cuts in SQL now. Left as they are: `GET /media/keys` (the "already in my library" marks
need every key), `GET /upcoming/history` (its `before` cursor keeps whole days together), `GET /diary` (numbered
pages with a total) and an entry's own histories (the same two parameters, 200 by default).

**Why:** half the lists had a fixed page size only the server knew, so the app kept its own copy of each number and
a change on one side silently cut lists short. After 1.0 the shape can't change without breaking released apps. With
fixed pages for all, the other option, a screen that fits more or fewer rows still couldn't say so.

### Adding a title asks the catalogs first, then writes once

`POST /media` does its catalog calls (the title's details, a completed show's episodes, a book's edition) before it
writes the entry, then writes the entry, its edition, its first watch and its rating in one transaction. The shared
title and its episodes are committed on the way: they belong to everyone and are right whether or not the add works.

**Why:** the entry used to be committed first, because a network call must not hold a transaction open. A failure in
a later step then left an entry without its first watch and rating, and the retry got a 409, so the rating it carried
was lost. Fetching first keeps both: no network call inside the write, and all or nothing.

### Deleting an account keeps other people's replies

Decided by the owner on 2026-12-23. When an account is deleted, each of its comments with somebody else's reply
beneath it, at any depth, stays as a placeholder: `user_id` NULL, `text` empty (`ck_comments_placeholder_empty`), its
likes and reports gone. Every other comment of the account is deleted. The app shows a placeholder as "Deleted
comment"; nobody can like, report, answer or delete it, and the admin page doesn't list it. It goes with the last
reply beneath it, whoever deletes that one, and so do the placeholders above it (`social/comment_placeholders.py`).

**Why:** the cascade above was written for one comment, removed by its author or a moderator. An account taking whole
threads with it erased other people's writing without telling them. Deleting and telling them by e-mail was the
alternative; keeping the text needs no e-mail and loses nobody's words. There is no `deleted` column: a comment
without an author is the same fact, and a second column for it would break BCNF.

### Only root comments store title_id/season/episode; replies derive it

`title_id`/`season`/`episode` used to be copied onto every reply so a
thread's rows could all be found by scope alone. That was a transitive
dependency through `parent_id`: a reply's scope is a fact about its thread
root, not independent data about the reply row itself, so a copy on every
row violated BCNF (every non-key attribute must depend on the whole key,
and nothing but the key — see [Normalized schema, enforced by a guard
test](#normalized-schema-enforced-by-a-guard-test)). Only root comments
(`parent_id IS NULL`) carry these columns now (`title_id` is nullable);
`comment_threads.resolve_root_scope()` derives them for a reply with a
recursive `parent_id` walk (a Postgres recursive CTE), used by the reply
"same thread" validation in `POST /comments` and the admin comment table's
target column.

**Why:** the copy only ever existed to let a scope-based query return
replies directly, but nothing does that — `GET /comments` queries roots
by scope and lets the ORM `replies` relationship walk `parent_id` for the
rest, so the copy was pure redundancy, not a real requirement. The
trade-off is an extra recursive query in the two places that need a
reply's scope explicitly (previously an O(1) column read); both are
low-traffic paths (one validation per comment created, one render per
admin page view), not the hot `GET /comments` read path.

### Comment and review reactions share one helper (`social/reactions.py`)

`comment_likes` and `review_likes` have the same shape: one row per
(target, user) with `value` 1 (like) or -1 (dislike), a unique constraint
on the pair and a CHECK on the value (`comment_likes` got its CHECK in
migration `c4f1a8d2e6b3`). `set_reaction`, `clear_reaction` and
`reaction_counts` in `social/reactions.py` do the work for both; the
routers only name the model and the target column.

**Why one row with a value, not two tables:** a like and a dislike by the
same user on the same target exclude each other. One row makes that a
property of the schema; switching is an update of `value`.

**Why a shared helper:** the review endpoints would otherwise be a copy of
the comment ones, and the two would drift (the race on a double tap, which
`set_reaction` resolves by catching the unique violation, is easy to fix in
one place and forget in the other).

Reviews can't be shared by link yet, only as an image card built by the
app, so the backend has no share endpoint for them.

### `GET /comments?sort=asc|desc` orders root comments only

`sort` picks the order of the thread roots by `created_at`, newest first
by default (what the endpoint always did), with `id` as a tie-break so two
comments in the same microsecond page the same way every time. Replies
keep their oldest-first order under their parent in both modes.

**Why replies don't flip:** a reply answers what is above it; reversing
them would put answers before the questions.

### Comment reports: one row per (comment, reporter), resolved by deletion

`POST /comments/{id}/report` upserts nothing and stores no state machine:
one `comment_reports` row per reporter (repeat reports are no-ops), own
comments cannot be reported, and the admin comment manager shows a per-
comment report count. `DELETE /comments/{id}/report` lets the reporter
retract their own report (a no-op if none exists, mirroring unlike).
Admin-side, a report is resolved by deleting the comment (which cascades
its reports) or by "Dismiss reports" (see "Every moderation action records a
decision and e-mails the reasons"). The Comment Manager lists reported
comments first, with the reasons given: it shows 500 at a time, and by date
alone a report on an older comment would never be seen.

**Why:** the report is a moderation *signal*, not a ticket; at this scale a
count next to the comment in the existing admin table is the whole
workflow, and the unique constraint keeps one user from inflating it.

### Review and profile reports: the comment-report shape, reused

`POST`/`DELETE /media/reviews/{id}/report` and `/users/{id}/report` work
like the comment ones: one `review_reports` / `user_reports` row per
(target, reporter), an optional `reason` (500 characters), repeat reports
are no-ops, and `ReviewOut` / `PublicUserOut` carry `reported_by_me`. All
three go through `social/reports.py` (`add_report` / `remove_report`), which
logs ids only, never the reason text. Reporting your own review or profile
is a 400. The admin panel lists them on "Reported reviews" (count, latest
reasons, Delete, Dismiss) and "Reported users" (count, latest reasons,
Dismiss, a link to the user's admin page, where ban and edit already are).

Reports go to the moderators only: nothing is hidden or removed
automatically after N reports.

**Why:** Google Play's user-generated content policy expects users to be
able to report content and users from inside the app. Auto-hiding was left
out because in a small user base it is easy to abuse: a handful of accounts
could silence anyone. A separate table per target kind (instead of one
polymorphic `reports` table) keeps real foreign keys, the same choice as
`comment_likes` / `review_likes`.

### Blocking is symmetric and looks like a missing user

`POST`/`DELETE /users/{id}/block` and `GET /users/blocked` (`routers/blocks.py`).
`user_blocks` stores one row per (blocker, blocked): the direction is kept
because only the blocker may undo it, but the *effect* is symmetric. When A
blocks B, neither sees the other's comments (the reply subtree under a
hidden comment goes with it), reviews, profile or library; neither can
follow or reply to the other; and any follow between them is deleted in the
same transaction (unblocking doesn't restore it). Every router asks one
helper, `social/blocks.py`'s `blocked_pair_ids`, so the rule lives in one
place. Reaction totals still count everyone (anonymous aggregates), and
admin pages aren't filtered.

To the other side a block is indistinguishable from an account that doesn't
exist: `GET /users/{id}`, its `/media`, `/followers`, `/following`,
`POST .../follow`, `POST .../report`, a reply to their comment and a like or
dislike on their comment or review all answer the same 404 an unknown id
gets. Taking a like or dislike back stays possible.

**Why:** a one-way hide still lets the blocked person keep reading and
replying to the person who blocked them, which is the thing a block is
for. The 404 means a block can't be detected by probing, so blocking
someone doesn't hand them a signal to retaliate. Someone who was blocked
can still block back (the block endpoint checks plain existence), since
they have the same right to a list they control. Google Play's content
rating asks whether the app can block users, and Apple's guideline 1.2
requires it for user-generated content.

The data export lists the account's own blocks (`social.json`,
`blocked_users`), and importing a Renar export re-applies them before it
restores follows, so a follow across a block is skipped. Without that, an
export and re-import would quietly put blocked people back in view.

The report tables name the reporter column `reporter_id`
(`review_reports`, `user_reports`), not `user_id`: next to
`reviews.user_id` (the author) the generic name reads as a copy, which is
what the normalization guard flags.

`routers/blocks.py` is included in `main.py` before `routers/social.py`:
`GET /users/blocked` must match ahead of `GET /users/{user_id}`, or
"blocked" is parsed as a user id (422).

### `email_confirmed` is authoritative; `email_confirmation_bypassed` is a footnote

Three ways an account ends up with `email_confirmed = True`: a real OTP
round trip (`_confirm_email_code`), registering while
`SiteSettings.email_confirmation_enabled` is off, or an admin flipping that
toggle off while the account was still unconfirmed (bulk-confirms
everyone pending at that moment). The first is a proof of ownership; the
other two are policy decisions that happen to produce the same boolean.

Rather than track that distinction with a second gate (the earlier
`email_confirmation_grandfathered` design — exempt from the login block and
cleanup, but still not `email_confirmed`, so still excluded from ranking),
`email_confirmed` stays a single source of truth: every downstream
consumer (`_compute_ranking`, the login grace-period block, the cleanup
job) only ever checks that one column. `email_confirmation_bypassed`
records *how* it got set to `True`, but nothing re-gates on it — it is read
in exactly two places: the admin user list's tooltip (so an admin can tell
"confirmed for real" from "confirmed because the requirement didn't
apply"), and `_resend_confirmation`/`_confirm_email_code`'s guard, which
normally refuses to re-confirm an already-confirmed account but lets a
bypassed one through — so `profile_view`'s "Verify email" tile can offer a
bypassed account the chance to complete a real round trip later, purely
voluntarily. Completing it clears the flag; nothing about the account's
capabilities changes either way.

**Why:** a second gate means every ranking/login/cleanup check has to
remember to OR it in, and a bug there silently re-admits unverified
accounts. A single authoritative boolean plus an informational footnote
can't drift out of sync with itself.

### A pending e-mail change never clears `email_confirmed`

`PATCH /auth/profile` with a new address on a confirmed account stores it in
`pending_email` and mails a code there (`change_confirm`); `email` itself
moves only once that is confirmed ([who may ask for it](#another-address-takes-the-password-and-one-code-decided-2026-12-29)).
The stored `email_confirmed` stays `True`
throughout. Sending the current address alone cancels a pending change and
voids its codes (with other fields it doesn't: released apps' "Save changes"
sends the untouched address too); so does the new address being taken by someone else before
the last step (409).

`UserOut` reports `email_confirmed: false` while `pending_email` is set. That
is for the app only: released builds show the "enter the code" prompt from
that flag.

**Why:** clearing the column made the login block and the unconfirmed-account
cleanup treat an established account as a fresh, never-confirmed one: start a
change, forget it, and the account was deleted. Exempting accounts that have
a `pending_email` would have opened the opposite hole: a throwaway account
could set one to escape the cleanup forever.

### Confirmation codes: one send budget, guesses counted under a row lock

Every way to have a code mailed on request (resend, fixing an unconfirmed
address, starting a change) draws on one budget per user id
(`claim_send_slot`), and a guess is checked while its code row is locked
(`claim_code`).

**Why:** each send is an e-mail to an address the caller picked plus a fresh
set of guesses, so a budget per endpoint (or per username, which a rename
resets) is no budget. Without the lock, parallel guesses all read the same
attempt count.

### Confirmation codes are never logged

With `BREVO_API_KEY` unset nothing is mailed, and the code is not written to
the log at any level: whoever can read the log could confirm the account. The
log warns that e-mail sending is not configured, naming the user id and the
purpose. No dev-only logging flag exists, so none is used; a developer who
needs to pass confirmation switches the confirmation toggle off in the admin
settings. Account and invite log lines name ids, never addresses, codes or
typed identifiers.

### Account deletion has exactly one purge path (`accounts.delete_account`)

Self-service deletion (`DELETE /auth/me`) and the admin panel's delete-user
action call the same `accounts.delete_account()`. The helper clears every
row referencing the user in FK-safe order and deletes the user's comments
*one by one through the ORM* — never with a bulk `DELETE` — so each
comment's relationship cascades (likes, reports, the whole reply subtree)
actually run.

**Why:** the two endpoints used to carry hand-copied variants of this
cleanup, and the copies drifted: the self-service variant bulk-deleted
comments (bulk deletes bypass ORM cascades), so an account whose comments
had replies or reports from other users — or that had reported someone
else's comment — failed deletion with an FK violation. Any new
user-referencing table gets added to the shared helper once, not remembered
twice.

Deleting the account's comments this way also deletes the entire reply
subtree, including replies written by *other* still-existing accounts —
considered and kept as-is: consistent with the no-tombstone stance above
(a reply without its parent's context is worthless anyway), and account
deletion isn't a special case of comment deletion in this regard.

**Revisit when:** users complain about losing their own replies to a
deleted account's comment, or moderation wants deleted-comment threads
preserved as evidence — at that point anonymizing the deleted user's
comments (strip authorship, keep content and subtree) instead of deleting
them becomes worth the added complexity (an UPDATE with cascading side
effects instead of a clean DELETE, plus a decision on what "anonymized
comment" renders as client-side).

### `User.avatar_image` is eager (`lazy="joined"`)

`User.avatar` (the URL property) accesses `self.avatar_image.hash`.  Every
list endpoint that renders per-author avatars — comment threads (up to 100
root comments plus their replies), review lists, follower/following pages,
user-search results — calls this property after loading User objects through
a `selectinload(…author)` or a direct `db.query(User)`.  Without eager
loading, each distinct author in a response would fire a separate
`SELECT * FROM images WHERE id = ?` (N+1).

`lazy="joined"` on the relationship makes SQLAlchemy add a LEFT OUTER JOIN on
`images` to every query that loads a `User` row, pre-populating `avatar_image`
in the session identity map.  Since it is a M→1 relationship keyed on the
indexed `images.id` PK, the join costs at most one additional row per user
and eliminates the whole class of avatar-related N+1 across the codebase
without touching individual query sites.

`background_image` stays lazy: it is only accessed in the single-user `/me`
and profile endpoints, never in a list context, so adding a second JOIN to
every user load would cost more than it saves.

### Content-addressed image store (`storage.py`)

Uploaded/cached images (avatars, cached posters) are stored by
the BLAKE3 hash of their bytes, in a git-style two-level directory fan-out
(`media/images/<hash[:2]>/<hash[2:4]>/<hash>.jpg`).

**Why:** identical content (the same poster fetched for two different users,
or a re-uploaded avatar) is stored exactly once. The two-level fan-out keeps
any single directory from accumulating thousands of entries, which degrades
listing performance on most filesystems.

**A file is written beside its final path and renamed over it**, so a crash
or a concurrent reader never sees half an image; a stored file of the wrong
size is replaced.

**An image is collected after the transaction that dropped its reference,
in one of its own.** `gc_image` only notes the id; when the session's
transaction ends, `image_service.py` checks each noted image again and
deletes its row and file if nothing uses it. Deleting the file earlier and
then rolling back left a row pointing at nothing. An advisory lock per hash
covers the other race: `image_row_for` holds it shared until its commit and
the collection holds it alone, so the same bytes uploaded at that moment
are either seen by the collection or stored again after it. The collection
waits for one lock at a time, holding no other, so collections need no
ordering between them. If it fails, or the server stops in between, an
unused image stays stored.

**The Rust server looks for what stayed, once a day** (decided 2026-12-28). An unused image was called harmless here, but
it may be all that is left on the disk of an account that was deleted, for good. So a picture is stored, hung up and its
predecessor dropped in one piece of work that goes on when the caller hangs up (`App::to_the_end`), with the account held, so
that the second of two changes takes down what the first hung up. `title_gc` then finds what a stopped server or a full disk
leaves all the same (`api/shared/src/pictures/sweep.rs`): rows that hang nowhere, by id, and files without a row, folder by
folder, 1000 at a time, so neither the table nor the folder is ever read whole into memory. Each is looked at again under
the image's lock. A file whose lock somebody holds is being stored right now and waits for the next day. With no image in
the database at all no file is touched: whoever moves to a new server may copy the files before restoring the dump.

### Uploaded images are checked before they are decoded

`media/image_utils.py` opens only JPEG, PNG, WebP and GIF, and refuses more
than 50 million pixels from the header alone: a PNG of a few KB can declare
a canvas that takes gigabytes to decode. The picture is then turned the way
its EXIF orientation says, before cropping, because the stored JPEG carries
no EXIF. `crop` is therefore relative to the upright picture, and a client
drawing the crop frame must read the same tag.

### `images.source_url`: a best-effort provenance hint, not part of the content address

`Image` is otherwise purely content-addressed (identity = hash of the
bytes) — but when a custom poster/backdrop/episode-still is set from a
TMDB alternate rather than an upload, `image_row_for()` also records the
TMDB URL it was downloaded from, on whichever row the bytes resolve to,
whenever that row doesn't have one yet — including a dedup hit against a
row created before this column existed, or an upload-only row later
matched by a TMDB pick with identical bytes. A row that already has a
(possibly different) source_url is left alone: first-recorded wins rather
than flip-flopping on every dedup hit.

**Why the backfill-on-dedup-hit matters in practice:** this column shipped
with no backfill for images set before it existed (see migration
`40c05acfeddb`'s docstring) — those rows' `source_url` starts NULL and
stays NULL forever *unless* something with a known source URL later dedups
onto them. The obvious first thing a user tries after this feature ships
is re-picking the exact alternate they already have set, which is exactly
that case (identical bytes, now-known source URL) — without the backfill,
that specific, most-likely-to-be-tried action would silently do nothing.

**Why the column exists at all:** the renar-frontend alternates picker
(`open_alternate_image_picker` in `views/ui.py`) needs to highlight
whichever tile is the user's current pick. The re-hosted `/images/<hash>`
URL it already exposes (`custom_poster_url` etc.) has no relationship to
the TMDB CDN URLs the picker's grid is built from, so comparing them can
never match — this
column is what makes that comparison possible at all. It's deliberately
just a hint (nullable, no backfill, may point at a stale/deleted TMDB
path): losing it only means the highlight doesn't show, never a broken
image or a wrong one.

### Postgres via `DATABASE_URL`; schema owned by Alembic

The app never creates tables itself — every schema change is an Alembic
migration.

**Why:** Alembic-owned schema means `git log` on `alembic/versions/` is a
complete, reviewable history of every structural change — there's no
implicit "the app just fixes it up on startup" behavior to reason about.
The project ran on SQLite early on and migrated to Postgres once multiple
concurrent writers (the parallelized TV Time import) needed real
transactional isolation; SQLite support has since been removed.

### Account deletion is a grace period, not an immediate purge; `ReleasedUsername` has no FK to `User`

`DELETE /auth/me` (`routers/auth.py`) no longer calls `accounts.delete_account`
directly — it calls `accounts.request_deletion`, which only stamps
`User.deletion_requested_at`. The account, its data, and its session token
all stay fully usable during the `SiteSettings.deletion_grace_days`-day
window (default 30). A periodic task (`account_purge`,
`social/notifier.py`/`task_runs.py`) calls the real `delete_account` once
the window elapses; an admin's hard-delete action in the admin panel still
calls `delete_account` directly, bypassing the grace period entirely — an
admin removing an account has already made the final call.

Each due account is re-read under a row lock and deleted in its own
transaction, so signing in between the query and the delete still keeps the
account, and one account that fails to delete is logged without stopping the
rest (the run then fails as a whole so the Periodic Tasks page shows it).

**Why a grace period:** an accidental or impulsive self-delete is otherwise
unrecoverable the instant the request lands. Logging back in during the
window is itself treated as "I want to keep this" — `routers/auth.py`'s
`login()` calls `accounts.cancel_deletion` automatically, no separate
confirm step, same "no obligation" spirit as the email-confirmation grace
period.

**`ReleasedUsername` has no FK to `User`:** it's written by
`accounts.delete_account` *right before* the `User` row itself is deleted,
so by the time it would matter, there's nothing left to point to — the same
"orphan by design" shape `InviteCode.created_by_user_id` already has once
nulled, except here nothing was ever there to null. Registration
(`routers/auth.py`'s `register`) checks this table for a still-cooling-down
username before allowing the same name to be reused — closes the gap where
a squatted-then-abandoned or just-deleted username could be re-claimed by
someone else the instant it freed up. In the Rust server a rename writes a
row too, with the account's number, see
[below](#a-name-given-up-by-renaming-is-kept-for-who-had-it-decided-2026-12-27). Because `delete_account` is the single
function every deletion path (self-service purge, admin hard-delete, the
unconfirmed-account cleanup loop) funnels through, the cooldown record is
written no matter which path triggered the deletion.

## Anti-abuse

The rate-limiting/banning system's five layers and their specific thresholds
are documented in full in [anti-abuse.md](anti-abuse.md) — this section only
covers the *shape* of the design, not the tuning.

### In-memory counters, persisted permabans

Request-rate counters and short-lived temp-ban state live in a process-local
dict/deque. Permanent bans (honeypot hits, strike threshold reached) persist
to the `banned_ips` / `strikes` tables.

**Why:** counters that reset on every restart are fine for temporary bans —
a scanner that gets lucky with a restart just re-earns its ban within
seconds. But losing a *permanent* ban on every deploy would mean actively
malicious IPs get a clean slate on every release. The `strikes` table is the
compromise: escalation history survives restarts, but the hot-path counters
that would otherwise need a DB round-trip per request stay in memory.

**Caveat:** if this ever runs as multiple worker processes, the in-memory
half needs to move to Redis or similar — see the note at the top of
`security.py`.

### Guard database work runs off the event loop

`AbuseGuardMiddleware` is async, so every database call it needs (loading
bans, recording a strike, refreshing expired site settings) runs in a
thread. Usage counters (`users/usage.py`) are written in a thread too, once
the request is completely over, and a failed write is logged without failing
the request. The middleware is plain ASGI: a `BaseHTTPMiddleware` background
task runs while the request still holds its own connection, so enough
concurrent requests would each wait for the others.

**Why:** a blocking query on the event loop stalls every other request, and
a flood is exactly when the guard queries most.

Awaiting a thread lets the rest of a flood reach the same line, so only the
first request strikes (`_banning`); ten at once used to count as ten offenses
and permaban a first one.

### One credential check for every endpoint that takes a password

`users/credentials.py` resolves a username-or-address, checks the password
and counts failures for login, the credential-based confirmation endpoints
and the web account-deletion form. Failures count against the typed
identifier and, when it resolves, against the account's id. An unknown
account is checked against a decoy hash, so it costs the same time as a wrong
password; so is an account out of budget, which gets the same 401 (a 429
would link an e-mail address to a username). `/auth/change_password` counts
in a namespace of its own: only someone signed in can run it out.

An e-mail address wins over a username spelled the same, and new usernames
can't contain `@`; older ones that do keep signing in, and the app can keep
sending one unchanged (`_rename` checks, not the request schema).

**Why:** separate checks gave each endpoint (and each spelling of the
account) its own guessing budget, and one left out (`change_password`) gave a
stolen token unlimited guesses.

### Per-account login backoff, not just per-IP

Failed-login tracking has two independent trackers: per (account, IP), and
per account across all IPs.

**Why:** many real users share one IP (an office, a mobile carrier's CGNAT
pool). A pure per-IP lockout would let one distributed credential-stuffing
attack (many IPs, one target account) through, while a naive shared-IP
lockout would collateral-damage everyone behind that IP for one person's
typos. The two trackers cover both attack shapes without either failure mode.

The account-wide tracker is a slow-down on password steps, not a lock. A lock
at that layer lets one griefer spend the budget from many addresses and then
refuse the owner's right password everywhere: a denial of sign-in. So a wrong
password over the budget waits a fixed `ACCOUNT_CEILING_PENALTY_SECONDS` and
gets the same `401`, and a right password signs in. The wait keys only on what
was typed, which is counted whether or not an account answers to it, so timing
doesn't reveal which names are accounts.

**Trade-off:** the wait holds a server thread but no database connection: the
request's session is rolled back before the wait, so the pool is never pinned
by it. Waits are capped at `_MAX_PENALTY_WAITS` (4) per process; past that a
wrong password is answered at once with the same `401`, unslowed, so a large
distributed attack can skip the delay. Distributed guessing is slowed, not
stopped. One source can't reach the delay at all, however many concurrent
wrong passwords it sends: its per-(name, IP) reservation admits at most
`login_backoff_threshold` (5) attempts per window, counted atomically before
each check, and the account-wide ceiling is 30, so a single IP never gets there.
The 4-wait cap therefore bounds only distributed guessing (6+ addresses). The two guesses that run only after the password was proven (the admin
code step, `/auth/change_password`) still refuse at the account-wide budget,
since a stranger can't reach them and that is what keeps an owner from being
locked out of changing the password.

Each attempt is counted before its password is checked, in the same critical
section as the budget check. Counting after bcrypt (check, verify, then record
the failure) let about thirty concurrent requests from one address all pass,
because each ran before any had been recorded.

### `/svc/bans` + `/svc/strikes` share ban/strike state with the frontend, not a separate DB for it

`renar-frontend`'s own web server (`uv run web`) is internet-facing and
gets scanned independently of this API — the guard here has no visibility
into traffic that never reaches it. Rather than give that process its own
Postgres access, its scaled-down anti-abuse guard (frontend `anti_abuse.py`)
pushes/pulls permabans *and* temporary strikes through three M2M endpoints
here, guarded by `INTERNAL_SERVICE_SECRET` (see
[anti-abuse.md](anti-abuse.md#sharing-bans-with-the-frontend)). `strike_and_maybe_ban()`
and `load_active_temp_bans()` in `security.py` had their leading underscore
dropped specifically so `routers/svc.py` could reuse them rather than
reimplement the same escalation logic for a second surface.

A temp ban earned through `/svc/strikes` is mirrored into the middleware's
memory (`note_temp_ban`), so it holds here from the next request, not only
after a restart reloads the table.

**Why not `/internal/...`:** that prefix is already honeypot bait (see
`HONEYPOT_PREFIXES`) — a real route there would permaban the frontend the
moment the secret was misconfigured. `/svc/` was picked specifically to not
collide with any existing or planned honeypot path.

**Why 404 instead of 401/403 on a bad secret:** matches the honeypot
posture elsewhere in this file — an unauthenticated prober should see no
evidence the route exists at all.

**Why wrong-secret attempts get their own failure counter, not just the
general flood limit:** `AbuseGuardMiddleware`'s probe-scanner ban
(`_matches_no_route`) only fires for paths that don't match any route at
all — `/svc/bans` always matches (it's a real route that 404s *on
purpose*), so a caller hammering it with wrong secrets forever was invisible
to that check and only bounded by the much higher generic flood-ban
threshold. `_require_internal_secret` now keeps its own small
per-IP sliding window and calls the same `strike_and_maybe_ban`/`permaban`
escalation a probe hit would trigger once a caller clears a few failures a
minute — so guessing the secret escalates like any other scanner, not like
ordinary traffic. Checked against `site_settings.exempt_ips` first (same
list `AbuseGuardMiddleware` itself honors) and skipped entirely for a match
— the frontend calls this route from localhost, so a stale/misconfigured
local deployment retrying with a wrong secret must never end up banning the
machine it's running on.

### Admin panel: server-rendered HTML behind a login form + TOTP, not a JSON API + SPA

`/admin` renders HTML directly from FastAPI rather than exposing admin data
as JSON for a separate frontend to consume.

**Why:** it avoids building and shipping a second frontend for a feature
only the operator uses, and keeps the public JSON API free of
admin-only routes that would otherwise need their own auth scheme layered
onto the JWT system. The tradeoff (no rich client-side interactivity) is
acceptable for an infrequently used internal tool.

### Admin session: stateless JWT cookie bound to a credential fingerprint

Signing in (username + password, then a TOTP code, ±1 step, a used step
never accepted again) sets `renar_admin`: an HS256 JWT with audience
`renar-admin`, 8 h expiry, and `cred`, a BLAKE3 fingerprint of the admin
username, password and TOTP secret, recomputed on every request. The cookie
is HttpOnly, SameSite=Strict, `Path=<ADMIN_PATH>`, Secure on https. Logged
out, a page view redirects to the login page (then back); a form POST gets
a 401 page instead. Every failed sign-in is an abuse strike unless the IP
is in Exempt IPs. Scripts use `ADMIN_API_TOKEN` as a Bearer token, accepted
only on the routes that need it (the APK upload and delete).

**Why:** HTTP Basic had no logout, no second factor and a browser popup.
A stateless cookie needs no session table, and the fingerprint means
changing any admin credential in `.env` revokes every session at once.
The audience keeps an app access token from passing as an admin session
and the reverse. TOTP over an emailed code: it works when email is down
and needs no mail round-trip. Striking every failure is safe because
nobody but the operator should ever reach the page, and Exempt IPs (plus
`uv run admin-unban <ip>` over SSH) keeps the operator from locking
themselves out. Admin paths accept only the panel's own `Origin` on POST,
not the CORS allowlist: SameSite treats every `*.renar.app` host as the
same site, so it alone doesn't stop the web app's origin from riding the
cookie.

Since admin became a role on accounts (and the `.env` login went), the
sign-in only accepts accounts with a role and always checks a bcrypt hash
(the account's, or a decoy), so the time taken tells neither which accounts
exist nor which have a role; the `cred` fingerprint described above is now
the account's. An account session's `sub` is `acct:<id>` and its `cred`
covers its role, authenticator version, password hash and the server's
secret key, so a revoke, role change, re-enrolment or password change ends it
on the next request. An account's used code step is stored
(`user_authenticators.last_step`, under a row lock), so it holds across restarts and two
sign-ins with one code can't both pass. Signing in takes two
steps: the password first, then (for an account with an authenticator) a
`code` session that lives ten minutes and opens only the code page, where an
authenticator or recovery code makes it a full session; a wrong code is a
strike like a wrong password. One form asking for all three made a new admin
type a code they couldn't have yet, and the browser's digits-only field kept
recovery codes out. The two steps tell someone who has the password that it
is right, which the TOTP still guards, and the strikes cap the guesses. An
account without an authenticator signs in with its password alone into an
`enrol` session that opens only the enrolment page, so no admin reaches the
panel without one; the new secret is kept sealed as the account's pending
one (`user_authenticators.pending_secret_enc`) until a code confirms it. (It
first rode in the cookie, so an abandoned set-up left nothing stored; it moved
to the table when the app got the same set-up, which has no cookie.) `require_admin` still returns the username (what every page logs and
stores) and leaves the whole `AdminUser` on `request.state.admin` for the
pages that need the role.

### Admin panel colors mirror the app's Gruvbox palette

Every color in the admin CSS comes from the same Gruvbox values the app
theme defines (frontend `themes.py` `GRUVBOX`): the `bg0`–`bg3` ladder for
surfaces/borders, `fg`/`fg_dim` for text, and the bright accents
(`#fabd2f` yellow, `#fe8019` orange, `#fb4934` red, …) — not the faded
variants and never off-palette values.

**Why:** the panel is part of the same product; using one palette keeps it
visually consistent with the app, and pinning to the named values in
`themes.py` gives a single source of truth to check new admin CSS against.

The panel has a dark and a light palette (`routers/admin/_theme.py`) and
follows the browser's `prefers-color-scheme`, with no switch of its own:
every admin browser already has one, and a toggle would need a place to
remember it. Two departures from the plain Gruvbox values, both for WCAG AA
contrast (4.5:1) on every surface they appear on, checked by
`tests/test_admin_theme.py`: muted text is one step stronger than in the
app, and accents used as text are lightened (dark) or darkened (light). The
washes behind pills and buttons derive from the accents with `color-mix`, so
a page never names a color of its own.

The favicon and the mark on the sign-in and session-expired pages are the
app's dark icon tile (`#17191a`, mark `#e9e5da`, dot `#c99b6c`), in both
palettes. The icon is
served from `GET /favicon.ico` (`static/favicon.ico`, 16/32/48/64 px) and
the mark is inlined from `static/renar-mark-dark.svg`; both files are read
once at import, so a wheel that lacks them fails at startup with the path
in the error.

**Why a route and not a data URI:** the admin CSP is `default-src 'self'`,
which blocks a `data:` icon in browsers that apply CSP to favicons
(Firefox). A same-origin URL passes it, and also gives the API root a tab
icon. For that, the root's own CSP is `default-src 'none'; img-src 'self';
frame-ancestors 'none'`: Firefox applies a page's CSP to its tab icon, and
`default-src 'none'` alone blocked it there. Only `/` gets `img-src
'self'`; every other API reply keeps allowing nothing.

### `ADMIN_PATH` is configurable, and the default becomes a honeypot

Moving the admin panel off `/admin` is the primary defense for that
endpoint (it hides the login page from scanners altogether; the sign-in's
strikes then only ever see someone who already knew the path). Once moved, the *original* `/admin` path is added to
the honeypot list automatically — nothing legitimate should ever request it
again, so any request there is unambiguously a scanner.

### Admin password stored as an Argon2id hash (superseded)

Superseded on 2026-11-30 by "The shared .env admin login is gone": admins
are renar accounts with their own (bcrypt) passwords. Kept for the record:
`.env` held `ADMIN_PASSWORD_HASH`, made by `uv run admin-password`; the
sign-in verified against it with `argon2-cffi`. A plain `ADMIN_PASSWORD`
stopped the server at boot.

**Why:** `.env` (and every backup of it) used to give the admin password
outright, and the TOTP secret sits in the same file, so one leaked file was
a full admin login. With a hash, the file gives the second factor but not
the first. Argon2id rather than the bcrypt app users have: it is
memory-hard, it is OWASP's first choice today, and it has no 72-byte limit;
there is one admin, so the 64 MiB a sign-in costs is irrelevant. The
library defaults (RFC 9106 low-memory profile) are used as they are: tuned
parameters would be one more thing to get wrong for no measurable gain at
one sign-in a day. The plain variable is refused, not ignored, so an old
`.env` can't leave the panel silently unconfigured or the password lying
around. `Settings` hides input values in validation errors
(`hide_input_in_errors`), or that refusal would print the password. The
password is verified even when the username is wrong, so timing doesn't
tell which half failed, and a hash that can't be parsed fails closed with
an error in the log.

### Prod admin panel behind Cloudflare Access, and the origin checks its signed header

Prod's admin path is meant to sit behind a Cloudflare Access application
(one-time PIN to the operator's address; a service token for the APK
upload). When `CF_ACCESS_TEAM_DOMAIN` and `CF_ACCESS_AUD` are set,
`CloudflareAccessMiddleware` (`users/cf_access.py`) requires the
`Cf-Access-Jwt-Assertion` header on every request under `ADMIN_PATH` and
checks its RS256 signature against the team's keys, its audience, issuer
and expiry (60 s of clock skew).

**Why Access:** it checks who someone is before a request reaches the
server at all. `ADMIN_PATH` stays as a second layer, but it is a secret
that can leak (history, a screenshot, a log line). A service token for
`--publish` because a script can't read a mailed code. Dev isn't covered:
its DNS record is unproxied, so Cloudflare never sees that traffic.

**Why the origin checks the header too:** accepting only Cloudflare's IP
ranges doesn't prove a request passed *this* zone's policy; anyone can
point their own proxied record at the VPS and arrive from a Cloudflare IP.
The signature and audience do prove it.

**Why a 404 and no strike:** a refusal must look like a path that doesn't
exist, and a stale browser tab whose Access session ran out must not get
the operator banned. The middleware sits inside `AbuseGuardMiddleware`
(bans still apply first); its 404 isn't counted as a probe because the
guard only counts paths that match no route. If the keys can't be fetched
the answer is a 503, never a pass; a token naming a key the fetched set
doesn't have is treated as forged (404), so an attacker can't use it to
tell the admin path from any other. One middleware rather than a
dependency on each admin router, so no route can be missed.

### Self-update reloads in place; the helper runs outside the venv

The admin panel's Update button starts `self_update.py` detached, with the
base interpreter in isolated mode (`python -I`), and never stops the server:
it moves the release's `pyproject.toml`/`uv.lock`/`alembic/` and other
top-level files into place (paths the reloader doesn't watch), syncs,
migrates, then swaps `src/`, and uvicorn's reloader swaps the worker. Each
worker writes `logs/be-worker.json` at startup, so the helper knows the new
one is up, not the old one.

**Why:** stopping and restarting the server would mean a different
mechanism per OS and per supervisor (systemd on the Hetzner VPS, a console
on the dev PC); changing files is the same everywhere. Installing the lock
and migrations first keeps the running code consistent: the new code never
starts before its dependencies and schema exist. The helper imports only
the standard library and runs outside the venv so `uv sync` can replace
any package while it runs.

The helper renews the lock at every step, since a slow update (two 10-minute
steps and a rollback) outlives the 15 minutes after which a lock counts as a
dead helper's. A step that times out is killed with its whole process tree:
killing only `uv run` would leave alembic migrating while the update rolls
back.

The swap touches `src/renar_backend/__init__.py` once to wake the reloader,
but watchfiles may not watch the folder renamed in yet when that touch lands,
and then misses it: on 2026-11-23 a prod update rolled back after 120 s with
"no new worker started", and the same update worked two minutes later. So
while the old worker keeps answering, the health wait touches the file again
every 10 s (`RETOUCH_SECONDS`) until a new worker starts or time runs out. A
server that doesn't answer is restarting and isn't touched again, since a
second reload would only delay it; the rollback's own health wait gets the
same.

### Self-update: git checkouts fast-forward to a release's tag, everything else installs release tarballs

The source is picked by the project directory: with `.git` it fast-forwards
to the latest release's tag, otherwise it installs the latest release's
`renar_backend-<version>.tar.gz` (the sdist every release ships). Git mode
refuses a branch other than `master`, uncommitted changes, or commits the
release doesn't contain.

**Git mode moves only to signed code (changed 2026-12-10):** it used to
fast-forward to `origin/master` with no signature and no checksum, so a
compromised or hijacked remote became code the server ran; that was
recorded here as deliberate, and is reversed. Now `prepare()` downloads the
release tarball and checks it exactly as a tarball install does (the
`.minisig` by a built-in key states the version, file and BLAKE3 sum; the
bytes match both), then `git_release_check.py` compares it with
`git archive <tag>`: every tarball file (but the build's `PKG-INFO`) must be
in the tag with the same bytes, and every file of the tag under one of the
tarball's top-level paths (`src/`, `alembic/`, `pyproject.toml`, `uv.lock`,
… what the server runs) must be in the tarball. A mismatch refuses the
update with "Blocked at verify-source" before a file moves; the helper then
fast-forwards to the tag's commit. Files outside those paths (CI settings,
`BACKLOG.md`) aren't in a release and aren't run by the server, so they move
with the tag unchecked. Checked against the real 0.28.2 release on
2026-12-10: its tarball matches `git archive v0.28.2` file for file.
`master` commits after the last release wait for the next release, so the
dev PC no longer follows `master` through the button.

**Two forges:** both modes read the latest release from every URL in
`UPDATE_FEEDS` (`release_feeds.py`: GitHub's and GitLab's by default). A
forge that can't be reached or answers nonsense is left out with a WARNING
naming it; with none left the check fails and can be retried; when two name
different newest tags nothing is offered ("the forges disagree … try again
later"). GitHub's release JSON names no commit, so the forges are compared by
tag; what the tag holds is checked against the signed tarball anyway. While
the GitLab project is private its feed answers 404 to the server, so GitHub
decides alone and every check logs that warning. Tarball mode refuses a release without a
`.tar.gz.minisig` signed by a built-in release key (see "Release tarballs
are signed" below), and a tarball that
doesn't match the `.tar.gz.b3` BLAKE3 sum published with it, doesn't hold
one top-level folder, doesn't unpack under `tarfile`'s `data` filter (no
links or paths outside) or whose `pyproject.toml` names another version.
It swaps each top-level entry, and each entry of `src/`, in by two renames
(old one to `.self-update/previous`, new one in), all inside the project so
they stay on one filesystem; the rollback renames them back. Everything
else (lock, reloader, migrations, health check, rollback order) is shared:
the helper's two sources only differ in how files get staged, swapped and
restored.

**Why:** prod is deployed from tarballs and has no checkout, and anyone
else running the server gets release assets, not repository access; a
release is also a tested, tagged version. The dev PC is a checkout; it
updates through the button only to releases (above), and by `git pull` for
anything newer. Git mode's rollback is `git reset --hard
<old commit>`, which would silently destroy uncommitted work (a second
editor often has some in a checkout), and an update must never create a
merge commit, hence its preconditions. Picking by `.git` instead of a
setting means a host can't be pointed at the wrong source: unpacking a
tarball over a checkout is never attempted. Renames make every tarball
file change all-or-nothing, so the reloader never sees a half-copied
package, and renaming the package directory inside `src/` (not `src/`
itself) keeps the reloader's watch on `src/` alive.

### Hand deploys stop the server; migrations check ownership first

This is about a server that still runs the Python one: where the Rust server runs, as on prod, `deploy-prod` refuses. A
release the Update button can't install (a `.env` change that must land
in the same restart, or a broken button) goes out with `uv run deploy-prod
v<version>` (`deploy_prod.py`, `deploy_release.py`, `deploy_remote.py`),
never a copy-pasted recipe. It checks the tag and prod read-only, backs up
the database and code, unpacks the release beside the project, and only
then stops the service, swaps the top-level entries, syncs, migrates,
starts and waits for `GET /` to report the new version; any failure after
the stop rolls back to the old version. Separately, `alembic/env.py` runs
`alembic/preflight.py` before every migration: any table, sequence, view,
function or enum/domain/range type in the schema not owned by the
migrating role stops it with the `ALTER ... OWNER TO` statements that fix
it, before anything changes.

**Why:** 0.25.0's hand deploy unpacked files under the running server; its
reloader restarted on a half-installed SQLAlchemy and crashed, and then
the migration failed with "must be owner of function": the move to the VPS
(`pg_restore --no-owner`) had handed only the tables to `renar`. Prod was
down 8 minutes. The Update button never had the first problem (it swaps
`src/` only after sync and migrate) but would have hit the second, so the
check lives in the migration itself, which every path runs. It sits next
to env.py rather than in the app package because the button migrates with
the new `alembic/` but the old `src/`. The deploy tool runs the same query
as the app's role (`SET ROLE renar`) before stopping anything.

### Server Update: Check now reloads the page

The Server Update page's **Check now** button (it reads **Retry** after a
failed lookup) just reloads the page, and the card shows a *Checked* time,
rendered server-side in UTC and turned into the viewer's local time by the
page's script.

**Why:** every load of the page already runs the full check
(`update_check.check()`), so a reload is the check; a separate JSON
endpoint would be a second path that renders the same state and could
drift from the page. The time stamp makes a manual check visible even when
the answer ("Up to date") doesn't change.

### Server Update: finished-update banners show once

The "Updated X → Y" and "rolled back" banners appear on the first page
load after the update finishes; that load sets `"seen": true` in the
result file, and later loads skip them. A failed rollback, a helper that
died mid-way and an unreadable result file keep their banner until the
next update writes a fresh record.

**Why:** the result file outlives the update, so without a flag the
success banner showed forever. The outcomes that need no action are
reported once; the ones that leave the server needing attention keep
saying so. The flag sits in the existing result file, which the next
update replaces, so there's no second state file to keep in sync.

### No reverse proxy in front of uvicorn

The app is deployed as bare `uvicorn`, internet-facing, with no nginx/Caddy/
Traefik/WAF layer in front of it. All scanner/bot defense (rate limiting,
honeypots, probe detection, security headers) lives in `security.py` and
runs in-process.

**Why:** a single-process deployment doesn't need a proxy to terminate TLS
(uvicorn does that natively) or to load-balance, and the app-level defenses
already cover the traffic an internet-facing API actually receives —
adding a proxy now would be a second thing to operate and keep in sync with
no corresponding gap it closes. `TRUST_PROXY_HEADERS` stays `false`
precisely because there's nothing in front to set `X-Forwarded-For`
correctly (see `security.py`).

Body size is the app's job too: `users/request_limits.py` refuses a body
over 1 MB with 413, by its declared length or, chunked, as it arrives. The
largest ordinary body (an entry with 10,000 characters of notes, a list of
2,000 items reordered) stays well under 200 KB. With a valid token, the routes
that carry base64 pictures (`PATCH /auth/profile`, a custom poster, backdrop
or still) take up to 20 MB and `/import` up to 210 MB; so do admin paths with
a valid session or API token.

**Why before authentication:** FastAPI reads the whole body (JSON into
memory, uploads onto the disk) before any dependency checks who is sending.

**Revisit when:** scaling to multiple worker processes (the in-memory
rate-limit counters need Redis or similar at that point regardless — see
the anti-abuse caveat above) or when TLS termination/load-balancing
requirements outgrow what uvicorn does alone. Either is a natural point to
add a proxy layer, not before.

### Real HTTPS via a Let's Encrypt cert, DNS-01 through Cloudflare

`__main__.py`'s `run()` passes `ssl_certfile`/`ssl_keyfile` to
`uvicorn.run()` — uvicorn terminates TLS natively (see "No reverse proxy"
above), so this is the only piece that was missing. The cert itself is
obtained out-of-band with `certbot` + `certbot-dns-cloudflare`, output
directed at `certs/` (gitignored — nothing under it ships in the repo, only
exists on a deployment that's actually run `certbot certonly`). `run()`
checks whether `certs/certbot-config/live/api.renar.app/{fullchain,privkey}.pem`
exist and falls back to plain HTTP when neither does, rather than crashing (one
without the other, or one it can't read, stops the start-up instead) —
this is the one `run()` used both for the public deployment and same-machine
local dev, and dev shouldn't be blocked on a cert existing.

**Why DNS-01, not HTTP-01:** HTTP-01 needs port 80, which an unrelated
pre-existing service (`Server: Kestrel`, not this project) already owns on
this host — see the git history around 2026-07-19 for the original
investigation. DNS-01 sidesteps that entirely: it proves domain ownership by
writing a TXT record instead of serving a file on port 80, which
`certbot-dns-cloudflare` automates using the same Cloudflare DNS-edit token
already used for the `api.renar.app` A record itself.

**Why not "flip to Cloudflare-proxied + Flexible SSL"**: that mode
terminates TLS at Cloudflare's edge and sends plaintext on to the origin —
real HTTPS end-to-end (above) avoids that regardless of whether Cloudflare's
proxy sits in front.

**Update, 2026-11-09 — now proxied, with Full (strict) instead of Flexible:**
prod moved to a Hetzner VPS (see `renar-hetzner-vps-prod` memory) with this
same real origin cert, which made the Flexible-SSL objection moot: Cloudflare
can validate that origin cert directly, so "Full (strict)" mode gives
genuine end-to-end encryption on *both* legs (client↔Cloudflare and
Cloudflare↔origin) while still proxying. The IP-spoofing objection is
handled rather than avoided: `api.renar.app`'s DNS record is now proxied
(orange cloud), zone SSL mode is Full (strict), and `site_settings.trust_proxy_headers`
is `true` in prod — `client_ip()` (`users/security.py`) reads the rightmost
`X-Forwarded-For` entry, which in a direct client→Cloudflare→origin chain
(nothing else in between) is exactly the real client IP Cloudflare set.
It reads it only when the socket peer is one of Cloudflare's ranges or
loopback (`users/proxy_networks.py`, added 2026-12-08): the `:8882` path
below reaches the origin directly, so its header is the client's own.
Traffic to the legacy `:8882` port (baked into already-shipped clients, see
`renar-dev-prod-domain-split`) still reaches the origin directly — Cloudflare
only proxies 80/443, so that path gets no WAF/DDoS protection and does
expose the origin IP; only the `:443` path benefits until old clients age out.

**Windows-specific friction:** `certbot` refuses to run at all without an
elevated shell on Windows (`raise_for_non_administrative_windows_rights()`,
unconditional, independent of which directories are used) — has to be run
from an Administrator PowerShell. `--config-dir`/`--work-dir`/`--logs-dir`
all point under `certs/` rather than the Windows-wide default location, so
nothing this project owns lands outside the repo tree.

**Renewal:** `scripts/deploy/certbot-renar.service`, installed in
`/etc/systemd/system/`, runs `certbot renew` nightly as `renar`, with the
system's certbot and in the folder the Rust server reads
(`/var/lib/renar/certs`). Its `--deploy-hook` touches `certs/renewed`, which
certbot does only after a renewal, and `ExecStartPost=+…` restarts
`renar-server` only when that marker is there, then removes it. It is
`systemctl try-restart`, which leaves a stopped server alone: `restart` would
start one that an update stopped, in the middle of its dump. Prod had the
Python server first: there the unit still renews in the old project's folder,
and its last step also copies the new certificate to `/var/lib/renar/certs`.
It can become the repo's unit once certbot's folder has moved
([how](rust-server.md#what-is-left)). The `+` runs that one step as root:
`renar` may not restart services, and that "Access denied" failed the unit
every night until 2026-12. A night with nothing to renew ends in success
without a restart; a failed renewal fails the unit and the server keeps
serving the old certificate. On the Windows dev PC the cert is still
renewed by re-running `certbot certonly` in an elevated shell.

**Local dev over HTTPS:** the cert is only valid for the literal hostnames it
was issued for — connecting by IP (`127.0.0.1`/`localhost`) fails hostname
validation once HTTPS is active. Rather than a separate self-signed cert
(which needs installing its CA on every test device, including phones —
exactly the kind of per-device trust setup this was trying to avoid), a
hosts-file entry lets local requests resolve straight to loopback while
still presenting a hostname the real cert matches — same trusted cert
everywhere, prod and dev, zero extra CA installs.

**Dev/prod domain split:** dev uses `api.dev.renar.app`, prod uses
`api.renar.app` — separate DNS A records (both currently pointing at the
same origin, since there's only one server today), covered by one SAN cert
(`certbot --cert-name api.renar.app --expand -d api.renar.app -d
api.dev.renar.app`, so a single renewal covers both). The frontend's
`RENAR_API_URL` (dev) and `RENAR_BUILD_API_URL` (packaged builds) point at
the two hostnames respectively — see renar-frontend's `.env`. Reasoning: once
prod moves to its own box, only the DNS record and hosts-file entry need to
change — no code, no new cert flow, no re-pointing packaged builds. Local dev
needs `127.0.0.1 api.dev.renar.app` in the hosts file (elevated editor on
Windows — `C:\Windows\System32\drivers\etc\hosts`); this is separate from,
and in addition to, the plain `api.renar.app` entry if one was added earlier
for straight local testing.

**Turnstile follows the same split:** the widget's allowed-domains list
(Cloudflare dashboard → Turnstile → widget → Settings → Domains) has to
include every hostname that will ever serve the widget page — `api.dev.renar.app`
was added there manually alongside `api.renar.app`. The DNS-edit API token
used elsewhere in this doc has no Turnstile-management scope, so this step
can't be automated; it's dashboard-only.

**Android's cleartext-traffic manifest patch stays** even now that the
default deployment has real HTTPS — see the Turnstile entry in
`TODO.md` and renar-frontend's `docs/design-decisions.md`'s
"Android APK manifest..." entry: the register screen's self-hosted-server
field is a documented first-class `http://` use case independent of this
deployment's own scheme.

### Turnstile widget sessions are DB-backed, not an in-memory dict

`users/turnstile.py`'s `new_widget_session`/`get_widget_token`/`set_widget_token`/
`clear_widget_session` read and write a real table (`TurnstileWidgetSession`
in `models.py`), not a module-level dict.

**Why:** the in-memory version shipped first and hit its own documented
failure mode almost immediately — a session created via `POST
/auth/turnstile-session` just before a `be.exe` restart would 404 when its
callback/poll landed on the freshly-started process, since the dict was
gone. Observed for real during 2026-08-20's Turnstile domain migration
(several restarts in quick succession while iterating). The table is a
single row per session, keyed by the session_id itself (already an
unguessable `secrets.token_urlsafe(24)`, so no separate surrogate key is
worth carrying) — trivially in BCNF, no candidate-key dependencies to
untangle.

**Not Redis:** a table read/write per widget-session step (session create,
callback, a handful of 0.7s-interval polls) is nowhere near enough traffic
to need a cache-speed store, and it means one fewer service to run/operate
for what's currently a single-process deployment (see "No reverse proxy"
above). Revisit if this backend ever runs multiple workers behind a load
balancer — then Redis (or any store shared across workers) earns its keep
for the same reason the anti-abuse rate-limit counters would.

### Dev/prod Turnstile key choice is derived from the request's own Host header

`PROD_TURNSTILE_SITE_KEY`/`PROD_TURNSTILE_SECRET_KEY` and
`DEV_TURNSTILE_SITE_KEY`/`DEV_TURNSTILE_SECRET_KEY` both sit in `.env` at
once. Which pair a given `/auth/registration-status`,
`/auth/turnstile-session`, `/auth/turnstile-widget/{id}`, or `/auth/register`
call uses is decided from `request.url.hostname` against
`SiteSettings.turnstile_dev_hostnames` (`Settings.turnstile_site_key_for`/
`turnstile_secret_key_for` in `config.py`, called with that list) — not a
client-sent flag, not a dev/prod toggle, and no state persisted per-request
anywhere. A request to a listed hostname (e.g. `api.dev.renar.app`) always
gets the dev pair, if it comes from this machine too (a loopback socket peer,
through the hosts-file entry above); any other request always gets the prod
pair, regardless of what any other client is doing concurrently. So a phone
testing sign-up against a dev server needs Turnstile switched off there.

The hostname list itself *is* admin-panel-editable (Registration section, a
tag-input like Exempt IPs) — `TURNSTILE_DEV_HOSTNAMES` in `.env` is only the
seed default for `SiteSettings.turnstile_dev_hostnames`, same pattern as
`exempt_ips`/`registration_open`/etc. That's a deliberate difference from
*which key pair applies*: the Host-header rule itself has no toggle because
per-request derivation is inherently safe (one client's request can't affect
another's), but *which hostnames count as dev* is exactly the kind of thing
worth changing without an `.env` edit + restart — e.g. adding a second dev
hostname for a new test environment.

**Why (2026-08-21):** two earlier approaches to the key-pair choice were
built and reverted — a `SiteSettings.dev_mode` admin toggle (a *global*
switch: turning it on for local testing also served the dev-scoped sitekey
to every other concurrent request, including real users, and broke a
previously-working APK build exactly that way during testing) and a
per-request design driven by a frontend-sent header (`X-Renar-Dev-Client`,
computed from which backend a build was compiled to talk to). The header
approach worked but needed the frontend to actively participate and pin
state on `TurnstileWidgetSession` for the widget-page load to read back.
Deriving it straight from the Host header needs neither: the backend
already knows which hostname it was reached at on every single request,
with zero coordination from the client and zero persisted per-request
state. The hostname list started as a pure `.env` var
(`TURNSTILE_DEV_HOSTNAMES`, explicit allowlist rather than a hardcoded
`"dev" in hostname.split(".")`-style pattern match, so the rule wouldn't
silently assume a naming convention that might not hold for every
deployment) and was then moved to `SiteSettings` so it doesn't need a
restart to change.

### `ENABLE_DOCS` defaults to `false`

`/docs` and `/openapi.json` are FastAPI's built-in interactive API
explorer — extremely convenient in development, but they hand a scanner a
complete map of every endpoint and parameter for free.

**Why default off:** the cost of an internet-facing deployment leaking its
full API surface outweighs the convenience; anyone who needs it can flip it
on locally or point at `/docs` in a non-public environment.

## External integrations

### TMDB retries transient failures in place, bounded

`tmdb_get` (`tmdb/tmdb_http.py`) retries a 429/500/502/503/504 or network
error up to 3 attempts total before raising, in the same call — not a
background job, not queued for later. A 429's `Retry-After` header is
honored (capped at 8s so a single response can't stall the caller for as
long as TMDB asks); anything else backs off exponentially from 0.5s. 401
and 404 are never retried — they're not transient.

**Why:** this one function serves both live user requests (Explore search,
title details) and the TV Time importer's 8-worker matching burst
(`users/tvtime_import.py`, `MATCH_WORKERS`), which is exactly the kind of
traffic pattern that trips a rate limit. Before this, any transient failure
during import permanently degraded the row — no `tmdb_id`, poster, or
episode counts, ever, unless a later re-import happened to retry with
matching title text (see `TODO.md`'s "Transient TMDB failures
permanently degrade an entry"). Retrying in place fixes the common case
(a rate-limit blip clears within a second or two) without adding a retry
queue or background job. It doesn't fully solve the backlog item — a
lookup that's still failing after 3 tries lands the row unmatched exactly
as before, and the duplicate-on-reimport half of that item is unrelated to
this.

**Why bounded to 3, not more:** the same function blocks a live request
thread. Unbounded or long retries would turn a TMDB outage into slow user-
facing requests instead of a fast, clear failure; 3 attempts (worst case
~1.5s of backoff, or up to 8s if TMDB's own `Retry-After` asks for more)
was picked as tolerable added latency for a live request while still
meaningfully improving import success under a rate-limit burst.

### TMDB responses cached in memory (6 hours)

Read-only catalog responses are cached process-locally with a bounded
entry count (`CACHE_MAX_ENTRIES`). Recently used entries are kept (LRU order); when a
write overflows the cache, expired entries are dropped first, then the least
recently used, so a live entry goes only when no expired one is left.
In the Rust server the entries may also weigh 32 MiB together at most, because
2,000 details pages with their credits could take most of a 1 GB server. An answer's
weight is about what it takes in memory, added up from its values once.

**Why:** TMDB has free-tier rate limits, and search/trending results don't
change meaningfully within a day on TMDB's side. A 6-hour TTL cuts
upstream call volume dramatically; the shorter 30-minute TTL only bought
staleness protection nobody needed while forcing a live round trip on every
first request after an idle spell.

### TMDB payloads persist for tracked titles (write-through, offline fallback)

Raw TMDB details/season/credits responses for titles that exist in the
`titles` table are stored in `tmdb_cache` (JSONB, keyed by title + kind +
season). Copies younger than `site_settings.tmdb_db_cache_hours` (seeded from
`TMDB_DB_CACHE_HOURS`, default 24, editable from `{ADMIN_PATH}/settings`) are
served without contacting TMDB; older ones are refreshed on access, and the stale
copy is served only when TMDB is unreachable. Explore browsing (search/
trending/popular, or details of untracked titles) is never persisted —
memory cache only — so the table is bounded by the titles table. Details
payloads also sync typed columns on `titles` (overview, tagline,
show_status, next_episode_air_date, total_seasons, genres); the notifier's
existing per-show poll refreshes all of this as a side effect, and a
library add triggers a best-effort sync.

**Why:** detail pages previously went blank whenever the server had no
route to TMDB (LAN-only deployments, outages) and every restart started
cold. Persisting raw payloads (not mapped responses) keeps one mapping
code path, and gating on "somebody tracks it" keeps growth bounded.
Vote averages are deliberately *not* trusted from old copies of typed
data — they change constantly and are read from the payload like
everything else, stale only during outages.

**They are about a number, not about a title** (since 2026-12-28). When a title gets a TMDB number, another one or none,
its payloads are deleted in the same transaction (`Work::forget_answers`), and an answer that was on its way is kept only
if the title still has the number that was asked for (`stored.rs`). The page of a title matched anew showed the other
film's details until they were a day old.

**The name in the details has a column of its own** (`tmdb_cache.name`, generated by PostgreSQL from the payload). A list of
a library in a language asks for the name of every title, and each had its whole details unpacked for it. A dump leaves a
generated column out and restoring makes it anew, so it can't differ from the details; a table of names would need to be
written at every place that stores an answer.

### Episode runtimes come from TMDB's season pages, asked again at most every 30 days

Each episode stores its own `runtime_minutes` (item 62), from the season page TMDB already returns. A runtime of 0 or
less is stored as unknown, because an episode can't last 0 minutes. A later empty answer never erases a known runtime.
A season that has aired but has no runtimes at all is fetched again only when its cache row is older than 30 days, so
a season TMDB has none for isn't fetched on every pass. TheTVDB episodes take the same field when their payload has it.

**Why:** the show's single `episode_run_time` misstates shows with a double-length finale, and the season page costs
nothing extra to read. The 30-day retry bounds the cost of seasons TMDB never fills in.

### Title facts come from the details page already fetched, as links and not columns

A title's countries, original language, studios (companies) and networks (item 64) are read from the TMDB details
payload that `sync_title_details` already receives, so the sync makes no extra request. Companies and networks are
keyed by TMDB's id and upserted with `ON CONFLICT`, so a renamed one follows TMDB and two syncs at once don't fail.
Links follow the genre rule: a non-empty list replaces them, an empty or missing one leaves them. Countries are ISO
3166-1 codes only: the names belong to the app's languages. Merges move the loser's links the winner lacks.

**Why:** these are many-to-many facts shared by titles, so they are normalized (a company is one row however many
titles it made), which keeps them out of `titles` and makes them queryable. The original language is a single value
and stays a column.

### Cast and crew come from the details request, which also caches its credits

The details request asks for `external_ids,credits` (`DETAILS_EXTRAS`, item 65), so one round trip brings the details,
their external ids and the credits. `store_details` and the cached fetch split the credits off the details payload:
the details row stays as before (without them), and the credits go to their own `credits` cache row, which the title
page reads. Titles keep the first 20 cast members in TMDB's order with their characters, a film's directors and a
show's creators (from `created_by`). Rows are per person and role, so one person in two roles has two rows. Per role,
a non-empty list replaces the stored people; an empty or missing one leaves them. The full crew stays in the cache.

**Why:** the people are relations shared between titles ("everything with this actor" is a join), so they are rows and
not JSON; splitting the credits keeps the same request from storing the JSON twice.

### Search/trending/popular fall back to the local catalog, but only on a genuine TMDB outage

`GET /tmdb/search`, `/trending`, and `/popular` catch a 502/503/504 from
`tmdb_get` (TMDB unreachable, misconfigured, or erroring) and serve results
from `titles` instead — a substring title match for search, library-add
count for trending/popular. A 404 (TMDB reached fine, genuinely nothing
found) is not caught and still surfaces as-is. Both fallbacks require
`tmdb_id` on the row, since results feed the same add/detail flow as live
TMDB results, which key off it.

**Why:** these three are the only remaining "browsing" endpoints that
outright failed during a TMDB outage (details/season/credits already had
the write-through cache's stale-copy fallback). Unlike that cache, there's
nothing to persist here — the fallback is just Renar's own already-tracked
titles — so it can only ever surface things someone has already added, not
TMDB's full catalog; a title nobody's added yet is still undiscoverable
until TMDB is back up.

### `GET /tmdb/credits` returns the full cast and a department-tagged crew list, uncapped

Cast used to be capped to the first 12 entries and directors/creators to
the first 4, with nothing else from TMDB's `crew` array exposed at all.
Both caps are gone: the endpoint now returns every cast member, and every
crew member other than the director(s)/creator(s) already surfaced
separately (`{**person(c), "character": c.get("job"), "department":
c.get("department")}` for each) as its own `crew` list, so the frontend can
group it by department (Writing, Camera, Editing, ...) instead of only
ever showing who directed.

**Why not paginate or keep a cap:** this is a single proxied TMDB response,
already bounded by how many people TMDB itself credits for a title (tens,
not thousands) — a cap here only threw away data the client might
reasonably want to show, for no real payload-size problem it was solving.

### TMDB's `vote_average` is rescaled 0-10 → 0-100, and `vote_count` now travels with it

`_map_results`/`_map_details` multiply TMDB's own `vote_average` by 10 and
round to an int, matching Renar's own 1-100 rating scale (see "Ratings are
1-100" in Data model above) so the two numbers are directly comparable
without the frontend doing its own conversion. `vote_count` — previously
dropped — now travels alongside it in both payloads.

**Why:** the frontend's title page weighs Renar's own average against
TMDB's by vote count (more voters, more weight) to produce a single
"overall" score — that weighting is meaningless without `vote_count`
actually reaching the client.

### `/tmdb/details` now passes through the raw release/first-air date

`_map_details` already derived `year` (the release/first-air date's first
4 digits) but never exposed the full date — added as `"release_date"`,
the same `date` variable already computed for `year`, verbatim TMDB
"YYYY-MM-DD" for either a film's `release_date` or a show's
`first_air_date`. `year` alone can't tell an already-released title from
one premiering later the same calendar year.

**Why:** frontend "not-yet-released" badge (title page header, season
header, episode row, episode detail page) needs an exact date to compare
against today and to display, not just the year. `Title.release_date`
(`models.py`) is film-only — TV release timing lives in
`next_episode_air_date` instead and isn't exposed in `schemas.py` at
all — so the TMDB detail payload is the only source with an exact date for
both media types.

### `warm_title_translations` opens one DB session per title, not one for the whole loop

`warm_title_translations` (fire-and-forget `BackgroundTasks` callback that
warms non-English detail translations for a batch of titles after a
`list_media` response is sent) used to open a single `SessionLocal()` for
the entire batch, then loop over every title calling `cached_tmdb` — which
does a live TMDB HTTP fetch on a cache miss — all under that one checked-out
connection. On a page of untranslated titles this held a pooled connection
for the sum of every TMDB round-trip in the batch, not just one, and since
it fires on ordinary list requests it could exhaust the pool (`pool_size=5`,
`max_overflow=10`) under concurrent traffic — surfaced 2026-07-29 as
`sqlalchemy.exc.TimeoutError: QueuePool limit ... reached`. It now opens a
short-lived session per title (the ID list is read once, then each title's
read-check-and-write happens in its own `with SessionLocal()`), releasing
the connection back to the pool between titles instead of for the whole
batch.

**Why not batch the DB work into fewer round-trips instead:** the number of
sessions was never the problem — each is a cheap indexed read/write. The
problem was one session spanning every TMDB fetch in the loop; per-title
sessions bound the hold time to a single TMDB call, matching the same
principle already applied to the image proxy (see [TMDB image proxy does
not hold a DB connection across the network
fetch](#tmdb-image-proxy-does-not-hold-a-db-connection-across-the-network-fetch)).

The language comes straight from the `lang` query parameter, so one the app
does not have is ignored (and logged): otherwise any string would add a
cached copy of every title in the caller's library.

### Ended shows are not polled by the notifier

`titles.show_status` in ("Ended", "Canceled") excludes a show from the
periodic new-episode check. A detail-page visit still refreshes the
status, so a revived show recovers on its own.

**Why:** finished shows can never produce a notification; polling them
wastes the TMDB budget as libraries grow. The self-healing path via
detail views makes the rare revival case acceptable.

### Periodic TMDB metadata resync covers completed/dropped titles

`check_new_episodes` and `check_upcoming_films` permanently stop polling a
title once its show ends or its film releases — so if TMDB later changes a
title's official poster, a completed or dropped title would never pick it
up. `resync_tmdb_metadata` (task key `tmdb_metadata_resync`, default
48-hour interval) revisits every title with a TMDB id that any user still
has in their library, regardless of watch status or show state. It runs as
a fourth independent background loop (`_tmdb_metadata_resync_loop` in
`notifier.py`) alongside the existing three, managed by the same
`task_runs.py` enable/interval/status mechanism and visible on the admin
Periodic Tasks page.

Each title is committed individually (not batched into one transaction)
and the job paces itself with a 50ms inter-title sleep to avoid bursting
the TMDB API and to ensure the DB row lock isn't held across the sleep or
across concurrent writes from the other background loops — the same
per-title commit strategy adopted by `check_new_episodes` and
`check_upcoming_films` in this release to prevent cross-loop deadlocks.

A title that fails (a malformed payload, a failed flush, a title deleted or
relinked while TMDB answered) is rolled back, logged with its id and
skipped (`_one_title`, `_refresh_title`), in every scan of `notifier.py`.
One exception used to end the whole scan, so every title after the bad one
went without updates on each run.

**Why:** the image-store proxy caches a poster forever once fetched (the
upstream path is immutable), so the only way to pick up a TMDB poster
change is to re-read the title's metadata and update `titles.poster_url`.
A 48h default interval is long enough to stay well inside TMDB's free
rate limits even for large libraries.

### `/upcoming` reads pre-synced Title columns, never fetches TMDB live

`GET /upcoming` used to call TMDB once per tracked title on every
request (parallelized across a thread pool). For a large library that
took over a minute and could still time out. It now reads
`Title.next_episode_air_date`/`next_episode_season`/`next_episode_number`/
`next_episode_name` (TV) and `Title.release_date` (film) directly off the
already-joined row — no network call on the request path at all.

Those columns are kept fresh by two periodic pollers in `notifier.py`:
the existing new-episode checker for TV shows, and a new
`check_upcoming_films` that refreshes `want_to_watch` films with an
unreleased (or unknown) `release_date`, stopping once a film's release
date is in the past — mirroring [Ended shows are not polled by the
notifier](#ended-shows-are-not-polled-by-the-notifier). `refresh_title_details`
on add/detail-visit covers the gap between a title being tracked and the
next poller run.

**Why:** the periodic pollers already exist for the notifier; letting
`/upcoming` read their output instead of re-fetching TMDB moves the cost
off the request path entirely, at the trade-off that a just-added title's
upcoming entry can lag by up to one poll interval (per-task, admin-configurable
from `<ADMIN_PATH>/periodic-tasks`; 6h by default) before it first appears.

### `/upcoming/history` backfills a per-episode table lazily, on request

Past releases (aired episodes, released films) needed real per-episode air
dates, which `Title.next_episode_*` can't provide — it holds only the single
next unaired episode, overwritten once it airs. A new `episodes` table
(title_id, season, episode_number, name, air_date — one row per TMDB-known
episode, shared across every user tracking the show, same lifecycle as
`titles`) fills that gap.

Rows are backfilled the first time `/upcoming/history` needs a show's
episodes (`sync_show_episodes`), one TMDB season call per season, through
the same persistent `tmdb_cache` path `season_tmdb()` uses. A season whose
last known episode already aired in the past is skipped on every later
call without contacting TMDB — only new, unannounced, or still-airing
seasons get refetched — so a show's history costs a burst of TMDB calls
once and indexed DB reads after that. Films need no equivalent: their
single `release_date` is already a real past-or-future fact once synced,
`/upcoming/history` just stopped excluding it once it's in the past.

A page holds `limit` entries plus the rest of the last one's day, and
`before` continues strictly before that day. A season released at once can
be longer than a page, and cutting the day short would hide its remaining
episodes for good.

**Why:** a full periodic per-episode sync job (mirroring the notifier's
show poller) would front-load TMDB cost across every tracked show whether
or not the user ever scrolls back to see it. Lazy sync on first access pays
that cost only for shows someone actually scrolls into, at the price of the
first `/upcoming/history` call for a show being slower than later ones —
the same trade-off `/upcoming` itself already accepted for cold titles
(see above) and the same TMDB-cache path every other detail fetch uses.

### A title has one page for everyone, and it says nothing of who shared it

The app shares `https://renar.app/t/<title id>`, and `GET /t/{title_id}` of the Rust server is the page behind it
(`rust/crates/api/catalogue/src/public.rs`): poster, name, year, description and a button to get Renar. It has no
script, cookie or account, and its preview tags are what a chat shows. While the catalogue can't be asked it has the
stored name alone. A title that no catalogue has gets no page: its owner typed it, and numbers can be tried one by one.

**Why:** the owner wants a shared link to bring people to Renar, and a link that asks for an account first would turn
them away. The page is made here and not on renar.app, which only serves files, because the titles are here. Anyone can
ask, and an unknown title makes TMDB be asked, so an address has 600 pages an hour. The poster's address is a whole one,
with the name the page was opened under, because chats don't take a relative one.

### External images live in the content-addressed store

TMDB posters/stills fetched through the proxy are stored as blake3-named
files in the same store as user avatars, with the upstream identity mapped
in `external_images` (source + key → images row). Each image is fetched
from upstream at most once; identical bytes are stored once. The old loose
per-proxy cache directory (`tmdb_cache/`) is gone.

**Why:** one storage system instead of three, DB-visible sizes/dedup, and
the immutable upstream paths make "cache forever, never revalidate" safe.

What clients may cache: `/images/{hash}` (content-addressed) and
`/images/artwork/{id}` are `immutable` for a year. The id-keyed routes
(`/images/titles/{id}/poster`, backdrops, people, editions, stills, covers)
are `max-age=3600`: the picture behind an id changes after a catalog refresh
or a title merge. A download is read in pieces and stopped past 6 MB
(`http_body.IMAGE_MAX_BYTES`), so an oversized upstream picture is never held
whole in memory; it is answered as missing and remembered for an hour.

What is kept has a ceiling (2026-12-25), because nothing ever deletes a stored
catalog picture: 150 MB an hour for one IP, 5 GB in all, and nothing once less
than 3 GB is free on the disk (`media/store_room.py`). Past any of them the
picture is still answered, just not stored.

### Frontend disk cache keys: SHA-256 of the URL, not the server's blake3 hash (superseded)

*Superseded by item 85 (2026-12-10): `/tmdb/image/...` and `routers/tmdb.py`
are gone; every picture is served from `/images/...`. Kept for the reasoning.*

Every file in the backend's content-addressed store *is* named by its
blake3 hash (both custom overrides and TMDB-proxied images, see above), but
`renar-frontend`'s `image_disk_cache.py::_key()` still generates its own
local cache filename by SHA-256-hashing the whole `src` URL, rather than
reusing or being handed that hash.

**Why the frontend can't just read the hash out of the URL:** only custom
overrides (`/images/{hash}`) carry it. The far more common case — TV/movie
posters — is served from `/tmdb/image/{size}/{tmdb_filename}`
(`routers/tmdb.py`), addressed by TMDB's own identity because the backend
doesn't know the hash yet at the point that URL has to be constructed: the
listing endpoints (`search`/`trending`/`popular`/`details`/`season`/
`credits`) build `poster_url` etc. straight from raw TMDB JSON with no
cache lookup at all, and even the image proxy itself only learns the hash
*after* fetching/storing on a cache miss. So one uniform local-hashing
scheme that works for both URL shapes is simpler than branching to extract
an embedded hash for one shape and falling back to hashing for the other.

**Considered and rejected: exposing the hash in listing JSON.** The
listing endpoints could do one batched `external_images` lookup per
response (`source='tmdb' AND key IN (...)`, not N+1) and attach a `hash`
field when an image is already cached. This is real DB/payload cost added
(one extra indexed query + ~1-2 KB per response) in exchange for the
frontend sometimes skipping a SHA-256 computation over a short string —
work that was already microseconds. Net effect: strictly more total cost,
not less, since the backend side only ever adds cost and the frontend side
never saves more than it already spent. Also doesn't remove the
SHA-256 fallback path, since most listing results (an unopened search hit,
a `trending` entry nobody's viewed yet) have no cached hash to expose.

**Considered and rejected: eagerly downloading every listed poster so a
hash always exists.** Would block `search`/`trending`/`popular` on
downloading 10-40 images from TMDB before the metadata response could
return at all, and permanently store images nobody ever opens (most of a
scrollable results list is never tapped) — the opposite of the "each
image fetched at most once, only when actually requested" design already
in place (see above).

**Considered and rejected: redirecting `/tmdb/image/...` to `/images/{hash}`
once known.** `follow_redirects=True` on the frontend's httpx clients would
make this transparent, but it doesn't help the first-ever fetch of an image
(hash isn't known until after that fetch completes anyway) and adds a
redirect round-trip to every subsequent fetch in exchange for a benefit
(frontend skips computing its own key) that's smaller than the round-trip
cost itself.

**Why SHA-256 specifically, not blake3, for this local key:** this is a
filesystem-safe, collision-resistant cache-key derivation, not a
security-sensitive hash — either algorithm satisfies it equally.
`blake3`'s PyPI package has no published wheels for the Android/iOS
targets `renar-frontend` actually ships to (Flet's `serious_python`
packaging), so adding it as a hard dependency risks breaking mobile builds
for a purely cosmetic "matches the storage layer's algorithm" win. Not
worth the risk.

### TVDB is a fallback, not the primary lookup; a plain title search is the last resort

TV Time imports match shows to TMDB via TVDB id first (TMDB's `/find`
crosswalk); when that misses — common even for well-known shows — and
`TVDB_API_KEY` is configured, the importer asks TheTVDB for the show's
name/aliases and retries a TMDB title search with each. If that still comes
up empty (or no `TVDB_API_KEY` is set), it falls back to a plain TMDB title
search on the name TV Time exported, the same way movies are matched.

**Why:** TMDB is already required for the rest of the app, so using it as
the primary match keeps the import path dependency-free by default; TVDB is
an optional improvement for the (frequent enough to matter) crosswalk gaps.
The final name-search fallback exists because both TMDB's crosswalk *and*
TheTVDB's own lookup can miss for a real, well-known show (wrong/stale TVDB
id in the export, a merged/renamed TVDB entry, etc.) — without it, those
shows fail to import even though a plain TMDB search finds them instantly.

### `titles.imdb_id`/`titles.wikidata_id` are cached cross-references, not identity

Unlike `tmdb_id`/`tvdb_id`, these two carry no unique index and are never
used to look up or deduplicate a `Title` row — they're just facts synced
from TMDB's `external_ids` (fetched via `append_to_response=external_ids`
on the existing details call, `tmdb/tmdb_store.py`'s `sync_title_details`)
so other integrations don't need their own title-matching step: `imdb_id`
for an OMDb ratings lookup (IMDb rating + vote count, Rotten Tomatoes and
Metacritic scores — see `TODO.md`), `wikidata_id` for a per-language
Wikipedia link via Wikidata's sitelinks.

The same `external_ids` payload also carries `tvdb_id` for TV shows.
Unlike `imdb_id`/`wikidata_id`, that column *is* unique-indexed identity
(see above), so `sync_title_details` writes it inside a nested transaction
and catches `IntegrityError` — the same collision-safe pattern
`catalog/titles.py`'s `claim_number` uses — so a rare clash with
another title's `tvdb_id` just keeps the existing value instead of failing
the whole details sync. Both this path and the TV Time import fallback can
therefore freely write the same column; whichever runs last wins, and a
collision never surfaces as an error.

A TMDB match on a show that only has a TVDB id (an earlier TVDB-fallback
import made the `Title`) takes that `Title` over in `find_or_create_title`
(`_adopt_tvdb_only_title`, `catalog/titles.py`): its `tvdb_id` is the one the
insert collided on, so the TMDB id is attached to it (`claim_number`).
A `Title` that already has a different `tmdb_id` is no match: it keeps the
`tvdb_id`, and the new `Title` is stored without one. A show row of a TV Time file
does this only while nobody else uses the `Title` (`title_claims.spec_for_importer`).

**Why no unique index:** two `Title` rows legitimately sharing an
`imdb_id`/`wikidata_id` isn't a data-integrity problem the way it would be
for `tmdb_id`/`tvdb_id` — these fields don't participate in title
resolution at all, so nothing depends on uniqueness.

### `/upcoming/history`'s episode backfill runs against a request-local time budget, not unbounded

`get_upcoming_history` (`routers/upcoming.py`) backfills a tracked show's
episode history lazily, on the first request that needs it, through
`sync_show_episodes` (`tmdb/tmdb_store.py`) — so history shows up
immediately instead of waiting for the periodic `episode_history_sync`
job (every 6h by default). That call used to run unconditionally for
every tracked TV show in the response, with no bound: `sync_show_episodes`
itself only skips a season once it's confirmed fully aired, so several
newly-tracked or never-synced shows landing in the same request meant
several live TMDB round trips (each already bounded to ~1.5–8s by
`tmdb_get`'s own retry logic, see above) stacking sequentially in one
HTTP response — measured taking over a minute in production.

Fixed by giving the loop a 3-second wall-clock budget
(`_HISTORY_SYNC_BUDGET_S`): `sync_show_episodes` gained an optional
`deadline` parameter (a `time.monotonic()` value) that it checks before
starting each season's fetch, so it can bail between seasons without
interrupting one already in flight. Once the router's budget is spent,
remaining titles are synced via `BackgroundTasks.add_task` instead of
inline — the response returns with whatever was already synced, and the
rest lands before the *next* call. The periodic job still calls
`sync_show_episodes` with no deadline, since it isn't blocking anyone's
response.

**Why a budget instead of removing the inline sync entirely:** tried
that first — it's simpler, but it broke the "history shows up on the
very first request" behavior the lazy sync exists for (a newly-tracked
show showed nothing until a second load, since the background task only
runs *after* the response that triggered it is already built). The
budget keeps the common case (already-synced shows) exactly as fast as
before at effectively zero cost, and caps the rare slow-batch case to
roughly one bad title's worst-case retry chain instead of unbounded
across the whole library.

### `/tmdb/image/*` runs on its own thread-pool limiter, isolated from the rest of the API

Every plain `def`/`async def` route in this app shares anyio's
`to_thread` default limiter for its blocking work — 40 threads by
default, raised to 80 at startup (`main.py`'s `lifespan`) for headroom.
The image proxy (`routers/tmdb.py`'s `image_proxy`) used to be a sync
`def` on that same shared pool; a single poster-heavy grid view can fire
90+ concurrent `/tmdb/image/*` requests in under a second (observed
directly in production access logs), each holding a thread for its
outbound TMDB/Bunny-CDN round trip. A burst that size is normally
harmless (each fetch is tens of milliseconds), but any CDN-side latency
blip during a burst ties up the *entire* shared pool at once — starving
out unrelated endpoints (e.g. `/upcoming`) queued behind it for as long
as the burst lasts, with no priority given to non-image requests.

`image_proxy` is now `async def`, with every blocking step (the DB cache
read, the outbound fetch, the DB cache write) explicitly run through
`anyio.to_thread.run_sync(..., limiter=_image_limiter)`, a dedicated
`anyio.CapacityLimiter(40)` local to `routers/tmdb.py`. An image-request
storm can now only ever delay other images, never the rest of the API.

## Premium accounts

### Premium is a timestamp (`users.premium_until`), not a boolean

An account is premium while `premium_until` is in the future. Admin grants
extend from `max(now, premium_until)`; revoking nulls it. There is no
payment integration yet — the admin panel is the only writer.

**Why:** paid access lapses, renews and gets comped; one timestamp models
all of that with zero state machine, and a future payment provider becomes
"another thing that extends the same field" instead of a schema change.

### One derived badge, never a stored list

`verified` is a separate admin-granted flag (requested in-app via
`verification_requested`, granted/revoked only by the admin), and the badge
shown next to a username is *derived* per response: verified-and-premium →
`verified`, else premium → `premium`, else none.

**Why:** the product rule is "verified replaces premium, users never
accumulate badges" — deriving the badge makes that rule impossible to
violate, and lapsed premium automatically hides the verified badge too
(verification is a premium perk, not a lifetime grant).

### Style colors validate hex format only; lapse hides, never deletes

Every premium color field (`ring_color`, `name_color`, `home_season_color`,
`home_series_color`, `status_colors`, `countdown_colors`) accepts any
well-formed `#rrggbb` hex (`schemas._HEX_COLOR_RE`) — it used to require
membership in `premium.PALETTE` (422 otherwise), but users asked to type an
exact hex directly rather than pick the closest curated swatch, so the
allowlist was dropped in favor of a format check. `GET /premium/palette`
still returns the same curated list — it's the frontend's suggested-swatch
row now, not an enforced set. Public payloads (comments, profiles, feed)
carry a `flair` block — badge + colors — that is blanked while premium is
inactive; `/auth/me` alone returns the stored values so the style picker
can show the saved choice. The same keep-but-don't-serve rule applies to
custom posters.

**Why:** an allowlist that only the frontend's own palette satisfies
rejects every hex a user types that isn't already in it, which defeats the
point of a direct hex-entry field. Trusting well-formed hex is enough here:
the worst case of an ugly chosen color is the same as the pre-existing
custom-theme risk (see below) — nothing beyond an unreadable color on the
account that picked it. Keeping (not deleting) customizations on lapse
means resubscribing restores everything instantly — the gentle behavior
users expect from subscriptions.

### Custom themes are frontend-only, not a backend resource

There is no `CustomTheme` model, no `/custom-themes` router, and no
`users.custom_theme_id` column — a user-built theme (seed color, accent
overrides, Material `theme_colors` overrides) lives entirely in the
frontend's own SharedPreferences (see `branding.themes.save_custom_theme`
in the frontend repo). The backend never validates, stores, or serves one.

**Why:** a custom theme only ever renders on its own owner's client — the
worst case of a bad seed color is an ugly app for the person who chose it,
not an "unreadable on someone else's feed" risk like `ring_color`/
`name_color` (the palette rule above exists for exactly that risk).
Nothing about the feature needs a server round trip: no cross-device sync,
no server-side sharing (import is a locally-decoded share code, same as
before), and no admin moderation surface to build out (see the now-removed
backlog entry about reporting theme labels — moot once labels never leave
the device). Removed 2026-08-02 via migration `02638e4154de`, which reverses
`a1c9e4f7b3d2`/`aa0b78014ee0` in full. The three migrations ship together
in the next release; their net schema effect is zero.

### Custom posters are per-entry image-store rows, never Title edits

A premium user's poster override lives on their `library_entries` row
(`custom_poster_image_id` → `images`). Both sources converge on the same
stored form: uploads and picked TMDB alternates are downloaded/decoded
server-side, normalized to bounded JPEG, and deduplicated in the
content-addressed store. `poster_url` serves the override only while the
owner is premium; clearing works without premium and GCs the image.

**Why:** `titles` is shared truth for every user — a personal reskin must
not touch it. Storing the TMDB choice as bytes (not a URL) gives one code
path, offline safety and dedup for free; the store's GC counts all six
reference sources (avatars, profile backgrounds, custom posters, custom
backdrops, episode stills, external images) in `image_service.py`
precisely because they all share the same `images` table and file store.

The same per-entry / never-Title rule and the same image-store path apply
to custom backdrops (`custom_backdrop_image_id` → `images`, landscape
16:9 JPEG, `PUT /media/{id}/backdrop`) and per-episode custom stills
(`episode_custom_stills.still_image_id` → `images`,
`PUT /media/{id}/episodes/{season}/{episode}/still`). All three
override types are independent: a user can mix a custom poster and a
default backdrop, or vice versa, and clearing any one of them GCs only
its own image file.

### Premium users see their custom poster in Explore/Search/Trending

The catalog search, trending and popular answers (`routers/_catalog_answers.py`)
call `poster_overrides(db, user, kind, keys=...)` to look up any custom
poster for titles in the result that the requesting user also has in their
library, and splice the override URL in where available. The title's detail
page (`GET /catalog/{id}`) applies the same override to films and series, so
search, local fallback and details agree. (Before item 85 these were the
`/tmdb/search`, `/tmdb/trending` and `/tmdb/popular` routes.)

**Where the shared poster stays:** a book's adaptations (`GET
/catalog/{id}/adaptations`) and the items of a list (`/lists`) show the
title's shared poster. Adaptations are a view of the catalog's links, not of
anyone's library, and a list can be read by others, who must never see one
user's override.

### Upcoming also serves the entry's own poster, not the title's shared one

`routers/upcoming.py`'s `_tv_entry()`/`_film_entry()` and
`get_upcoming_history()` build each row's `poster_url` from
`entry.poster_url` (the `LibraryEntry` property that resolves the custom
override when premium, falling back to `title_ref.poster_url` otherwise —
see "Custom posters are per-entry image-store rows" above), not
`title.poster_url` directly. Each of the three queries now eager-loads
`WITH_TITLE_GENRES` (`catalog/titles.py` — despite the name, it also
selectin-loads `custom_poster_image`/`custom_backdrop_image`), so resolving
that property doesn't trigger a lazy load per row.

**Why:** a premium user's custom poster is honored everywhere else in the
app the title appears (library, detail views, Explore/Search/Trending —
see above), but Upcoming was still reading the shared `titles` row
directly, so a chosen alternate poster silently reverted to the stock TMDB
one on this one screen. Tracked as a backlog item until diagnosed as
exactly this — resolved without a schema change, just reading the entry
property that already existed instead of the title's own field.

**Why:** the custom poster is the user's personal reskin of a title; it
should follow that title wherever they see it in the app, not just in
views that already read from their `library_entries` row.

### TMDB image proxy does not hold a DB connection across the network fetch

`GET /tmdb/image/{size}/{filename}` no longer takes `db` via
`Depends(get_db)`. A grid view loading dozens of never-before-seen posters
at once would otherwise hold a pooled connection checked out for the
entire request, including the outbound TMDB fetch (tens to hundreds of ms),
bottlenecking on the pool size (5 + 10 overflow) rather than actual
network/CPU work. Each of the two short DB touches (check cache, store
result) now opens and closes its own `SessionLocal()` instead.

`w1280` was also added to `ALLOWED_IMAGE_SIZES`. It is a backdrop/still
bucket on TMDB's side (not used for posters), but the size is safe to
allow globally — posters simply never request it. It is needed by the
frontend's tap-to-zoom backdrop dialog, which requires a size larger than
w780.

The file name must be letters, digits, `_` or `-` plus a known extension
(`_IMAGE_NAME`). A `?` in it reached TMDB as a query and made every variant
its own cached copy of the same image.

### A client can't choose where a shared poster is loaded from

`POST /media` keeps `poster_url` only when it points at TMDB's, TheTVDB's or
Open Library's image server; any other address is dropped and the catalog's
own poster is used. The value lands on the shared `titles` row, so an
arbitrary address would be loaded by the app of every user who has that title.
A TheTVDB address is stored whole and is its key in the image store
(`external_images.key`, 255 characters), so one longer than 255 characters is
refused with a 422 instead of being stored and breaking the picture for everyone.

## API design

### App updates are served by the backend

`app_releases` (one row per uploaded APK, unique on `(platform, version)`,
`blake3` and `sha256`) plus content-addressed files under
`<MEDIA_DIR>/app-releases/<blake3>.apk` back `GET /app-releases/latest` and
`/download`, which sideloaded Android installs use to update themselves.
Re-uploading identical bytes is idempotent; different bytes for a stored
version is a 409. The release-notes column is named `changelog` (exposed as
`notes`) so test_normalization's plural-name rule doesn't read it as a list.

**Why:** renar-frontend's repo is private and has no releases, so an
unauthenticated phone can't fetch builds from a forge; the backend is the one
server every installed app already reaches. Replacing a version's bytes in
place is refused because installed apps compare versions and would never
fetch the replacement.

### Phones verify SHA-256, storage is keyed by BLAKE3

Each release stores both hashes, computed in one streaming pass on upload.

**Why:** BLAKE3 is the project's canonical hash (media store, `.b3` files),
but the phone verifies with Python's stdlib `hashlib`: there is no blake3
wheel for Android.

### `GET /events`: Server-Sent Events push for account settings, in-memory single-worker pub/sub

`routers/events.py` streams `settings_changed` events to every open
session of the caller's account, so a language/theme/avatar/premium-style
change made in one session shows up in every other open session (desktop,
web tab, phone) within about a second — see renar-frontend's
`docs/design-decisions.md` ("Account settings sync across open sessions")
for the client side. `events.py` backs it with a plain in-memory
`dict[user_id, dict[asyncio.Queue, loop]]`: `PATCH /auth/profile` and `PATCH
/premium/style` call `publish()` after `db.commit()` when any
rendering-affecting field actually changed; each open `/events` connection
holds a `subscribe()`d queue and yields an SSE line whenever something
lands in it, plus a heartbeat comment every 25s so idle connections/
proxies don't time it out. Requests run in worker threads and an
`asyncio.Queue` isn't thread-safe, so `publish()` hands each put to the
reader's own loop (`call_soon_threadsafe`).

**No self-exclusion:** `publish()` fans an event out to *every* subscribed
queue for `user.id`, including the queue belonging to the very session
whose own PATCH triggered it — there's no session/connection id threaded
through to exclude the caller. Simpler, and the sync is meant to be
symmetric across devices anyway. The frontend has to account for this
itself: a page that makes its own optimistic edit to a rendering field
(e.g. `home_progress_style_view.py`'s color/style pickers) would otherwise
get its own change echoed back and re-render out from under itself
moments later — see renar-frontend's `docs/design-decisions.md` (same
section as above) for `page.note_own_settings_change()`, which suppresses
exactly that.

Auth is resolved with its own short-lived `SessionLocal()` before the
stream starts (in a worker thread, so a slow database doesn't stall the
event loop), not via the usual `Depends(get_current_user)` — that would
hold a pooled DB connection open for as long as the SSE connection stays
open (potentially hours), and the stream itself never touches the
database again after that.

**Why SSE, not a WebSocket:** the `websockets` package (needed for
FastAPI's `WebSocket` support) has no prebuilt wheels for the frontend's
Android/iOS build targets — see renar-frontend's `pyproject.toml`
dependency-group comment for the identical problem with
`uvicorn[standard]`'s native extras. SSE is a plain streamed HTTP `GET`,
so the client can use `httpx`, a dependency it already ships everywhere.

**Why in-memory, single-worker:** same tradeoff already made for the
anti-abuse rate-limit counters (see "In-memory counters, persisted
permabans" above) — a registry keyed by `user_id` living in this
process's memory doesn't see connections held by other workers. Move to
Redis pub/sub if the backend ever runs with more than one worker.

**Not a general data-sync channel:** this only covers the account-settings
fields explicitly wired to call `publish()` — not watch status, library
changes, comments, or notifications. Those still rely on each client
re-fetching on its own (poll on view load), a separate and larger problem
tracked in `TODO.md`.

### CORS restricted to browser origins; the app itself is unaffected

`CORS_ORIGINS` only needs to list origins of browser-based clients (a
hypothetical web admin, a future web build). The Flet desktop/mobile app
is not a browser and does not send preflight requests, so it's never
blocked by this setting regardless of what's configured.

**Why documented here:** this is a common point of confusion — adding a
new client is often assumed to require a CORS change when it doesn't,
unless that client happens to run inside a browser.

### Referrer-Policy: `same-origin` on the admin panel, `no-referrer` elsewhere

The JSON API sends `Referrer-Policy: no-referrer`, but pages under
`ADMIN_PATH` send `same-origin` instead.

**Why:** per the Fetch spec, the `Origin` header on non-GET non-CORS
requests follows the page's referrer policy — under `no-referrer`,
browsers send `Origin: null` even on same-origin form POSTs. The
`OriginCheckMiddleware` (CSRF defense-in-depth) rightly rejects `null`
(it's what sandboxed attacker iframes send), so a blanket `no-referrer`
made every POST button in the admin panel answer 403 "Origin not
allowed". `same-origin` still keeps the referrer from leaking off-site
while letting the panel's own forms carry a real `Origin`.

### `GET /` exposes `app.version` unauthenticated, no admin role for it

`{"status": "ok", "message": "Connection to Renar OK", "version":
app.version}` is served with no auth, doubling as both the reachability
check (e.g. a phone confirming a LAN server address) and the version
source the frontend's Profile → About screen reads.

**Why:** a version number isn't sensitive, so gating it behind a new
per-user admin role on `User` would be schema/auth churn for no security
benefit — the existing HTTP-Basic `/admin` panel already covers real
admin needs and isn't tied to user accounts at all.

### `password_changed_at` + `iat_ts`: password change invalidates prior tokens

`users.password_changed_at` is stamped on every password change — self-service
(`POST /auth/change_password`) and admin reset. `get_current_user` rejects any
bearer token whose issuance time predates this value, so a leaked/stolen token
stops working the instant the password it was minted under is replaced, rather
than surviving for the rest of its configured expiry window.

A sign-in still going on when the password changes is ended too (2026-12-25):
`sign_in.finish` locks the account's row, answers 401 if its password hash is no
longer the one that was checked, and makes the token before it lets go of the
row; a password change locks the same row before it takes its own date.

**Why a custom `iat_ts` claim, not the standard `iat`:** JWT's `iat` is a
registered claim that PyJWT floors to whole-second Unix time. A password change
that happens within the same wall-clock second as a token issuance would make
`iat == password_changed_at` — the comparison `iat < changed_at` would be `False`
and the old token would survive. `iat_ts` carries the same instant as a plain
Python `float` (microsecond precision via `datetime.timestamp()`), so the
comparison is always exact regardless of timing. `iat` is still included in the
payload for RFC 7519 compatibility; `iat_ts` is the value `get_current_user`
actually checks.

**Why `POST /auth/change_password` returns a fresh `Token` instead of 204:**
since the request is itself authenticated with a token that the new
`password_changed_at` just invalidated, the caller's own session would end on
their very next request if no new token were handed back. Returning a fresh one
keeps the caller's session live without a separate login round-trip.

**Why `NULL` on `password_changed_at` means "no cutoff":** existing accounts
never had the column before migration `c1d4e7f2a9b6` ran, so `NULL` is
deliberately treated as "never changed" — no cutoff to enforce. A token issued
before the migration has no `iat_ts` claim (`payload.get("iat_ts")` returns
`None`), which `get_current_user` treats as "pre-dates any stored
`password_changed_at`" and rejects — the safe default when the claim is absent.

### `list_media`'s `order_by=last_watched`: watch activity only, opt-in

`library_entries.last_watched_at` is stamped only by genuine watch
activity — an episode marked/unmarked watched (`_sync_progress`), a
rewatch (film or episode, `rewatch`), coarse progress edits
(`episodes_watched`/`current_season`/`current_episode` via the PATCH), or
a status change *into* `watching`/`completed`. It is deliberately **not**
touched by favorite, rating, notes, url, or any other PATCH field, and
it's a separate column from `updated_at` (which still bumps on any of
those).

`list_media` only orders by it when the caller passes
`order_by=last_watched`; the default stays `updated_at desc`. Home's
"continue watching" preview passes the new param; Library's own
browsing/filtering does not, so its existing "most recently touched at
all" order is unaffected.

**Why status → `watching` counts as watch activity:** a show flipped to
`watching` with zero episodes marked yet is exactly the case where the
user most wants it to surface on Home right away — the alternative is it
sitting invisible at the bottom of the list (see nulls below) until they
separately track down the title and mark an episode. Same reasoning
covers status → `completed` for a film: films have no episode rows at
all, so "I watched this" for a film *is* that status change and nothing
else — without this rule films could never appear in the ordering.

**Ties/nulls:** an entry with no watch activity at all sorts after
every entry that has some, and ties break on the newest entry
(`LibraryEntry.id desc`), so equal rows never come back in whatever order
the database happens to return them. No explicit "stale" cutoff or
demotion exists. A show marked `watching` and never touched again just
sits at whatever position its (frozen) `last_watched_at` earns it, sliding
down as other entries get newer activity, until it eventually falls off
Home's capped preview (still reachable via "See full library"). No
TTL-based auto-revert to `want_to_watch` — deliberately deferred, since
"abandoned" has no obvious universal cutoff (movies never get a second
episode event; a slow-burn show might get one every few months by design)
and inventing one is a product decision, not a bug fix.

**Migration `b7f3d0a91c4e`** backfilled existing `watching`/`completed`
rows from each item's latest `episode_watches.watched_at` (falling back
to `updated_at`) specifically so this rollout didn't make every
pre-existing in-progress show read as "never watched" and vanish from
the ordering until the user happened to watch something new.

**Imports stamp it from the real history:** the TV Time and Renar-export
imports write every watch with its real date but never set
`last_watched_at`, so a whole imported library sorted as "never watched",
in an arbitrary tie order: Home showed the same rows whatever the user
watched, and the old top vanished into that tie instead of moving to #2.
Both imports now end with `catalog/watch_next.py`'s
`restamp_last_watched`: each `watching`/`completed` entry gets the latest
of its `episode_watches`/`watch_events` dates, only when that is newer
than its stamp (a newer in-app status change stays). Migration
`f3a9c6e2b8d1` ran the same rule over existing data. Entries imported as
"watching" with nothing watched keep no stamp and sort last.

The Rust server (since 0.35.0) does it for every status, because a dropped
series was watched too, and without a stamp its days were missing from the
diary's calendar and the streak. Its migration `0007_watch_days` does the same
for what was imported before. Only the event of a planned film or book doesn't
count, since it may hold just a grade. What reads the stamp to skip entries
takes an empty one as "not known", never as "not watched".

**Fully caught-up shows are excluded, live, not via the `status` column:**
`order_by=last_watched` additionally drops any `tv_show` where every
aired episode has been watched — `has_unwatched_aired_episode()`
(`catalog/watch_next.py`) is a correlated `EXISTS` against `Episode`/
`EpisodeWatch` checked at query time, not a stored flag. A cached
`LibraryEntry.status` of `watching` only changes on a write (a watch
event, a manual status edit); it says nothing about whether a new
episode aired since the user last opened the app, so a boolean column
would go stale the moment time passes without the user doing anything.
The clause is guarded by `has_known_aired_episode()` so a show with
zero synced `Episode` rows (season data never pulled) is never excluded
for lack of evidence, and films — which have no `Episode` concept at all
— are never subject to the rule regardless of their own data.

**Order: last watched, then new episodes, then recency:** #1 is the entry
the user watched last (`last_watched_at`). Then every started show with a
new episode, meaning an unwatched one that aired after the user's last
watch of that show (`newest_new_episode_aired()`), newest air date first.
Then the rest by last watch, and last the entries never watched. With no
new episodes anywhere, watching something moves the old #1 to #2. The
query orders by recency in SQL (`watch_next_order()`) and
`rank_watch_next()` re-ranks in Python, since "the first row is exempt"
can't be one ORDER BY key; it runs over the whole list (one user's
in-progress shows, never large) before `offset`/`limit`, so pages never
overlap or skip. An old backlog episode (aired *before* the user's last
watch of that show) isn't news and doesn't move it.

**Never-started entries get no boost (2026-11-23):** a show imported as
"watching" with nothing watched has no `last_watched_at`, and under the
first version of this rule every one of its episodes counted as new. That
filled every slot after #1 with old shows the user never started, so Home
showed the same rows whatever they watched and the previous #1 vanished
below them. Now "new" needs a last watch to be newer than, and a
never-started entry sorts last.

### A season is finished only when nothing after it is announced

`sync_show_episodes` (`tmdb/tmdb_store.py`) skips a season whose last known
episode has aired, so a synced show costs no TMDB calls. That alone made the
skip permanent too early: TMDB often adds a season's episodes a few at a
time, and between two of them the season looked finished, so the next
episode never reached the catalog. Found in the dev database: American Dad!
had S22E11 while TMDB announced E13, Detective Conan E1208 of 1213. Such a
show stayed "caught up" and never came back to Home.

The season is now fetched again when the stored details payload names a
later episode of it as last aired or next to air (`_announced_episodes`).

- **Highest number, not exact match:** TMDB renumbers some seasons (Tokyo
  Ghoul's details say S4E12, its season lists 13-24). Looking for the exact
  row would refetch those forever.
- **A season page older than the announcement is stale**, whatever its age
  (`cached_tmdb`'s `newer_than`), or the new episode would wait out the
  24-hour cache. A page fetched after it isn't refetched, so a season that
  really lacks the episode costs one call per details refresh, not one per
  request.
- **`check_new_episodes` syncs the seasons it finds behind**
  (`sync_announced_seasons`), so the notification and Home agree in the same
  pass instead of waiting for the separate history job.
- **An old copy isn't an answer:** when TMDB is silent and a season comes from a copy that is out of date, the series
  counts as known in part only, so what waits for it (`late_seasons`) tries again.
- **Episode inserts use a savepoint each:** that check and the history job
  start together and can insert the same row.

### Nested `EXISTS` correlation needs every outer level named explicitly

`_unwatched_aired_conditions()`'s inner `EXISTS` (the `EpisodeWatch`
check above) sits two query levels down from the `LibraryEntry` row it
needs to match: the outer `EXISTS` correlates `Episode` to `LibraryEntry`,
and this inner one correlates `EpisodeWatch` to that same `LibraryEntry`
*and* to the outer `Episode`. SQLAlchemy's auto-correlation only reaches
the immediately enclosing query by default — one level, not two — so a
bare `~exists().where(EpisodeWatch.media_item_id == LibraryEntry.id, ...)`
silently emitted `FROM episode_watches, media_items`, treating
`media_items` as a fresh, uncorrelated table instead of the specific outer
row. That turned "has *this* item's episode been watched" into "has *any*
item's same season/episode number been watched by anyone" — in a large
library that matched almost everywhere, so nearly every in-progress show
was wrongly excluded as "fully caught up" and vanished from Home.

**Fix:** `.correlate(LibraryEntry, Episode)` on the inner `exists()`,
naming both outer levels explicitly. Passing only `LibraryEntry` isn't
enough either — that stops SQLAlchemy's *automatic* correlation of
`Episode` too, reintroducing the same bug one level up (`FROM
episode_watches, episodes` instead of matching the outer `Episode`).
General lesson for this codebase: any `EXISTS`/`exists()` nested inside
another correlated subquery needs `.correlate(...)` listing every outer
table it references, not just the nearest one — silent, uncorrelated SQL
produces no error and no wrong-looking query when inspected casually
(`str(query)` still looks plausible), only a wrong row count.

### Library entries refuse fields of another media type

`PATCH /media/{id}` blanket-`setattr`s whatever fields the caller sends
(see `LibraryEntryUpdate`) — nothing in the schema knows which item it's
being applied to, so it can't tell "an int ≥ 0" from "an int ≥ 0 that
doesn't apply to this item's media type". `episodes_watched`,
`current_season`, `current_episode` are TV-show-only concepts sitting on
the same shared `library_entries` row a film uses (see "Titles vs.
library entries" above) — the DB schema doesn't stop a film row from
having them written.

**Why the endpoint, not the schema:** only `update_media` has both the
incoming fields and the target item's actual `media_type` (via
`item.media_type`, the `title_ref` passthrough) at the same time. It now
422s if any of those three fields are present in the request and the
item is a film.

**Why this exists:** the frontend's home-view hero card had a bug where
tapping "mark watched" on a film sent `{"episodes_watched": eps}` instead
of `{"status": "completed"}` — the request succeeded and silently wrote
a meaningless `episodes_watched` count onto a film forever, with no
error surfaced anywhere. This guard doesn't fix that specific caller (the
frontend bug is fixed separately) but stops the same class of bug —
wrong caller sends a type-inapplicable field — from silently corrupting
data again, including once more media types (e.g. books) exist and bring
their own type-only fields.

Since books came back (item 72) the rule is one table,
`_TYPE_ONLY_FIELDS` in `routers/_media_fields.py`, applied on create and on
update: the episode fields only on a show, `pages_read`, `edition_pages`,
`openlibrary_work_id`, `page_count` and `authors` only on a book, and
`tmdb_id` never on a book. The message stays "`<fields>` not applicable to
a <film | TV show | book>".

The episode endpoints follow the same rule: marking an episode (single or
bulk) or setting its still answers 422 on a film, and a negative season or
episode is 422 everywhere. Unmarking stays open on a film, so rows written
before the check can be removed.

### Writes to one entry's episodes take turns

The episode endpoints lock the library entry's row (`_lock_entry`) before
they read its watches, after the TMDB sync (which commits). Two requests at
once (a double tap, two quick toggles) used to insert the same watch twice
(a 500), or each count the watches without the other's. An entry deleted
meanwhile answers 404. A PATCH takes the lock after its relink (a book's guessed edition commits),
before it reads the watches; a rewatch and a season grade take it before
their reads too, so a concurrent unmark or delete waits for them or is seen as gone.

### A row deleted by a concurrent request answers 404, never 500

Two requests on one row (a double tap, two tabs) can race: one deletes the
row between the other's read and its write. SQLAlchemy raises
`StaleDataError` when an UPDATE matches no row, and `main.py` answers it with
404 `{"detail": "Not found"}`, logged at INFO. That is the answer the same
request gets had the row been gone before it read it, so the app needs no
new case. An update of a list, a notification, a review or a season grade
that lost the race answers 404.

A DELETE that loses the race is not raised: no version column is mapped, so
SQLAlchemy only warns when a delete matches no row, and the route answers
204 as it always did. "Already gone" is the success of an idempotent delete
such as unfollow, which never looked the row up first. Routes that look the
row up first (a comment, a review, a notification) answer 404 when it is
already gone, and 204 when it goes during the request. A saved season grade
that races a clear answers 404 too; the client's retry inserts it afresh.

A row deleted between a write's commit and the re-read of the row it returns answers 404 as well. SQLAlchemy 2
raises a plain `InvalidRequestError` (not `ObjectDeletedError`) for that, so `routers/_row_refresh.py`'s
`refresh_or_404` looks the row up to tell a deleted row from any other failure, which is re-raised. A
foreign key refusing a row whose target was deleted meanwhile (a follow of a user deleted in between) is
404 too, by `is_foreign_key_violation`: the same answer as a target gone before the request read it.

### `GET /diary`: one dated row per watched episode or film, built at read time

The diary is a union of what already exists: `episode_watches` rows (one
per watched episode, dated by `watched_at`) and finished films and books
(dated by `last_watched_at`). It is paged (`page`, `page_size` up to 100),
filterable by `type` (`film`, `episode` or `book`) and by a day range (`from` and
`to`, inclusive), newest first.

**The day range follows the caller's clock.** `from`/`to` are UTC days by
default; `utc_offset` (minutes east of UTC, -840 to 840) moves the midnight
they are cut at. The app lists entries under the viewer's local day, so it
sends its own offset. Without it a watch at 00:30 local time in UTC+2 (22:30
UTC the day before) was listed under one day and filtered as another.
Offsets, not a time zone name, because the device's offset is all the
client knows on every platform. `utc_offset` is the offset at the midnight
that opens `from`, and `utc_offset_to` the one at the midnight that closes
`to`, so a range crossing a daylight-saving change is exact at both ends.

**Why no diary table:** every fact in it is already stored once. A table
would be a second copy to keep in step on every watch, unwatch, import and
account deletion.

**Rewatches appear once.** A rewatched film moves to its latest watch date,
because a film has one `last_watched_at`. A rewatched episode stays at the
date it was first watched: `episode_watches` holds one row per episode and
a rewatch doesn't change it. Listing each rewatch as its own entry would
need the per-event `WatchEvent` rows joined in, which this endpoint does
not do.

### Season grades: only for a fully watched season, stored per season

`season_ratings` holds one grade (1-100) per (library entry, season).
`PUT /media/{id}/seasons/{season}/rating` answers 409 unless every aired
episode of that season in the catalog is watched, and 422 for a film.
`GET /media/{id}/episodes` returns `season_ratings` and
`completed_seasons`, and the episode write endpoints return
`season_completed` when the write just finished a season, so the app can
offer the grade at that moment.

Those endpoints first make sure the season is in the episode catalog
(`ensure_seasons_synced`), since a show added moments ago has no rows yet.
Only seasons 1 to the show's `total_seasons` count as missing: that is all
`sync_show_episodes` fetches, so specials (season 0) or a stray season
number would otherwise start a TMDB sync on every episode toggle.

**Why gate on completion:** a season grade is a verdict on the whole
season. Allowing it earlier would mix "so far" opinions with final ones in
any later average.

**Why a season with no catalog episodes is never complete:** with no
episode list there is nothing to compare against, and "zero of zero
watched" would let any season number be graded.

**The catalog is synced on demand.** The episode catalog is otherwise
filled by the Upcoming feed and the notifier job, so a show added moments
ago has no rows and none of its seasons could count as complete.
`tmdb_store.ensure_seasons_synced` runs before every completion check (the
episode writes, the episode list, the season grade): one indexed read when
the season's rows exist, a TMDB sync bounded to 3 seconds when they don't.
If TMDB is down the write still succeeds and the season completes on a
later call.

**Why the grade stays when an episode is unwatched later:** the user gave
it on a complete season; deleting it on an accidental untick would lose
their input. Changing it needs the season complete again; clearing it is
always allowed.

The grade is personal. There is no community season average yet (a
follow-up in `TODO.md`). Grades travel in the `.renar` export and import;
on import an existing grade wins and a malformed row is skipped and
logged.

### `GET /media/episode-ratings/show`: every episode's community average in one call

Returns the Renar average and vote count for every rated episode of a
show, keyed by season and episode. The app's whole-show grade grid needs
all seasons at once; the per-season endpoint would mean one request per
season.

### `POST /media/ratings/batch` alongside the existing single-title `GET /media/ratings`

Explore's result grid (renar-frontend) needs a Renar community rating per
card, up to a page's worth of titles (~20-40) at once — calling the
existing single-title `GET /media/ratings` once per card would mean that
many round trips on every grid paint. The batch endpoint takes a list of
Renar `title_ids` (`RatingsBatchRequest`, capped at 100) and returns
`{title_id: {average, count}}` for every id that has at least one rating,
read from the trigger-maintained `Title.rating_sum`/`rating_count` columns
in one query instead of N separate lookups. A merged title's old id
answers under the id it was asked by.

**Why not replace the single-title endpoint:** the title detail page only
ever needs one title's rating (and sometimes resolves by `title` text, not
`tmdb_id`, for titles with no TMDB match) — a batch shape would be pure
overhead there. Kept as two endpoints rather than bending one to cover
both shapes.

### Rewatch history is exposed per-event, backed by the existing `WatchEvent` rows — no new table

`rewatch_count` was already derived by counting `WatchEvent` rows for a
given (item, season, episode); each rewatch was already its own row, the
count just hadn't been exposed individually. `GET /media/{id}/rewatch-
events` (`routers/media.py`) lists them newest-first (`id`, `watched_at`)
and `DELETE /media/{id}/rewatch-events/{event_id}` removes one specific
row. Neither it nor a rewatch or its undo re-runs `_sync_progress`: they
change no watched episode, and on a show with typed-in progress (no
per-episode rows) the recount reset it to 0. No schema change was needed — this is purely two new read/
delete views onto data that already existed.

**Why:** the frontend's rewatch control could previously only undo the
*latest* rewatch (`POST .../undo-rewatch`), so correcting a rewatch logged
by mistake earlier in the history meant undoing everything after it too.
Since each rewatch was already a distinct row, exposing per-event list/
delete was a thin addition rather than a new feature needing new storage.

### Countdown-pill colors are per-tier (`countdown_colors` JSONB), replacing one flat `upcoming_countdown_color`

The Upcoming screen's countdown pill previously had a single premium
override color applied uniformly across the "urgent" and "soon" tiers,
with "later"/"past" permanently the theme's neutral color. `User.
countdown_colors` (migration `a4d8e1f39c62`, following `e2c8a4f1d936`
which had first added the single-color field) is now a JSONB map keyed by
`COUNTDOWN_TIERS` (`"urgent"`, `"soon"`, `"later"`, `"past"` —
`models.py`), same shape and same per-key patch/merge semantics as the
existing `status_colors`. Missing keys fall back to the theme's default
for that tier.

**Why:** there's no principled reason "later"/"past" should be
permanently unstylable when every other tier and every other premium
color surface (status colors, home progress colors) already lets the user
pick per-slot — the JSONB-map-of-independently-settable-values shape
`status_colors` established was the direct fit, not a new pattern.

## Privacy and moderation

### Notes and personal links are owner-only

`GET /users/{id}/media` returns another user's entries with `notes` and
`url` set to `null`; the owner gets both. The rule lives in one place,
`schemas.redact_for` (fields in `OWNER_ONLY_ENTRY_FIELDS`), so any future
endpoint that hands out someone else's entry reuses it.

**Why:** the app labels the field just "Notes" and nothing tells the user
others can read it; in a tracker people expect notes to be private, and
GDPR art. 25 asks for privacy by default. The legal review of 2026-11-21
found other users could read them. The feed (`FeedEntryOut`) never carried
either field.

### Sign-up records Terms acceptance and the minimum age with one checkbox

`POST /auth/register` refuses an account (422) unless `accepts_terms` is
true, and stores `users.terms_accepted_at`. The check runs before Turnstile,
so a refused request doesn't spend a token.

**Why:** the Terms say you accept them by ticking the box and set 14 as the
minimum age (LOPDGDD art. 7); without a stored timestamp there's no record
that anyone accepted. Older app builds don't send the field and are refused
on purpose: they can't show the Terms. Accounts from before the box keep a
null timestamp; no Terms version is stored until there is more than one.

### Every moderation action records a decision and e-mails the reasons

Each admin action that removes content or restricts an account (delete a
comment or review, ban, close an account, change a username or withdraw
review rights as a measure) and each dismissed report (on a comment, a
review or a profile) writes one
`moderation_decisions` row through `moderation/decisions.py`, then e-mails
the statement of reasons to the user and the outcome to every reporter, in
their app language (`moderation/texts.py`). The admin must pick a reason
from the Terms' acceptable-use rules; a dismissal's reason is always "no
breach". Actions that can also be routine work (a username typo, an
account deleted on request, review rights removed) offer "Not a moderation
measure", which records nothing. The send result is stored on the row; the
Decisions page shows it and can send a failed one again. A row still
"pending" that this process isn't sending lost its e-mail to a restart or a
crash: the page says "Not confirmed" and offers the same button. Which ones
are being sent is kept in memory, like the background tasks themselves; only
the process that queued a send can finish it.

**Why:** the Terms promise what DSA art. 16(5), 17 and 20 require: a
statement of reasons, whether it followed a report, that no automated means
were used, and 6 months to contest. Recording before deleting means the row
exists even if the e-mail or the deletion fails. A rename is the exception:
it and its decision commit together, after every check, so a refused edit
leaves no decision about a change that never happened. The e-mail goes out as a
background task so a slow mail server never blocks the admin page; the
recipient's address is read before the account can disappear. The row keeps
only the removed text cut to 300 characters (the statement quotes it) and a
username snapshot, since `user_id` goes null when the account is deleted
(registered in `tests/test_normalization.py` as a snapshot, not a copy).
`target_id` has no foreign key on purpose: the measure deletes the comment
or review it names. A
lasting measure (a ban, withdrawn review rights) stays open until lifted;
the `account_purge` task deletes a decision 183 days after its measure ends,
the privacy policy's "up to 6 months after". Action and reason are enums,
and the action implies the target type, so no target-type column (BCNF).
The Brevo call moved to `users/mailer.py`, shared with the confirmation
codes, so only one module knows the mail API.

### Released usernames are forgotten after the cooldown

The `account_purge` task also deletes `released_usernames` rows older than
the current `username_cooldown_days`.

**Why:** the rows exist only to block re-registration during the cooldown;
keeping them forever kept deleted accounts' usernames forever, against the
privacy policy's retention promise. Raising the cooldown later can't bring
back rows already deleted, which is accepted.

### A name given up by renaming is kept for who had it (decided 2026-12-27)

In the Rust server a new name writes the old one to `released_usernames`, as deleting the account does, with the account's
number (`user_id`, empty for a deleted account). Nobody else can have it for `username_cooldown_days`, so nobody can
pass for who had it until then; the account itself may take it back at any moment, and its row goes then. Another spelling
of the same name releases nothing. Each account keeps its last five names at most, or one person could hold any number of
names by changing theirs again and again.

### Server logs are kept 30 days, by date

Both log files use `TimedRotatingFileHandler` (midnight UTC, 30 backups),
and launching a self-update deletes `self-update-*.log` files older than 30
days.

**Why:** size-based rotation kept an IP address or username for weeks when
traffic was quiet and hours when busy, so the privacy policy couldn't state
a period (GDPR art. 13 asks for one).

## Dev server

### Nothing may depend on the launch directory

`.env` lookup, `MEDIA_DIR`, and uvicorn's `reload_dirs` are all anchored
to the repo root (derived from `__file__`), never to the CWD. A relative
`MEDIA_DIR` in `.env` means "relative to the repo root".

**Why:** each of these silently degraded when `be` was launched from
another directory — hot-reload watched a nonexistent `src`, settings fell
back to defaults, media landed in a stray folder. None of them errored;
they just behaved differently depending on where the command was typed.

### An import file is hostile input

`users/import_limits.py` caps what an uploaded archive may unpack to (read
from its headers before extracting), how many rewatches a cell or a file may
ask for, and season/episode numbers. An archive naming a file twice is
refused: every copy gets unpacked. One listing over 50,000 entries isn't opened. Only the members an importer reads are
extracted, and every profile value goes through the schema
`PATCH /auth/profile` uses: what that would refuse is skipped. A value the
database's own checks refuse (a rating outside 1-100, a follow of oneself) is
left out, and so is a row of the wrong shape; each section of the import logs
how many rows it left out and why, in one line.

**Why:** a few KB can unpack to terabytes or list millions of empty files (each costs
the parser hundreds of bytes), one CSV cell can ask for billions
of rows, and a stored value the API would refuse makes every later
`/auth/me` fail.

### An import has a most of everything, also of time (decided 2026-12-28)

A file may have 100,000 titles and 20,000 comments (`api/transfers/src/limits.rs`). One with more fails before anything
of it is written, and the status of the import says why. An import ends after 6 hours, says so, and keeps what it had
imported by then, each entry [as right as at the end of a whole one](#each-step-of-an-import-leaves-what-it-writes-right-decided-2026-12-28). Comments are written 200
at a time, so none holds its transaction for long and a failure keeps the earlier ones.

After three questions in a row that a catalogue doesn't answer, an import asks it nothing more (`silence.rs`): each
unanswered one takes many seconds, and there may be thousands. The titles come in with the names in the file, and the daily
match finds them later. "No such title" is an answer. TMDB's pictures come from another place than its answers, so they
have a count of their own, and a picture is asked for again as any other question is. The first one that failed ended all the
others, and so did the first edition of a book.

**Why:** a file within the limits of its bytes could hold millions of short rows, and one with a silent TMDB kept its
place among the running imports for days. The numbers are far above what anyone has.

A watch or a change of status dated in the future, by more than the five minutes the API allows, counts as one without a
date. It would keep its title on top of Home until that day.

### Each step of an import leaves what it writes right (decided 2026-12-28)

The row of an entry, its watches, the count of its episodes, where its owner is, its status and the date of its last watch
are written in one transaction (`renar/library/settling.rs`, `progress.rs`). So are the status of a film of TV Time's and
its watch. Only the order of the lists waits for the end: what was watched is put before what is planned then.

**Why:** the count and the status used to be put right after the last row. A restart, a row the database refused or a ban
left series at 0 episodes watched, and the next import of the same file found nothing new in them and passed them by.

A file that is imported again mends such entries: those whose count is below the number of episodes marked, and finished
series that go on. Three things stay as they are:

- A count above the number of episodes marked: its owner typed it in. (An import doesn't take such a count from a file.)
- The status, when it isn't the one in the file: its owner chose it since. Only the count and the place are mended then.
- A finished series that waits for its seasons to be marked.

When the file brings a new episode, the count becomes the number of those marked, as it does when its owner marks one
more. The dates of last watch of all the account's entries are looked at again however an import ends, also for a banned
account.

### An uploaded 7z is read in a process of its own

`users/archive_reader.py` starts `users/archive_worker.py` for each read, with
512 MiB of memory and 60 s of CPU (`setrlimit`; on Windows, development only, just
the 60 s), one at a time. A worker that runs into a limit dies and the upload is
refused. A shutdown ends the running ones and starts no more, so an upload never
holds up an update's restart.

**Why:** py7zr trusts what an archive says of itself. Its Deflate decoder
ignores the size it is asked for (799 bytes took 1.3 GB), a listing may repeat a
property for hours, and a size may come out negative. Checking each of those from
outside means parsing the format a second time; a process limit covers them all.

**Why 512 MiB and one at a time:** the prod server has 1 GB of memory, and the
server process holds the upload too. A worker holds the upload (up to 200 MiB) and
the files read from it (up to 64 MiB), and writes them out a piece at a time
rather than building the answer in memory first: 300 MiB was measured for a
169 MiB upload read for 56 MiB, about 340 MiB at the limits. Two at 1 GB each,
as before, could have taken the server down.

What comes out is parsed in the server, where each value weighs far more than its
bytes: the JSON files' values and the CSV files' cells are counted first, and only
the CSV columns the importer uses are kept (`users/tvtime_export.py`). A zip
may only be stored or deflated: for bzip2 and LZMA `zipfile` ignores the declared
size.

### A data export holds everything the owner made

The export is one JSON file per area (profile, library, comments, social,
lists, reviews, activity) plus the uploaded images' bytes, and no secret.
The re-import reads only the files it can restore.

**File lifetime (decided 2026-12-15):** a failed build removes its file at
once (`export_queue._record_failure`), whether it failed before writing, after
writing, or as a re-request after an expired export. The purge removes failed
jobs too, one window after they were queued (the window a ready export is kept
for), with their files. A download opens the file in its handler and
streams that handle (`routers/export.py`), so a purge after the readiness check
answers 404; `FileResponse` is not used because it opens the path again later.
Downloads therefore do not support HTTP range requests.

**A file without its job** (decided 2026-12-28) can only be of an account that was deleted when the server stopped, or one
that the disk refused to delete. The Rust server's `export_cleanup` deletes those (`exporting/leftovers.rs`), once they are
an hour old: the job is written before its file is made, but an account deleted meanwhile takes the job along, and the
export then deletes its file itself.

### Export format 3: titles by neutral source and ref, older exports refused (decided 2026-12-10)

Format 3 (2026-12-20) is format 2 with a watch's `place` replaced by `screen` and a `provider_id` that stands on its
own; format 2 is refused like every older one.

A Renar title id only means something on the server that issued it, and the
prod database is wiped at 1.0, so an export naming titles by Renar id could
never be imported again. The export names titles by a neutral pair instead,
so no supplier's name is needed to read it.

- Every title reference in every export file is `{"source", "ref", "title",
  "year"}`. `source` is `films`, `series` or `books`; `ref` is the supplier's
  id as text (TMDB id for films and series, Open Library work id for books),
  or `null` for a manual title, which the importer matches by name. Episode
  comments add `season` and `episode`. Editions are `{"source": "editions",
  "ref": <Open Library edition id>, "isbn_13"}`; authors are `{"source":
  "authors", "ref", "name"}`. A book entry's chosen-by value is the top-level
  `edition_source`.
- A series with a number at TheTVDB also has it as `other_ref` (text, since 2026-12-28, Rust server only), so that one
  TMDB doesn't know is found by it and not by its name. It is left out where there is none, and an importer that doesn't
  know it passes it over, so the version stays 3 and older files are read as before.
- A row is found by its numbers first. A name leads only to an entry that no other row of the file is about: the entries
  that numbers lead to are set aside before the first row goes in, and one that a row went into is taken. Of several of a
  name, one without any number comes first, then one that has only TheTVDB's. A row with a number leaves an entry of its
  name to a row of the same file that has none.
- `manifest.json` opens the archive: `{"format": "renar-export", "version": 3,
  "exported_at": "<ISO time>"}`.
- The importer reads only that format. An archive without the manifest, or
  with another version (1, 2, a text or a float version), is refused: the
  upload answers 422 with "This export is from an older version of Renar and
  can't be imported" (`routers/imports.py` asks the importer's `refusal`), and
  a run started anyway fails with the same text. There is no reader for old
  exports at all: no users exist before 1.0.
- A row whose `source` is unknown is dropped and counted as before; a `ref`
  that isn't an id of its kind is ignored and the title is matched by name.
  Only the archive-level manifest refuses a whole file.
- The TV Time export and importer keep their own format.
- Still names a supplier: an uploaded image picked from TMDB's alternates is
  written with its source address (`image.source_url`), which holds the
  supplier's host. That is the image's own address, not a title reference.

### A Renar export brings back everything its owner made

Owner decision (2026-12-23): besides the library, comments, follows and
blocks, an import restores reviews and lists, each entry's link and the date it
was added, the date of a block, a chosen edition, and the pictures (avatar,
background, custom posters, backdrops, episode stills). Not read back:
`activity.json` and the followers (other people's actions and the server's own
records), `badges.json` (the badges and the daily streak are exported to keep, but
a file can be edited, so it can't give anyone a badge), and the account's name, e-mail, premium and verification.

- **An import may do only what the API lets the account do.** Reviews need the
  reviewer whitelist, a list stops at `MAX_ITEMS_PER_LIST`, and posters,
  backdrops, stills and the background need premium. What is refused is counted
  (`*_skipped` in the summary), so importing the same file again after
  subscribing brings the rest.
- **Nothing already there is changed**, so a second import adds nothing: a
  review, link or picture the account has stays. A list goes into the account's
  list of the same name (the one made at the same moment, when several share the
  name) and its missing titles go after those there.
- **Dates come from the file** (`created_at` of entries, lists, reviews and
  blocks) unless they are still to come or unreadable; then they are the
  import's. They are the owner's word, so nothing that rewards being early may
  trust an imported one.
- **A picture is a file of the archive or a catalog address, nothing else**
  (`users/renar_import_pictures.py`): `images/<64 hex>.jpg`, decoded, scaled and
  stored like an upload; or a TMDB address the artwork picker could have
  produced, downloaded again. No other address is ever fetched. Pictures come
  last and in batches, so a refused or slow archive loses only them.

### Snapshot at add

A library entry keeps two numbers from the moment it is made
(`catalog/entry_snapshot.py`): how many entries its title already had on Renar,
and how many votes it had on TMDB. The planned Visionary badge needs both: the
first says who came early, the second keeps out titles already famous elsewhere.

- **Stored, not worked out later:** TMDB keeps no history, and `created_at` can
  come from an imported file. An import stores the numbers of its own moment.
- **The title is locked while they are counted**, so two people adding it at once
  don't both count zero. They are counted in `title_trackers`, a row a title that triggers of
  `media_items` keep (since 2026-12-27): counting the entries of a title that 200,000 people
  have took 64 to 128 ms, with that title locked, so its next adds queued. Nothing is asked of TMDB under the lock: the votes are
  read from `titles.tmdb_vote_count`, which every details sync refreshes.
- **NULL is unknown, not zero:** entries from before 2026-12-23, books, and titles
  TMDB doesn't have or hasn't answered for. Nothing backfills entries; the
  migration does fill the titles' own count from TMDB's stored details.

### Finished import progress leaves memory after 10 minutes

Each importer keeps `{user_id: progress}` in memory so a status poll during
a run needs no database read. `users/import_progress.py` stamps an entry
when its run finishes and drops it once it is 10 minutes old, the next time
that importer starts a run: the Renar importer (`users/renar_import.py`) prunes
its own dict in `start_job`, and the TV Time importer prunes its own. A finished
entry therefore stays in memory until its own importer starts again, and an
import of the other kind does not drop it. `GET /import/status` then answers
from the durable `ImportJob` row with the same outcome.

**Why prune on job start, not on a timer:** the dict only grows when a job
starts, so that is the one moment pruning is needed; no background task to
start, stop and test.

**Why 10 minutes:** much longer than any client's polling interval, so the
poll that sees "finished" and the few after it are still served from
memory.

### `timeout_graceful_shutdown=5` prevents an indefinite Ctrl+C hang

uvicorn's `__main__.py:run()` passes `timeout_graceful_shutdown=5` to
`uvicorn.run()`. Without it, pressing `Ctrl+C` while any `/events` SSE
client was still connected caused uvicorn to print "Waiting for connections
to close" and block until every open SSE stream disconnected — which, by
design, never happens until the *client* side closes it. The practical
effect was that stopping the dev server required a second `Ctrl+C` (force
kill) every time a frontend session was open.

**Why 5 s, not 0:** a zero (or very short) timeout would preempt in-flight
non-streaming requests that started just before the signal — an HTTP upload
or a long TMDB fetch could be cut off mid-transaction. Five seconds is long
enough for any realistic non-SSE request to drain and short enough to be
imperceptible as a shutdown delay.

**Relationship to `_ShutdownCancellationSilencer`:** the silencer (see
"Shutdown/cancellation noise is silenced at the ASGI layer" below)
addresses the *traceback noise* that appears when uvicorn cancels open
connections; `timeout_graceful_shutdown` addresses whether the process
actually *exits* promptly. Both are needed: without the timeout the process
hangs; without the silencer, exiting after the timeout floods the log with
"Exception in ASGI application" tracebacks per torn-down SSE connection.

### Startup port probe + orphan watchdog (`_devserver.py`)

`be` refuses to start when something already listens on the port
(probing with `SO_EXCLUSIVEADDRUSE` on Windows and `SO_REUSEADDR`
elsewhere, where a plain bind would also fail on the TIME_WAIT sockets of
the server just stopped and break a restart), and the reload worker exits
when its reloader parent dies.

**Why:** uvicorn binds with `SO_REUSEADDR`, which on Windows lets a
second server bind the same port without an error — and a reload worker
whose parent was force-killed survives as exactly such a squatter. An
orphaned worker once answered every request on :8000 with day-old code
through any number of "restarts"; the two guards make that impossible
from both ends (a zombie can't be joined by a new server, and workers
can't outlive their reloader).

---

## Observability

### Console log lines are built for skimming; files stay plain

`logging_setup.ConsoleFormatter` formats the console handler only:
time of day, a 5-wide level (`INFO`, `WARN`, `ERROR`), the logger name
without the `renar_backend.` prefix in a 21-wide column, then the message.
On a terminal the level is coloured and a WARNING or worse colours its
whole message. The log files keep the full line (date, full level, full
logger name).

**Why two formats:** the console is read live by a person looking for the
few lines that matter; the files are searched with grep and read by tools,
where a date, a full logger name and no escape codes are what is wanted.

**Why colour only on a TTY and never with `NO_COLOR`:** escape codes in a
redirected console or a service manager's journal are noise.

### Crash/error visibility: a split local log file, not Sentry

`__main__.py`'s `_log_config()` writes a second rotating file,
`logs/renar-backend-errors.log`, containing only WARNING+ records (the same
records that land in the full `renar-backend.log`, just filtered) — including
unhandled-request-exception tracebacks, which propagate through uvicorn's
`uvicorn.error` logger into `uvicorn`'s handlers.

**Why not Sentry (or an equivalent hosted service):** evaluated and
explicitly declined. It would have covered the same gap (a production crash
failing silently) with more capability — dashboard, alerting, dedup/grouping
of repeat errors — but requires signing up for a third-party account, which
wasn't something to just go do unilaterally on the project owner's behalf.
The split-log approach needed zero new dependencies, zero new accounts, and
zero new infrastructure — a pure stdlib `logging` change.

**Trade-off accepted:** this is fully passive. Nothing pushes a notification
when a new error appears; the error log still has to be opened and checked.
Revisit Sentry/GlitchTip (self-hosted, Sentry-protocol-compatible) once
there's a deployed production environment and a decision to actually use a
hosted or self-hosted error-tracking account — see `TODO.md`'s
HTTPS-by-default entry for the matching "needs prod access" pattern.

---

## Package structure (Common Closure Principle)

### Splitting `routers/admin.py` into `routers/admin/`

The original `routers/admin.py` was a 126 KB, 3 039-line god-file. It was
split into a package with domain-cohesive submodules:

| submodule | responsibility |
|---|---|
| `_html.py` | CSS constants, chart helpers, shared HTML utilities |
| `dashboard.py` | landing page (service-tile grid) |
| `users.py` | user list/detail/library + all user-action POSTs |
| `analytics.py` | site-wide usage stats and per-endpoint caller breakdown |
| `moderation.py` | comment review/deletion and banned-IP management |
| `settings.py` | site settings read/write |
| `invites.py` | invite-code generation and lifecycle |

`__init__.py` aggregates the six sub-routers under `APIRouter(prefix=_P)`
and is the sole public surface; `main.py` still calls
`app.include_router(admin.router)` unchanged.

**CCP rationale:** each submodule corresponds to a feature that changes
independently. Editing invite logic never touches the chart helpers; adding
a new moderation action never touches settings. Intra-feature helpers
(render functions, CSS) co-locate with the routes that use them.

### Grouping flat root-level files into subpackages

The 22 peer files at `src/renar_backend/` were regrouped into five
domain subpackages. Files at the root that are cross-cutting
(`models.py`, `schemas.py`, `config.py`, `database.py`, `site_settings.py`,
`db_triggers.py`, `constants.py`) stay at root level.

| subpackage | moved files | closed over |
|---|---|---|
| `media/` | `storage.py`, `http_cache.py`, `image_service.py`, `image_cache.py`, `image_utils.py` | content-addressed store + in-memory TTL cache |
| `tmdb/` | `tmdb_http.py`, `tmdb_store.py` | TMDB HTTP client + persistent payload cache |
| `users/` | `auth.py`, `security.py`, `premium.py`, `usage.py`, `accounts.py` | auth, middleware, premium rules, account lifecycle |
| `social/` | `comment_threads.py`, `notifier.py` | comment tree traversal + background episode checker |
| `catalog/` | `titles.py` (since then also `title_merge.py`) | global Title resolution, merging and genre management |

**CCP rationale:** files within each group change together — a change to
the image store pipeline touches `storage`, `image_service` and
`image_cache` but never `tmdb_store` or `auth`. Grouping by what-changes-
together keeps diffs local to one package.

### Shutdown/cancellation noise is silenced at the ASGI layer, not with an `except Exception`

Ctrl+C'ing the server while a connection is open (notably `routers/events.py`'s
long-lived `/events` SSE stream) used to log a full multi-frame "Exception
in ASGI application" traceback per open connection, even though the
interrupt is expected and harmless.

**Why not just catch it where the stream is written:** `asyncio.CancelledError`
(and `anyio.WouldBlock`, its proximate cause here) are `BaseException`
subclasses, not `Exception` — they skip every `except Exception` in the
FastAPI/Starlette middleware stack, including Starlette's own
`ServerErrorMiddleware`, and land straight in uvicorn's `run_asgi`, which
is the layer that actually logs the traceback. No handler inside the
FastAPI app itself — a route, a dependency, even middleware — sees this
exception in time to downgrade it; it has to be caught at the raw ASGI
callable uvicorn invokes directly.

`main.py`'s `_ShutdownCancellationSilencer` wraps `app` at that outer layer
and replaces the traceback with one clean info-level log line. It's served
as a separate `asgi_app` (uvicorn's actual target) rather than wrapping
`app` in place, so tests (`TestClient(app)`, `dependency_overrides`, ...)
keep using the plain, unwrapped `FastAPI` instance.

---

## Testing

### Beyond unit + integration: smoke, regression, contract, property, snapshot, security, load, mutation, fuzz

The suite grew from unit tests (`tests/*.py`) plus a live-process
integration layer (`tests/integration/`, `pytest -m integration`) to cover
every commonly-recognized test category, each gated behind its own pytest
marker (see `pyproject.toml`'s `markers`) so the default `pytest` run stays
fast:

- **smoke** (`tests/integration/test_smoke.py`) — the smallest possible
  "did the deploy come up alive" check against a `live_server`.
- **regression** — not a separate file: an existing critical-path test
  module (`test_auth.py`, `test_media.py`, `test_titles.py`,
  `test_premium.py`) gets `pytestmark = pytest.mark.regression` added so
  `pytest -m regression` re-runs just the user-journey core after a change,
  without hand-maintaining a duplicate list.
- **contract** (renar-frontend's `tests/integration/test_contract.py`) —
  statically parses `ApiClient`'s `self._request(...)` call sites via
  `ast`, then checks each `(METHOD, path)` against this backend's live
  OpenAPI schema. Needs `ENABLE_DOCS=true` on the *test* server only (see
  renar-frontend's `tests/integration/conftest.py`'s `live_backend`
  fixture) — production still defaults `enable_docs` to `False`. This
  repo's half is `tests/test_response_models.py` (`pytest -m contract`,
  in the default run): every documented JSON endpoint must declare a
  `response_model`, so the schema the frontend validates against is real.
- **property** (`tests/test_property.py`) — hypothesis-driven invariants on
  pure validation/normalization functions (`_password_fits_bcrypt`,
  `_HEX_COLOR_RE`, `normalize_title_key`, `_normalize_email`) across a
  generated input space, not hand-picked examples.
- **snapshot** (`tests/test_snapshot.py`) — the API surface
  (`app.routes`) and a few public schemas' field sets (`UserOut`,
  `LibraryEntryOut`, `TitleOut`) diffed against a checked-in baseline in
  `tests/snapshots/`; `UPDATE_SNAPSHOTS=1` accepts an intentional change.
- **security** (`tests/test_security_scan.py`) — bandit (SAST) + pip-audit
  (dependency vulnerabilities) run as real pytest tests, not a separate CI
  step. False positives are suppressed project-wide via `[tool.bandit]` in
  `pyproject.toml` (not inline — see that section's comment for why the one
  `B608` finding in `db_triggers.py` can't take a same-line `# nosec`
  without corrupting the SQL literal it opens).
- **load** (`tests/integration/test_load.py` + `tests/load/locustfile.py`)
  — a short headless locust burst against a `live_server`; asserts zero
  failed requests and a generous p95 budget. A survives-a-burst check, not
  a tracked benchmark.
- **mutation** (`[tool.mutmut]` in `pyproject.toml`) — **unverified on this
  machine**: mutmut has no native Windows support (WSL/Linux only) and this
  environment has no WSL installed, so the config was written from
  mutmut's documented schema but never actually run here. Scoped to
  `models.py` + `schemas.py` (the modules with the most
  example+property coverage) rather than the whole tree — full-repo
  mutation testing reruns the suite (real Postgres schema per test) once
  per mutant, which is impractically slow. Verify under WSL/Linux CI
  before trusting its results, and widen `paths_to_mutate` deliberately
  from there.
- **fuzz** (`tests/test_fuzz.py`) — hypothesis feeding malformed/random
  input (including NUL bytes and other control characters) at endpoints
  across `/auth`, `/media`, `/comments`, `/notifications`, `/premium`,
  `/media/reviews`, `/lists`, `/auth/profile`, and more through a real
  `TestClient`, asserting no 500 ever comes back. Six deterministic
  NUL-byte regression tests sit alongside the hypothesis-based tests for
  fast, guaranteed regression coverage of the specific crash inputs.

**This one earned its keep immediately — twice.** The fuzz suite found two
separate real NUL-byte bugs:

1. First run: `POST /auth/login` with a NUL byte in `username` crashed with
   an unhandled `sqlalchemy.exc.DataError` (Postgres text columns reject
   `0x00` outright). Fixed by rejecting NUL bytes in `UserCreate.username`
   (`schemas.py`'s `_no_nul_bytes` validator) and by an explicit guard in
   `login()` (`routers/auth.py`), since the login form bypasses that schema
   entirely (`OAuth2PasswordRequestForm` has no pydantic validators of its
   own). Fast regression tests in `tests/test_auth.py` cover this.

2. Expanded fuzz suite run (2026-09-03): `POST /lists` with a NUL byte in
   `name` crashed the same way — Pydantic's `min_length`/`max_length`
   validators accepted NUL as a valid character while Postgres rejected it
   at the driver layer. Fixed globally via a shared annotated type:
   `SafeStr = Annotated[str, AfterValidator(_no_nul_bytes)]` in `schemas.py`.
   Applied to every free-text field that reaches a Postgres text column
   (`ListCreate.name`, `ListUpdate.name`, `CommentCreate.text`/`title`,
   `CommentReportCreate.reason`, `ReviewCreate.text`, `ReviewUpdate.text`,
   `LibraryEntryCreate.title`/`notes`/`url`, `LibraryEntryUpdate.notes`/`url`,
   `ListItemCreate.title`, `ProfileUpdate.username`, and `UserCreate.username`
   refactored to the shared type). Six deterministic 422-assertion regression
   tests added to `tests/test_fuzz.py`.

### 2026-09-07: `media.py` response models, binary-image fuzzing, and the admin audit

The follow-up pass to 2026-09-03, closing everything that entry left open
except the mutmut/WSL piece (still blocked on a machine reboot — see
`TODO.md`).

**`response_model` on the last 14 `media.py` endpoints.** Coverage went
from 63/151 to **77/151**. Every schema was written by reading the actual
`return` statements (all branches), never the docstring — several
docstrings describe intent rather than shape. New schemas in `schemas.py`:

| Endpoint | Schema |
| --- | --- |
| `GET /media/keys` | `MediaKeyOut` (list) |
| `GET /media/ratings` | `TitleRatingOut` |
| `POST /media/ratings/batch` | `dict[str, TitleRatingOut]` |
| `GET /media/episode-ratings` | `TitleRatingOut` |
| `PUT`/`DELETE .../episodes/{s}/{e}/still` | `EpisodeStillOut` |
| `GET /media/{id}/episodes` | `EpisodeListOut` |
| `POST /media/{id}/rewatch` | `RatingsSummaryOut` |
| `DELETE /media/{id}/rewatch` | `UndoRewatchOut` |
| `GET /media/{id}/rewatch-events` | `WatchEventOut` (list) |
| `DELETE`/`PATCH .../rewatch-events/{id}` | `RatingsSummaryOut` |
| `PUT .../episodes/{s}/{e}` | `RatingsSummaryOut` |
| `POST .../episodes/bulk` | `RatingsSummaryOut` |

Two structural choices worth recording. `RatingsSummaryOut` models
`_ratings_summary()` once and is reused by all six mutation endpoints
rather than copied per route — the helper is the single source of that
shape, so the schema mirrors the helper, not the handlers.
`EpisodeListOut` and `UndoRewatchOut` **inherit** from it instead of
redeclaring its nine fields, because both handlers literally splice it in
with `**_ratings_summary(...)`; inheritance is what keeps them from
drifting when the helper gains a field. `EpisodeStillOut` is shared by the
still `PUT` and `DELETE` (the delete returns the same two keys, both
`None`) so a caller can update its own copy from either verb's response
without branching. `DELETE /media/{item_id}` keeps no `response_model`:
it is a genuine `204 No Content`.

`CustomPosterSet` turned out to have no users outside `media.py` — a grep
across `routers/` found only the poster/backdrop/still trio, of which the
first two already had a `response_model`. The "two `CustomPosterSet`-based
endpoints on other routers" the previous backlog entry suspected were in
fact the two still endpoints in `media.py` itself.

**Fuzzing the binary-image endpoints.** The three `CustomPosterSet`
endpoints were the one fuzz shape 2026-09-03 explicitly deferred: their
input is image *content*, not field types. The new tests feed `st.binary()`
through `decode_b64_image` → `normalize_jpeg` → PIL both base64-wrapped
(the shape a corrupt upload really has) and raw, alongside a real PNG so
the success path runs among the failures, plus fuzzed `tmdb_url` strings.
`fetch_poster_bytes` is stubbed per example — otherwise every prefix-valid
URL hypothesis generated would make a live request to image.tmdb.org, and
stubbing it is also what lets the fuzzed URL reach the DB as the image
row's `source_url` instead of dying on a connection error.

**Auditing the admin sub-routers.** These were skipped in the previous
pass as "server-rendered HTML, no `response_model` needed" — which is true
of their *responses* and told us nothing about their *inputs*. Their input
surface turns out to be structurally more exposed than the JSON API's:
every value arrives as a `Form(...)` or `Query(...)` parameter, so there is
no Pydantic model, and therefore none of the `SafeStr` / `PG_INT32_MAX`
guards the 2026-09-03 pass added to the request schemas. The new tests
fuzz `POST /admin/settings` (its 17 unbounded `int` fields and 4 free-text
ones), `edit-user`, `set-password`, `grant-premium`, `create-invite`,
`usage/endpoint`, both toggles, the task-interval form, and — in one
parameterised test rather than thirteen copies — the integer path
parameter shared by every no-body admin action. Deliberately skipped as
low-value: the parameterless dashboards, and the toggles' boolean half
(`value == "1"`, so every other string simply means "off").

**Five more real bugs, all fuzz-discovered, each with a regression test:**

1. `{"image_b64": ""}` on any of the three poster/backdrop/still endpoints
   was a 500. `CustomPosterSet`'s exactly-one-source validator decides
   which source was given with `is None`, but `_resolve_raw_image` branches
   on plain truthiness — an empty string satisfied the validator ("not
   `None`, so a source was given") and then fell through to the TMDB
   branch, calling `fetch_poster_bytes(None)` and raising an unhandled
   httpx `TypeError`. Fixed with `min_length=1` on both source fields, so
   validator and branch agree on what counts as a source.
2. A `tmdb_url` carrying a non-printable ASCII character but still
   starting with the required `https://image.tmdb.org/t/p/` prefix was a
   500. httpx refuses to parse such a URL by raising `httpx.InvalidURL` —
   which derives straight from `Exception`, **not** from `httpx.HTTPError`,
   so `fetch_poster_bytes`' transport-failure `except` clause never caught
   it. Fixed in two places: `CustomPosterSet` now rejects control
   characters up front (mirroring httpx's own rule, so nothing reaches the
   network), and `fetch_poster_bytes` catches `InvalidURL` as a 422 for any
   other caller.
3. `DELETE /media/{item_id}` was a 500 for any entry with a custom episode
   still. `LibraryEntry` cascades `episode_watches`, `watch_events` and
   `notifications`, but had no relationship for `episode_custom_stills` and
   there is no DB-level `ON DELETE CASCADE` either — so the delete died on
   a `ForeignKeyViolation`. Only `users/accounts.py`'s whole-account purge
   had ever handled those rows (explicitly, in bulk). Found because the
   still fuzz test couldn't clean up between hypothesis examples. Fixed by
   adding `LibraryEntry.episode_custom_stills` with
   `cascade="all, delete-orphan"`, plus an explicit `gc_image` pass in
   `delete_media` for the stills' image rows — the cascade removes the
   rows, but the content-addressed images they referenced would otherwise
   have leaked, exactly as the poster/backdrop overrides already avoid.
4. `POST /admin/users/{id}/premium` had two `days` overflows, both plain
   `datetime` `OverflowError`s raised before any DB write (so the
   `DataError` handler below cannot help): granting days on top of an
   *already permanent* subscription (`base` at the `PREMIUM_FOREVER`
   sentinel, 9999-01-01, so adding even one day leaves `datetime`'s range),
   and a `days` value so large that `timedelta(days=days)` cannot be
   constructed at all (`timedelta.max` is ~10**9 days). Fixed by comparing
   the plain integers against the remaining day count *before* building any
   `timedelta`, and clamping to permanent when the grant reaches or exceeds
   it. Deliberately **not** fixed with an upper bound on `days`: an earlier
   3650-day cap was removed on purpose as an arbitrary sanity limit rather
   than a real constraint (`test_premium.py`'s
   `test_admin_grant_premium_large_days_allowed` pins that), and the first
   attempt at this fix reintroduced one — caught by that test in the
   verification run, which is exactly what it exists for. The parameter did
   gain a declarative `ge=1`, which made the handler's own `days < 1` check
   redundant and it was removed.
5. The big one — see below.

### A single `DataError` handler, not sixty per-parameter bounds

The admin fuzz pass rediscovered the 2026-09-03 integer-overflow bug
(`PG_INT32_MAX`), but on a surface that fix couldn't reach: every
`int = Form(...)` on `POST /admin/settings` writes to an `Integer` column
with no bound, so `2**31` reached the driver as an unhandled
`NumericValueOutOfRange` (500). Probing outward showed the same crash
everywhere an integer path or query parameter meets an `int4` column —
`GET /media/{item_id}`, `DELETE /comments/{id}`, `GET /lists/{id}`,
`POST /notifications/{id}/read`, `GET /users/{id}`, `GET /tmdb/details`,
`GET /admin/comments?user_id=…`, `GET /admin/users/{id}` — plus the string
half of the same family: a NUL byte or an over-length value in any
`Form(...)`/`Query(...)` string (`email_sender_name`, `exempt_ips`, the
admin user-edit `username`/`email` against their `String(50)`/`String(255)`
columns).

The 2026-09-03 pass fixed this shape field-by-field, which works for
request *bodies*: a Pydantic model is one obvious place to hang a bound
off. It does not generalise. Path params, query params and `Form(...)`
fields have no model, the crash spans roughly 60 parameters across a dozen
routers, and every future route is free to reintroduce it — a per-field fix
would have been both a large mechanical diff and permanently incomplete.

So the fix lives at the one layer that always has the answer: an
`@app.exception_handler(DataError)` in `main.py` returning **422**.
psycopg raises `DataError` precisely for "this value doesn't fit the column
it targets" — out-of-range integer, over-length string, NUL byte — which is
by definition the client's data being wrong for the field, i.e. what 422
means. Starlette resolves handlers by walking the exception's MRO, so this
registration takes precedence over the existing `DBAPIError` stale-prepared-
plan handler without disturbing it (a stale plan raises `ProgrammingError`,
not `DataError`).

This is **not** a silent swallow: the original driver error is logged at
WARNING with the request method and path, so a `DataError` caused by a
*server-side* value rather than a caller's is still visible in the logs
instead of being quietly relabelled a client error. Per-field bounds stay
where they already are and keep being added where they're cheap (the admin
`days` bound above) — they produce better messages and stop the round trip
earlier. The handler is the floor, not a replacement for them.

---

### 2026-11-13: the coverage item closed, and a coverage floor

The last blocking Testing item closed with every module at 100% branch
coverage:

- **Every documented JSON endpoint has a `response_model`.** The last four
  (`GET /stats`, `/stats/ranking`, `/stats/ranking/metrics`,
  `/premium/palette`) plus `/` and `/health` got one.
  `tests/test_response_models.py` now enforces it: an endpoint without a
  JSON schema fails unless it answers 204 or is on an explicit list of
  non-JSON bodies (SSE, images, zip, APK), and that list fails when an entry
  goes stale. `stats.py` builds its response dict by hand, and
  `response_model` silently drops undeclared keys, so the same file checks
  that the handler's keys equal `StatsOut`'s and `RankingOut`'s fields.
- **Subprocess coverage via coverage.py's `patch = ["subprocess"]`, not
  per-module omits.** `_test_server.py` only ever runs as
  `python -m renar_backend._test_server`, so it showed 0%. With the patch,
  every Python child the suite starts is measured. That alone didn't work:
  uvicorn catches CTRL_BREAK, shuts down, then restores the default handler
  and re-raises the signal, and Windows' default handler kills the process
  before `atexit` runs. So no coverage data was saved, and the schema drop
  that the old comment called flaky never ran either.
  `_test_server._exit_cleanly` turns the re-raised SIGBREAK into
  `sys.exit(0)`, which fixes both.
- **Race branches staged deterministically.** `catalog/titles.py`'s
  "another worker inserted it first" fallbacks commit the competing row from
  a second session, then make this session miss it once: a `do_orm_execute`
  hook blanks one `Genre` SELECT, or `find_title` is stubbed. The INSERT,
  the unique-index `IntegrityError`, the savepoint rollback and the
  re-query all run for real (`tests/test_titles_races.py`).
- **`_devserver.py`'s platform helpers are tested in-process** with
  `subprocess.run`/`os.kill`/`sys.platform` stubbed, plus the watchdog body
  with a fake parent. The real orphan-subprocess test stays for the
  end-to-end behaviour.
- **The floor is `fail_under = 100` on a full run (`-m "not security"`)**, not
  the default run: the default run skips the integration tests, so it
  can't measure the live server. `security` stays out because it needs the
  network. `--cov` isn't in `addopts`, so a single-file run isn't gated.
- **Shared reset of process-wide guard state.** `conftest._fresh_db` clears
  the in-memory permaban set as well as the temp-ban queue. One test
  permabanning `testclient` made a later test's guarded app answer 403 to
  everything, but only when the full suite ran them in that order.
- **One `# pragma: no branch`, one `exclude_also`.** The pragma marks
  `_test_server.py`'s `hasattr(signal, "SIGBREAK")`, whose other side only
  runs off Windows. `exclude_also` drops every `if __name__ == "__main__":`
  guard, the only lines allowed to stay unmeasured.
- **Untestable branches were deleted, not excluded.** Checks that a
  foreign key, unique index or `min_length` already rule out (`media.py`'s
  `title_id is None` returns, `tvtime_import`'s re-checks of a row it just
  found, `stats.py`'s `ts is None` skip) are gone; `elif` chains over an
  enum end in `else` with a comment naming the remaining member.
- **Small seams instead of patching globals.** `main.install_middleware()`
  and `update_check._detach_kwargs(windows=...)` let tests build an app with
  the abuse guard on, and check both platforms' detach flags, without
  patching `settings` or `os.name` (which breaks `pathlib`).
  `security._escalate()` is shared by the normal and race paths.
  `tests/_race_helpers.py` (`commit_elsewhere`, `hide_selects`) stages every
  race test the same way.
- **Two real bugs turned up.** A `.renar` import crashed outright when a
  library entry it was updating was deleted mid-import; it now skips that
  entry and counts it in `library_skipped`. `self_update.main()` closed its
  log file handler without detaching it, so a second run in the same
  process logged to a closed file.

Mutation testing is the one configured type that has never run. It needs
WSL or Linux and stays a `[Future]` item in `TODO.md`.

## Release scope (1.0)

### 2026-08-11 full reassessment of every `[Blocking for 1.0]` backlog item

Every item tagged `[Blocking for 1.0]` in `docs/backlog.md` (both repos) was
walked one-by-one with the owner and explicitly re-confirmed or moved to
`[Future]` — not a stale carry-forward from when each item was first filed.
See `docs/backlog.md`'s git history around this date for the resulting tag
changes; the reasoning for each individual call lives inline in its backlog
entry, not duplicated here. Re-run this kind of pass periodically rather
than treating the tag as permanent once set — priorities shift as scope
(mobile-first, Android-before-iOS, admin-granted-premium-before-real-IAP)
gets clearer.

### Closed-test testers: a list of waiting addresses, and a mark on the account

The people who test Renar before its release get premium for life and a mark beside their name, shown as "First crew"
(owner, 2026-12-23). `tester_invites` holds an address only until an account proves it owns it; the same transaction
then deletes the row, sets `premium_until` to `PREMIUM_FOREVER` and stamps `users.tester_since`
(`users/testers.py`).

- **Only a proved address counts.** The perks come with the confirmed code, never at registration, and an account
  confirmed without one (`email_confirmation_bypassed`) keeps waiting. Otherwise anyone who guessed a tester's address
  could register it first and take the gift.
- **The row goes when it is claimed**, so an address gives the perks once even if its account later moves to another
  one, and the list holds no address longer than it needs.
- **Deleting the account gives the perks up.** Putting the address back on the list would keep a deleted account's
  e-mail, which the privacy policy rules out; `tester-add` gives them again to someone who comes back.
- **The mark is its own field**, `is_tester` in every payload `flair()` feeds, not a value of `User.badge`: that badge
  shows one mark and disappears when premium lapses, and this one is a thank-you that stays. It isn't an achievement
  badge either (`docs/badges-and-wrapped.md`): nobody can earn it later.
- **The addresses are entered with `uv run tester-add` on the server**, never through a file or migration: they are
  personal data and the repository is not the place for them. Logs name accounts by id only.

### Badges: real watches only, one row per tier, never revoked

The design is in `docs/badges-and-wrapped.md`, with the levels and the rules behind their numbers; the code in
`rust/crates/api/statistics/src/badges/`.

- **What counts depends on the badge** (since 2026-12-29; before, only tapped watches counted for any). A tap (`marked`) counts for
  all. What was brought from another service (`imported`), and what has no origin because it is from before origins were stored, counts
  for what is seen on air: On air, Premiere night and Finale. It is people's real history, with real times. It doesn't for Binge, the
  streak and the year, because an import often has whole shows entered at once, and not for the last level. A typed, bulk or guessed
  date earns nothing.
- **A file of Renar's own export earns nothing**, since anybody can edit it. Its watches look like any other import's, so
  `episode_watches.from_export` says which they are. Those restored before 0020 are told by their first event, which only
  Renar's import writes. One that was restored without an origin, or without its event, can't be told from history of the time before
  origins were stored, so it counts.
- **Brought history is looked at again when a catalogue changes its show** (`title_fact_changes.looked_at`). An import of shows that
  are new to the server ends before their episodes are fetched, and whoever only imports taps nothing afterwards, so their shelf would
  stay empty. The server looks every minute, in two transactions, so that nobody holds both a title's line and an account.
- **Brought history is read from `episode_watches`**, the first watch of each episode: another service's import writes no event for
  it. An event without an origin may be a mere grade.
- **One computation per badge.** Each rule gives the moment every further step was reached (`Tally`): its length is the progress, and
  entry n is the date of the level that needs n. The levels and the progress can't disagree. A level names the count it goes by
  (within so many days, taps only), and all levels with one count share it.
- **A level goes by its own condition alone.** 21 episodes in 3 days are Gold without 13 in one, which is Silver. Giving Silver too
  would put a day on the shelf on which nothing of the kind happened. The next level is the one after the highest reached.
- **The top of a show is worked out from a count** that triggers keep (`title_episode_counts`), so that a shelf of hundreds of shows
  costs one look by key. A level already held is never above the top: specials count as watched but not for the length of a show, and
  a catalogue may drop episodes.
- **A show long enough for the secret level is complete at Diamond too.** Whoever doesn't know of Eclipse is told that Diamond is the
  top, so with every episode it has to be complete, or the missing word would tell that there is more.
- **Nothing is complete while seasons are missing**: with two or more fewer stored than the catalogue counts. One may be missing, as a
  season is counted from the day it is announced.
- **"Complete" is stored as the day it ends** (`badge_completions.complete_until`): the first day with an episode that is missing.
  When one airs the day comes by itself, and nothing has to be written for everybody who has the show; a stored yes or no would have
  meant that. `title_episode_counts.changes` counts the changes of a show's episodes. What was worked out at another number is worked
  out again for whoever asks, from the watches of those shows alone, and only where the owner holds the top level.
- **A level is told as complete once** (`user_badges.completed_at`), with the level itself when one watch does both.
- **Only the highest of several levels is told**, and the others are on the shelf as seen: a few taps in a row would otherwise send
  five notifications. A lower level reached after a higher one isn't told either.
- **What an import or new rules bring isn't news.** The line that says whose badges are due says so (`badge_dues.is_quiet`), with its
  time: what was tapped since then is told as always. Such a line stays until somebody looks at the account, however late.
- **A level's day can move back, never forward**: with older history imported, the count was reached earlier. That also dates the levels
  whose count changed with the eleven levels.
- **A showcased badge keeps its place on its best level**: when a better one is earned, it takes the place.
- **Nobody hears of the last level before they have it.** The catalogue has ten, progress ends at the tenth, and a show's top is told as
  the tenth, also on other people's shelves. A badge of that level itself shows to everybody. The code and this file are public all the
  same: it is kept from the app and the API's answers, not from who reads the source.
- **A save doesn't wait for the badges, and only what is new is looked at** (since 2026-12-27; before, every save read the
  whole history before it answered). There are still no counters that can drift: `badges/news.rs` looks at the new watches
  with the same rules, reads the other watches of their titles for On air and Binge, and goes on from the stored streak.
  When that isn't enough to know what the whole history gives, the whole history is read: a premiere or a finale, a day
  before the last one of the streak, a watch taken away or dated otherwise, a title whose show ended or whose episodes got
  another day or went, an import, a year that is over, an account never evaluated. A test lives random lives both ways and compares every badge.
- **The database writes down whose badges are due** (`badge_dues`), by triggers, in the transaction of the watch. The server
  is only woken: one evaluation at a time per person, four at once, at most 10,000 waiting. So a full queue or a server that
  stops loses nothing: the next watch or, within two minutes, `keep_overdue` makes up for it. The live event
  `badge_earned` tells the app, as it did.
- **The badge of a year needs a tapped watch in every one of its 12 months**, on the watcher's own clock, and its tier is
  the year (owner's decision, 2026-12-27; Wrapped, which is planned and won't be a badge, will need 10). It is worked out with the others, at
  the first watch saved after the year is over everywhere (1 January, 12:00 UTC), so it needs no nightly job.
  `badge-backfill` gives it to whoever hasn't come back.
- **A year's badge names the titles watched most in it** (up to 6 with a poster, by episodes and films), and the app
  makes its picture of their posters. They are kept in `user_badge_titles` when the badge is given, by a trigger, so one given
  by hand has them too; one given before its year is over gets them again when it is. Working them out at each look read
  everything the person ever watched. Whoever may see the profile sees them, as they see the titles of the other badges.
- **A badge is never revoked**, and the longest streak never goes down, when a watch is unmarked later. The current run
  does follow the watches.
- **The local day is the watch's own clock.** A watch without one (the web app until frontend backlog B68) uses UTC.
- **Whether somebody else's run goes on is judged by the owner's clock**, that of their newest watch, or UTC when it says none
  (since 2026-12-28). By the reader's, one streak was broken for one reader and going on for another. One's own shelf goes
  by the request's clock, which is the owner's.
- **The showcase is a column of the badge row**, not a table: a table would repeat the badge's `user_id` to keep the
  places unique per user, which breaks BCNF.
- **A `marked` watch in an imported export becomes `imported`**, and earns nothing. Taps dated before 2020 or in the
  future, which imports before 0.32.0 could leave, don't count either.
- **What the backfill gives arrives already seen and without a notification**, and so does everything older than a day
  the first time an account's badges are worked out (a watch saved before the backfill reached it). Otherwise the first start after the
  update would open with a queue of cards for things done months ago.
- **A failure while working badges out never refuses the watch.** It is logged at ERROR, the account stays due, and
  `keep_overdue` tries again.
- **The statistics page has its own streak.** It counts edited and imported days too, through the same
  `badges/streak.py`, so the two numbers can differ. The app shows only the badge's since 2026-12-27; `/stats` keeps its
  own for the apps installed before.
- **The days behind the streak have a route of their own** (`GET /badges/streak/days`, Rust server only), because no
  other tells them: the diary has neither rewatches nor what was only started, which count, and doesn't say which lines
  were tapped. Whether a day counts is worked out from the same taps, window and local day as the streak itself, so the
  calendar can't disagree with the number. How much a day holds is the diary's count, so a pressed day lists as much as
  its colour says; a day can therefore count with nothing in the diary. It takes 42 days at most, the six weeks a month
  can span, and never reads the whole history: only entries whose newest watch (`last_watched_at`, indexed by account)
  is not before the span, and of those the watches within it. `earlier` stops at the first older watch it finds, instead
  of looking for the first of all. The run itself isn't worked out again: it is the stored row, from `GET /badges/mine`.

### Reviews restricted to a reviewer whitelist, not open to every user

The planned Reviews feature (longer write-ups alongside the casual Comments
thread) is scoped to a whitelisted set of reviewers, not a compose
permission every account has.

**Why:** unrestricted long-form reviews from any account risk becoming a
lower-signal duplicate of Comments rather than the more considered,
editorial content Reviews is meant to be.

**How to apply:** the `reviews` table/endpoints (`routers/reviews.py`) gate
the write path via a separate `review_whitelist` table, not a boolean flag
on `User` — chosen over the flag so it can later carry metadata (who
granted it, when) without widening `User` itself; read endpoints stay open
to everyone. `UserOut.can_review` (computed in `routers/auth.py`'s `me()`
from a `ReviewWhitelist` row's presence) lets the frontend gate its
composer without a separate round trip. Admin manages the whitelist via
`POST /admin/users/{id}/whitelist-review`/`unwhitelist-review`, same
toggle-and-redirect shape as `verify_user`/`unverify_user`. See
renar-frontend's `docs/design-decisions.md` for the matching client-side
gating (composer hidden for non-whitelisted users, not just a 403 after
the fact — no explicit "you're not allowed" message either, matching how
other gated features in this app behave).

### `List`/`Review` deletion in `delete_account` must be bulk queries, not `db.delete()` loops

`users/accounts.py::delete_account` purges a user's `List`/`ListItem`/
`Review`/`ReviewWhitelist` rows via `.filter(...).delete(synchronize_session=False)`
— the same bulk-delete pattern as `Follow`/`Notification`/etc. in that
function — rather than loading each row and calling `db.delete(obj)` the
way `Comment` rows are purged just above them.

**Why:** `Comment` declares `author: Mapped[User] = relationship()`, which
is what lets SQLAlchemy's unit-of-work flush planner order an ORM-staged
`db.delete(comment)` correctly before the later `db.delete(user)` in the
same flush. `List`/`Review` only have a raw `user_id: Mapped[int] =
mapped_column(ForeignKey("users.id"))` column — no `relationship()` back to
`User` — so the flush planner has no dependency information between the two
deletes and can (did, in testing) execute them in an order that trips the
`lists_user_id_fkey`/`reviews_user_id_fkey` constraint. A bulk `.delete()`
executes as a real `DELETE` statement immediately, sidestepping the
ordering question entirely — same reasoning as every other FK'd table in
this function that doesn't need `Comment`'s reply-subtree cascade.

**How to apply:** if a future table references `users.id` and needs
purging here, use a bulk `.delete(synchronize_session=False)` unless it
declares a `relationship()` back to `User` (or needs ORM-level cascade
behavior the way `Comment`'s reply subtree does) — don't assume a
`db.delete()` loop is safe by analogy to `Comment` without checking which
case applies.

### `reviews.router` must be registered before `media.router` in `main.py`

`GET /media/reviews` collided with `media.router`'s `GET /media/{item_id}`
— FastAPI/Starlette matches routes in registration order, and a wildcard
path param (`{item_id}`) matches any single path segment including the
literal string `reviews`, so with `media.router` registered first every
`/media/reviews*` request 422'd trying to parse `"reviews"` as an int
`item_id`. Fixed by registering `reviews.router` before `media.router` in
`main.py`, with a comment at the call site — any future router that adds a
literal path under an existing wildcard-parameterized prefix needs the same
check.

### Reviewer badge (`is_reviewer`) is a separate flag from `badge`, batch-fetched per request

Whitelisted reviewers get a badge next to their username in comments,
reviews and profiles (see renar-frontend's `branding.reviewer_badge_icon`),
same idea as the premium/verified badge but not folded into `User.badge`.

**Why:** `badge` is deliberately single-valued ("verified replaces premium,
never both" — see `User.badge`'s docstring). Reviewer-whitelist membership
is orthogonal to premium/verified status (a free account can be a
reviewer), so it needed its own field (`is_reviewer`) rendered alongside,
not folded into, the existing badge.

**How to apply:** `premium.flair()` takes `is_reviewer` as an explicit
keyword rather than querying `ReviewWhitelist` itself, so it stays a pure
per-user derivation with no db access. Every caller that renders a list of
authors (`comments.py`, `social.py`'s `_public_users_batch`/`activity_feed`)
batch-fetches whitelist membership once via `reviews.reviewer_ids()` — one
`IN (...)` query for the whole list — instead of querying per author, same
N+1-avoidance shape as `comments.py`'s own `_build_watch_info`. Single-user
call sites (`reviews.py`'s own create/update, `auth.py`'s `me()`) just call
`is_whitelisted_reviewer()` directly. `UserOut.is_reviewer` mirrors
`can_review` for the owner's own profile view, so the frontend's badge
rendering reads one key (`is_reviewer`) regardless of whose profile it's
looking at.

### Multi-session sync reuses `events.publish` — no new push channel

`TODO.md`'s "general data sync" gap (library/comment/notification
changes not reaching a user's other open sessions) is closed by adding new
`event_type` strings (`library_changed`, `comment_changed`,
`notification_changed`) to the existing `events.publish(user_id,
event_type)` fan-out, not a second mechanism alongside it.

**Why:** `events.py`'s pub/sub and `routers/events.py`'s SSE stream are
already `event_type`-agnostic — the only reason `settings_changed` was the
sole event before this was that no other call site published anything, not
a limitation in the plumbing. Building a second channel would duplicate the
subscribe/heartbeat/auth logic for no benefit.

**How to apply:** `library_changed` fires from every library-mutating
endpoint in `routers/media.py` (create/update/delete, `set_episode`,
`bulk_episodes`, rewatch/rewatch-event endpoints) right after `db.commit()`.
`comment_changed` fires from `routers/comments.py`'s create/delete/like/
dislike endpoints, scoped to the acting user only (like `settings_changed`,
this syncs *your own* other sessions — it does not broadcast to other users
who can see the same comment). `notification_changed` fires from
`social/notifier.py`'s `check_new_episodes`, once per show group after its
per-show commit, batched over the set of newly-notified user ids rather
than once per `Notification` row. renar-frontend's `main.py` dispatches each
new type to `page.reload_views()` (the same full-current-view rebuild
`settings_changed`'s `check_remote_settings` already uses), gated to the
route where that data is actually shown (`/library`+`/home`, `/notifications`,
`/title`) so an unrelated screen doesn't get an unnecessary refetch. Any
future mutating endpoint that should sync across sessions just needs its
own `events.publish(user_id, "...")` call — no new plumbing.

### psycopg3 stale prepared plans: self-heal via a `DBAPIError` handler, not a restart runbook

psycopg3 auto-prepares statements reused ~5+ times per connection. An
Alembic migration's DDL (run out-of-process via `alembic upgrade head` —
`main.py` has no in-app migration hook) invalidates plans already cached on
the *already-running app process's* pooled connections from before the
migration ran, so the next query on one of those connections raised `cached
plan must not change result type`. The backlog previously documented this
as "restart/recycle the app after running Alembic migrations" — an
operational requirement easy to forget.

**Why:** a one-line manual-restart runbook is exactly the kind of step that
gets missed under deploy pressure, and the failure mode when it is missed
(every request on the stale connection 500s until someone notices and
restarts) is worse than the fix.

**How to apply:** `main.py`'s `_handle_stale_prepared_plan` is a global
`@app.exception_handler(DBAPIError)` that checks `str(exc.orig)` for the
`cached plan must not change result type` marker. On a match it calls
`engine.dispose()` (closing every pooled connection so the next checkout
opens fresh) and returns a 503 for that one in-flight request — which was
going to fail either way — instead of retrying it (a mutating request may
have already partially applied earlier statements in the same transaction,
so blind retry isn't safe). Every request after the disposed one gets a
fresh connection with no stale plan, so the app self-heals without a manual
restart. Any *unrelated* `DBAPIError` re-raises unchanged from the handler,
falling through to the normal unhandled-exception path — this handler must
never swallow a real database error.

### Address changes and their codes take turns on the account's row (2026-12-25)

Every request of an account that sets its address, or mails or checks a
confirmation code, first locks the account's row and reads it again
(`credentials.lock_unchanged`). A code therefore always confirms the address
it was mailed to, though the codes table doesn't store that address: a change
of address voids the older codes in the same transaction.

**Why a lock and not a column with the address:** the lock is needed anyway
(two requests could otherwise both act on what they read before the other's
commit), and with it the column would never disagree.

### Email-confirmation toggle-flip race: accepted, not engineered around

`TODO.md`'s email-confirmation design pass flagged a possible race
between `routers/auth.py`'s `register()` (reads
`SiteSettings.email_confirmation_enabled` once) and
`routers/admin/settings.py`'s bulk-confirm-on-disable (a separate, later
`UPDATE ... WHERE email_confirmed IS false`) — a registration committing in
the gap between those two reads could theoretically land unconfirmed just
as the toggle flips off, and be skipped by the bulk-confirm's `WHERE`
clause.

**Why not fixed:** this is a single-operator admin action (the toggle is
flipped rarely, manually, from the admin settings page) racing against
ordinary user registration traffic — the window is one commit wide and the
worst case is a single account left in the same "genuinely unconfirmed"
state it would have been in had the toggle flipped a moment earlier or
later. Closing it for real needs either an advisory lock spanning both
paths or a serializable transaction boundary, which is real complexity for
a risk that's already bounded and low-probability. Answering the backlog's
other open question instead: admin visibility into how many accounts are
bypassed vs. really confirmed now exists (`routers/admin/users.py`'s
"Bypassed Confirmation" stat tile, `User.email_confirmation_bypassed`
count) — so if this race is ever suspected of having actually fired, it's
now visible in aggregate rather than only discoverable by reading every
row's tooltip.

**How to apply:** treat this as an accepted, documented risk, not an open
bug. Re-evaluate only if the toggle starts being flipped frequently (e.g.
scripted bulk onboarding) rather than as a rare manual admin action, since
that would meaningfully widen the exposure.

### Web-reachable account deletion reuses `request_deletion` and `/confirm-email`'s credential check, not a new deletion path

Google Play requires a deletion request to be reachable without installing
the app. `routers/auth.py`'s `GET/POST /account-deletion` is a plain HTML
form (no JS dependency, so it works from any browser) served from the
backend's existing HTTPS endpoint — no separate web hosting decision needed
to satisfy just this requirement.

**Why:** a second deletion implementation would risk drifting from the
in-app one (`DELETE /auth/me` → `accounts.request_deletion`) as either
evolves. Credential checking reuses `_authenticate_for_confirmation` (the
same throttled username-or-email + password check `/confirm-email` and
`/resend-confirmation` already share) rather than a bespoke check, so this
new public surface doesn't introduce a second brute-force vector alongside
`/auth/login`.

**How to apply:** the POST handler returns the same generic "Incorrect
username or password" page for both a wrong password and an unknown
account — no user enumeration, matching `/auth/login`'s own error shape.
Success starts the same grace-period deletion the in-app path does (not an
immediate purge), so logging back in during the grace period still cancels
it either way.

### `endpoint_stats` and `request_days` use `INSERT … ON CONFLICT DO UPDATE`, not UPDATE-or-INSERT

(Since 2026-12-10 the upsert runs in batches, see "Request counts are kept in
memory" above.) `UsageTrackingMiddleware._record` previously did a server-side UPDATE then,
if no rows were affected, an INSERT. Under concurrent load (e.g. 10 threads
marking episodes simultaneously), all threads can see `updated == 0`
simultaneously (the row doesn't exist yet) and race to INSERT, producing a
`UniqueViolation` on `uq_endpoint_stat` for every thread but the winner.
The middleware's outer `except Exception` caught these silently — requests
returned 200 — but the losing threads' analytics events were discarded.

**Why upsert:** PostgreSQL's `INSERT … ON CONFLICT DO UPDATE` is atomic at
the engine level; concurrent inserts on the same key are serialised by the
row lock taken during conflict resolution, not by application-level locking.
The anonymous-user path (NULL `user_id`) is no exception: a plain UNIQUE
treats NULLs as distinct, so ON CONFLICT would never fire for NULL keys, but
`uq_endpoint_stat` is `UNIQUE NULLS NOT DISTINCT` (migration 46cd91af5c18),
so an anonymous call conflicts with the one anonymous row exactly as an
authenticated one does. Both paths use the same upsert; there is no
UPDATE-or-INSERT left in `users/usage.py`.

**Scope:** `uq_endpoint_stat` (method, path, user_id) and `uq_request_day`
(user_id, day) both gained upserts. The self-delete guard (a user deleting
their account between request dispatch and middleware post-processing) is now
checked once per `_record` call rather than duplicated in both helpers.

### Request handlers run under Postgres time limits (2026-12-10)

`get_db()` (every request handler's session) and the few request paths that
open their own session use `RequestSessionLocal`; each of its transactions
starts with `set_config(..., is_local => true)` for `statement_timeout`
(`DB_STATEMENT_TIMEOUT_S`, 30 s) and `idle_in_transaction_session_timeout`
(`DB_IDLE_TRANSACTION_TIMEOUT_S`, 10 minutes). Before, a runaway query or a
transaction a bug left open held a pooled connection, and its locks, until
the server restarted.

- **Why per transaction, on the same pool:** `SET LOCAL` semantics end the
  limits with the transaction, so a pooled connection handed next to a
  background job carries none of them; one pool instead of two keeps the
  connection count where it was.
- **Who has no limit:** `SessionLocal` keeps its old behaviour and is what
  the jobs that legitimately run long use: imports, exports, the account
  purge and the other periodic tasks, title merges, the server commands.
  Alembic has its own engine.
- **The answer:** a cancelled statement (SQLSTATE 57014) answers 503 "The
  server is busy, please try again" and logs an ERROR naming the route. A
  transaction ended for idling reaches the client as a closed connection
  with no SQLSTATE, which can't be told from a database restart; both are
  retryable, so any connection SQLAlchemy marks `connection_invalidated`
  answers the same 503. Other `OperationalError`s go on to the older
  `DBAPIError` handler.
- **Measured:** the slowest statement in a full test run (3600+ tests, two
  workers, every SQL statement timed, DDL and `pg_sleep` left out) took
  1.09 s, and those were lock waits in race tests; ordinary request
  statements stay well under 0.1 s. 30 s is over 25 times the slowest. The
  idle limit is longer because a request can hold its transaction open
  while it waits on TMDB (15 s per call, sometimes several in a row between
  two statements); it is there for the bug that never closes one.

### Request counts are kept in memory and written every 5 seconds (2026-12-10)

**The Rust server since 2026-12-27** writes every 5 seconds only while fewer than 100 calls wait, and otherwise once a
minute: with many people every write is a row for each of them and route. One write holds at most 5,000 rows of accounts;
past that, the same part of the accounts is kept on every server for the whole day (by a hash of account and day), and the
calls of the others count as nobody's. So the panel's totals of a route are always exact, and only on a very busy server its
figures per person are of a sample. A crash loses up to a minute of counts then.

`UsageTrackingMiddleware` used to open its own pooled session after every
tracked response and upsert the `endpoint_stats` row (and, signed in, the
`request_days` row). Every anonymous call to one route shares one row, so a
burst of anonymous traffic queued on that row's lock while each waiting
request held a connection and a worker thread. Now the middleware only adds
1 to a counter in memory (`users/usage_counts.py`, keyed by method, route
template, user and day, under a lock); `run_flusher()`, started by the
lifespan, writes all pending counters every 5 seconds in one transaction (one
multi-row upsert per table, `count = count + n`, `last_at` the latest), and
the lifespan's shutdown flushes once more after the periodic tasks stop.

- **Cost:** the usage pages and the data export run up to 5 seconds behind;
  a hard crash loses at most the last 5 seconds of counts.
- **Failures:** a failed write is an ERROR naming the hits it held, and the
  batch is tried again with the next one. On the third failure in a row the
  oldest kept batch is dropped with an ERROR naming its size, so memory stays
  bounded through a long outage.
- **Deleted users:** hits of a user deleted before the write go to no one and
  make no per-day row, as before.
- **Measured** on the isolated test server (`_test_server`, abuse guard off),
  500 anonymous `GET /auth/registration-status`, 50 at a time, three runs
  each: before, 1.72-1.77 s in all, p50 167-171 ms, p95 284-302 ms; after,
  1.17-1.24 s, p50 102-113 ms, p95 186-230 ms. Every request answered 200
  both times.

### `strike_and_maybe_ban` uses `with_for_update()` on the Strike row

`strike_and_maybe_ban` (`users/security.py`) previously did a plain SELECT
on the `strikes` table row for an offending IP, then incremented `count` and
committed. Under attack load the same IP can trigger multiple concurrent ban
calls (e.g. a flood that generates 50 hits simultaneously all cross the
`flood_ban_per_minute` threshold at once). All concurrent callers would read
the same `count = N`, all write `count = N+1`, and the correct `count = N+k`
was never stored — systematically under-counting repeat offenses and delaying
permaban escalation.

**Why `with_for_update()`:** Postgres row-level locks serialise writers: the
second concurrent call blocks at the SELECT until the first commits its
incremented count, then reads the fresh value and increments again.

The initial INSERT path (first offense ever) is wrapped in a `begin_nested()`
savepoint: if two threads race to create the first strike row for an IP, the
second's INSERT hits the `unique=True` constraint on `Strike.ip`, the
savepoint rolls back the insert only, and the caller re-reads the now-existing
row with `with_for_update()` and applies the increment normally.

### `permaban` uses a savepoint, not SELECT-then-INSERT

`permaban` (`users/security.py`) previously checked
`if not db.query(BannedIP)…first()` before inserting. If two concurrent
requests from the same IP both triggered a permaban before either had added
the IP to `_permabanned` (the GIL-atomic in-memory set that gates subsequent
calls), both would pass the guard and race to INSERT, causing the second to
throw `IntegrityError` caught by the outer `except Exception` — logged as an
unexpected error even though the ban was already active.

**Fix:** unconditionally `db.add(BannedIP(…))` inside a `begin_nested()`
savepoint; catch `IntegrityError` silently. The in-memory set is the
authoritative gate; the DB write is only persistence.

### Migrations carry a frozen copy of trigger SQL; `db_triggers.py` is only today's version

Three migrations (`a7c2e9f4b816`, `ee151fb9d02c`, `6eae4e5ba1c0`) used to
import their trigger SQL from `renar_backend.db_triggers`, so one definition
served both Alembic and `create_all()`. Each now holds a literal copy of the
SQL as it stood when the migration was written, and no migration imports
application code.

**Why:** a migration is a fact about one moment. `a7c2e9f4b816` ran the
imported user-count SQL, which later grew a reference to
`users.email_confirmed`, a column `ee151fb9d02c` adds afterwards; from then
on `alembic upgrade head` on an empty database failed (found 2026-11-15).
Existing databases never noticed, and neither did the tests, which build
their schema with `create_all()`. The original worry, two copies drifting
apart, is now covered by a test instead of by sharing:
`tests/test_migrations.py` replays the whole history on an empty schema and
requires (1) it reaches head, (2) the result has no difference from the
models, (3) its functions and triggers equal the ones `create_all()`
installs, and (4) no file in `alembic/versions/` imports `renar_backend`.

**How to apply:** changing SQL in `db_triggers.py` needs a new migration
that applies the new version from its own literal copy; test (3) fails
without one. Two models were corrected to describe what the migrations
really built (the composite `ix_users_total_watch_minutes` index and
`review_whitelist`'s named unique constraint plus plain index), so
`alembic check` is clean on real databases too. Downgrading to base is not
supported or tested: `a3f8c1e97b52` (remove book and youtube media types)
is irreversible by design. Books came back later through a new revision,
`7a1b1bf45f01`, which does downgrade (deleting every book). `alembic/env.py` doubles `%` in the database URL,
because configparser treats it as interpolation and a URL-encoded option
(`options=-csearch_path%3D...`) would otherwise be rejected.

### Nightly `pg_dump` plus a pull to the build PC, not WAL archiving or a Storage Box

Prod's database is dumped every night (`scripts/backup/renar-backup`,
`renar-backup.timer`, 14 dumps kept in `/var/backups/renar`), and the build
PC pulls each new dump plus a mirror of `media/` with `uv run backup-pull`,
run daily by a Windows scheduled task (user guide, "Backups").

**Why:** the database is about 80 MB and a dump takes seconds, so losing at
most a day of changes is an acceptable worst case for now; WAL archiving and
a standby would add moving parts the size doesn't justify. The off-host copy
goes to the PC because it needs no new account or monthly cost (the user's
choice, 2026-11-21); the trade-off is that the copy only advances on days the
PC is on (the task runs at the next start after a missed 09:00). The pull
fails, deleting nothing, when prod's newest dump is over 2 days old or when
more than half of the mirrored images vanished at once: pruning by age alone
would quietly delete the last good copies of a backup that stopped. The PC pulls
rather than the VPS pushing, so the VPS holds no credential for the PC. Each
dump is checked against the BLAKE3 sum written on the VPS before it's kept.
`rsync` isn't on Windows, so images are compared by size and mtime and the
changed ones come over as one `tar` stream through SSH. Images deleted on
prod are set aside for 14 days, not deleted at once, so restoring any dump
still in the window finds its images. The SSH host is an alias in
`~/.ssh/config`, so the address never enters the repo.

### A placeholder or short `SECRET_KEY` stops the start-up

The lifespan (`main.refuse_a_forgeable_secret_key`) refuses to start when
`SECRET_KEY` begins with the built-in `dev-only-` default or the
`.env.example` `change-me` placeholder, or is under 32 characters.

**Why:** it signs every app token and admin cookie, and both placeholders are
public. It used to only log a warning, which a deploy without the line in
`.env` would boot past. The server listens on every interface on dev too
(phones on the LAN), so there is no "local only" case to exempt.

### Revoked reviewers may delete their review, not rewrite it

`PATCH /media/reviews/{id}` checks the whitelist like `POST` does; `DELETE`
doesn't.

**Why:** "only whitelisted users may write" covers editing: a revoked
reviewer could otherwise keep publishing new text under an old review.
Removing one's own content stays open to everyone.

### Capped lists page with `offset`

`GET /comments` (100 roots), `GET /notifications` (50), `GET /feed` (50) and
`GET /users/{id}/media` (100) take `offset`, ordered with `id` as the tie
breaker so pages never overlap. `GET /feed` filters on a subquery of the
follows instead of loading them.

**Why:** the caps kept older items unreachable. An optional parameter keeps
old apps working; renar-frontend's TODO has the scrolling half.

### The event stream re-checks its token; 10 streams per account

`GET /events` validates the bearer token again every 5 minutes (on a
heartbeat) and ends the stream when it no longer passes, and refuses an
eleventh concurrent stream with 429. The slot is reserved when the response is returned, not when the body starts, so concurrent connects cannot all pass the check; it is released when the response ends, even if the client left before its first read.

**Why:** a stream can stay open for hours, so a ban, a password change or a
deleted account must not keep it alive; the cap stops one token holding
unbounded queues. Each signed-in device holds one stream.

### Comment replies imported past the depth cap are dropped

`renar_import` tracks each imported comment's depth and drops replies (and
their subtrees) at `MAX_REPLY_DEPTH`, now in `constants.py` and shared with
`routers/comments.py`. The TV Time import applies the same cap
(`users/tvtime_import.py`, `_settle_reply`) and counts the replies it leaves
out, as the Renar import does.

**Why:** a posted reply can't go that deep, and a deeper imported one would
be stored but never shown.

### The TMDB image proxy has a per-IP budget for new images

See `docs/anti-abuse.md` ("TMDB image proxy budget").

**Why:** the proxy is public (an `<img>` can't send a token) and keeps every
image it fetches forever, so a crawler walking TMDB's names could grow the
store and our TMDB traffic without bound. A budget per IP on fetches, not
on requests, leaves cached images free.

### 2026-11-29 audit: bounds, bigint totals, and schema rules the database now enforces

- **Watch minutes are `BIGINT`** (`users.total_watch_minutes`, and the
  trigger that maintains it returns `bigint`). An `int4` total wraps past
  about 35,000 years of viewing for one account, so the bound is on the
  column, not on the request. Migration `e8a69e2d19d3`; its downgrade refuses
  to run while any total no longer fits in `int4`.
- **Anonymous endpoint counters are one row per route.** `uq_endpoint_stat`
  is `UNIQUE NULLS NOT DISTINCT`, so two racing first requests upsert the same
  anonymous row (a plain UNIQUE treats NULLs as distinct). Migration
  `46cd91af5c18` first merges rows already split by the old key.
- **A reply has no scope of its own.** `ck_comments_root_has_title` and
  `ck_comments_reply_unscoped` make the rule the models describe a database
  rule. The migration clears copied scope on replies, and it stops, changing
  nothing, when a root comment has no title, so the operator can give it one
  or delete it first.
- **Single-column indexes that a composite index already covers are dropped**
  (19 in total, migration `d6d9719582e2`). The count is 19, not the 18 first
  listed: `titles.media_type` was the extra one, and it is covered by
  `uq_title_tmdb` and `uq_title_key`, both of which lead with `media_type`.
- **Request fields are bounded by what the column can hold** (`schemas.py`:
  `tmdb_id` to int4, progress numbers to their `MAX_*` limits, and a crop box
  must lie inside the image). A value past a limit is refused with 422 before it
  reaches a `DataError`.
- **TMDB and TheTVDB share one retry policy** (`upstream_retry.py`). Connect
  errors and 429/5xx answers are retried with backoff; a read timeout is not,
  because the upstream may already have acted on the request. A non-JSON 200
  from TMDB is a 502, not a crash.
- **TheTVDB login is single-flight.** Concurrent requests share one login, a
  rejected token is replaced once, and a failed login is not retried for 60 s.
- **Specials stay out of watch-next.** `watch_next.py` leaves season 0 out of the aired-and-unwatched test, so an unwatched special
  neither keeps a show in the list nor lifts it.
- **The 7z reader keeps archive names out of INFO.** The worker's stderr names
  the files inside a user's archive, so it is logged at DEBUG only. The INFO
  line and the raised error carry the exit code.

### Admin is a role on renar accounts, and its secrets are sealed with a key outside the database

`admin_accounts` gives a renar account the `admin` or `moderator` role,
granted from the server shell (`uv run admin-grant`, `admin-revoke`,
`admin-list`), never from the panel. One `admin` always remains: a revoke,
a demotion, or deleting (or asking to delete) the last admin's account is
refused. Each such change first locks every `admin` row, in user-id order,
before its own row, so two at once can't both pass the count and can't
deadlock. Each account's authenticator secret is AES-256-GCM sealed with a
32-byte key in `ADMIN_KEY_FILE`, with the user id as associated data.

**Why:** the shared `.env` login can't give a second person access, take it
from one person, or tell from the logs who did what. Granting only from the
shell means taking over the panel never grants more access. The key lives
outside the database so a dump alone can't make codes, and binding each
ciphertext to its user id stops a row copied onto another account from
working. A missing key while sealed secrets exist is an error naming the
file, never a new key, since a new one would silently lock every admin out.

### The operator makes accounts from the shell through the register path

`uv run user-create <username> <email>` (`user_cli.py`) makes an account
through `users/registration.py`, the same code `POST /auth/register` uses:
the `AccountDetails` checks, the taken-and-cooldown check, the address's
normal form and the password hash. It skips only what guards against
strangers: the human check, invites, the closed-registration switch and the
emailed code. The address is stored confirmed and bypassed, like accounts
made while email confirmation is off, and `terms_accepted_at` stays empty.
The password never goes on the command line: it is typed twice, read from
stdin, or generated and printed once.

**Why:** the owner wants a server command for every account task, and on a
fresh prod with no admin yet the panel can't make one. One creation path
keeps the shell and the app from drifting apart on what a valid account is.
Marking the address bypassed keeps the panel honest that nobody proved it;
recording no Terms acceptance keeps the record true, since nobody ticked the
box.

### Every panel action has a server command, and both call one function (decided 2026-12-10)

Every write the admin panel can make has a `uv run <command>` (user guide, "Server commands"): `user-*`, `comment-*`,
`review-*`, `profile-dismiss`, `decision-resend`, `invite-*`, `site-*`, `legal-notices-send`, `app-release-*`, beside
the older `admin-*` and `user-create`. The route and the command call the same service function, which lives outside
the routers (`users/account_admin.py`, `users/account_edit.py`, `moderation/account_measures.py`,
`moderation/content_measures.py`, `moderation/resend.py`, `users/ip_bans.py`, `invite_codes.py`,
`site_settings_edit.py`, `task_runs.switch`/`change_interval`, `users/premium.switch_feature`). A service refuses with
`refusal.ActionRefused` (an HTTP status and a one-line reason): the route turns it into the same `HTTPException` it
always answered (`routers/admin/_refusal.py`), the command prints it on stderr and exits 1 (`cli_support.py`). The
caller writes the action's log line, naming the admin or `shell`, so the panel's log lines kept their wording and
their logger names.

A command has no request, so it passes `cli_support.RunNow` where the route passes FastAPI's `BackgroundTasks`: a
moderation decision's e-mails are sent before the command exits. `decision-resend` refuses a statement still pending
and younger than the send claim (15 minutes), because another process can't see the server's sends in progress.
Destructive commands ask for the name, code or id again on a terminal and take `--yes` for scripts; a password is
never an argument.

Two panel actions have none, on purpose: the sign-in limit reset (the backoff lives only in the server's memory,
which a command can't reach; a restart clears it), and the admin's own session flows (sign-in, authenticator,
recovery codes, phones; `admin-reset-totp` covers a lost phone). The self-update and the APK upload have their own
tools (`deploy-prod`, renar-frontend's `--publish`). `tests/test_panel_commands.py` maps every panel POST route to its
command or its reason, so a new route with neither fails the build.

**Why:** the owner asked for "commands for everything" (2026-12-06), so prod can be run over SSH alone: a fresh prod
with no admin yet, a broken panel, a script. One function per action keeps the shell and the panel from drifting
apart on what an action checks and writes.

### The shared .env admin login is gone

Only renar accounts granted a role sign in to the panel. `ADMIN_USERNAME`,
`ADMIN_PASSWORD_HASH`, `ADMIN_PASSWORD` and `ADMIN_TOTP_SECRET` are no longer
read; any of them in `.env` stops the server at start-up, and when no account
is `admin` yet the message says to grant one first. The settings still load
with them, so `uv run admin-grant` works before they are deleted.
`ADMIN_API_TOKEN` stays for scripts such as the APK upload. `argon2-cffi`
left the dependencies with the login it hashed.

**Why:** a shared login can't be taken from one person, and the logs can't
say who used it. Refusing to start (rather than ignoring the lines) makes a
forgotten secret in `.env` visible; checking in the server and not in the
settings keeps the one command that fixes it runnable. The release that
drops the keys can't go through the Update button: the owner grants an
account, deletes the lines and installs it in one restart.

### Moderators: one table of what they may open, checked before every admin route

`routers/admin/_roles.py` lists the (method, route) pairs a moderator may
use; `_guard.py`, a dependency of the whole admin router, refuses anything
else with a 403 "Admins only" page, and any action on an account that
itself holds a role. The dashboard and the user page leave out the tiles
and buttons the role can't use. `tests/test_admin_roles.py` keeps its own
table of every admin route, so a new route without a rule fails.

**Why:** one check in front of every route, defaulting to admins only, means
a new page can never be open to moderators by accident, which a per-route
dependency would allow the moment one was forgotten. Hiding what answers 403
keeps the moderator's panel honest about what it can do.

The check reads an id in the path with the validator FastAPI uses for the
route's own `int` parameter, not `int()`: the two accept different spellings.

### Admin recovery codes are random, so a fast hash is enough

Each admin account gets ten one-time recovery codes when it sets up its
authenticator (`xxxx-xxxx-xxxx`, 60 random bits each), shown once and stored
as BLAKE3 hashes. The sign-in's code page takes either kind. A code is spent
with `UPDATE … WHERE used_at IS NULL`, so two sign-ins can't share one; new
codes (behind a current authenticator code) replace them all, and an
authenticator reset deletes them. Since every account may have an
authenticator (see "One authenticator per account" below), the codes belong to
it, not to the role: a revoke keeps them.

**Why:** without them a lost phone means someone with SSH access running
`admin-reset-totp`. A slow password hash is for secrets people choose; a
random 60-bit code can't be guessed from its hash, and every wrong one is an
abuse strike. E-mailing a code would make the mailbox a way around both
factors, so there is none.

### Changed legal texts are announced once per account, from the admin panel

When the Terms or the Privacy Policy change materially, every account
created before the new texts' date is told once, in its language: an
in-app notification (kind `legal_update`, not for banned accounts) and an
e-mail (confirmed addresses only), both with links to the texts and the date
they apply to that account, `NOTICE_DAYS` (30) after it was told, as "Changes
to these Terms" promises. `legal_notices` keeps one row per account and
document date, written in the same transaction as the notification; the
e-mail is marked sent only after Brevo accepts it, one locked row at a time.
A run that stops, fails or runs again only finishes what is left. It stops
by itself, and says why, when no mail service is set up or 20 letters in a
row are refused, so that it doesn't go through every account in vain. The
admin's Legal notices page shows the counts and every language's text, and
sends only after a box is ticked saying the owner approved the text.

**Why:** both texts promise notice before a material change applies, and a
mass e-mail must never go out twice or by accident (a deploy, a restart).
Storing `applies_on` keeps the date each person was given, whatever the rule
later becomes.

### Release tarballs are signed, and the update checks before it downloads

Every release attaches `renar_backend-<version>.tar.gz.minisig` in
minisign's format (`release_signature.py`): a prehashed (BLAKE2b-512)
Ed25519 signature of the tarball, and a signed trusted comment naming
`renar-backend-release-v2`, the version, the file name and its BLAKE3 sum.
The update reads the `.b3` sum, fetches the signature (at most 1 KiB) and
checks that the comment is signed by one of the two built-in keys and
states this version, file and sum, all before requesting the tarball; after
the download the bytes must match the sum and the file signature. A release
without the signature is blocked at the check. The keys are made and used
with `uv run renar-backend-sign`; the signing key lives encrypted to the
owner's GPG key in `~/.release-keys/renar-backend-release-signing.key.gpg`
(copy in the owner's KeePass), the backup key only in KeePass, for a key
rotation.

**Why:** a `.b3` sum only proves the download wasn't damaged; whoever can
publish a release (a leaked forge token, a compromised CI) can publish a
matching sum, and the update then runs that code as the service user on
prod. A key that never reaches a forge closes that. Checking before the
download means a forged release costs one small request, and minisign's
format lets anyone check a tarball by hand with a common tool.

### A banned account is hidden everywhere, with a neutral notice on its profile (decided 2026-12-08)

The user decided on 2026-12-08 that a banned account disappears from every
place it would show, and that its own profile answers with a neutral notice
rather than "not found", the way X, Reddit and Mastodon do. A banned profile
(`GET /users/{id}` and the profile's sub-endpoints) answers `410 Gone` with
exactly `{"detail": "This account is suspended"}`, with no username, reason or
dates in the body. The frontend translates that detail string, so it stays
word for word.

Hidden for everyone (lists and pages, not the profile): search, the activity
feed, follower and following lists, comments and reviews on title pages, and
the rankings' rank count and total, and the follower and following counts on
a profile. A banned account's comments and reviews can't be replied to, liked,
disliked or reported, which answers `404`, the same as a missing comment.
Unbanning brings each of them back at once, since nothing is copied: every
surface reads the current `banned` flag (`social/blocks.py`,
`hidden_user_ids`).

Why: a `404` makes a suspended account look deleted and leaves users asking
why it vanished; the notice says what happened without telling anyone why.

### A banned account's ratings and reactions count nowhere, and it keeps its own export (decided 2026-12-09)

The user decided on 2026-12-09 that a banned account's ratings and reactions are
left out of every total, and that the account keeps its right to export its own
data. The rules:

- Ratings. `titles.rating_sum`/`rating_count` and `episode_rating_aggregates`
  count only ratings whose owner isn't banned. The rating triggers skip a banned
  owner's rows, and the `users` trigger `users_ratings_banned_update` moves a
  user's contributions out on a ban and back in on an unban, in the same
  transaction (`_apply_user_ratings`). The owner check locks the owner's row
  (`FOR NO KEY UPDATE`), so a ban and a rating write in flight wait for each
  other and can't interleave. Not `FOR SHARE`: a `media_items` insert runs this
  check before the watch-minutes trigger updates the same `users` row, and two
  concurrent inserts for one user holding a shared lock would deadlock on the
  upgrade. A missing owner counts as not banned: its row is already
  gone, so its ratings are being removed and the contribution is taken off once.
  A rating whose media item is also gone has no title to take it from, so the
  episode part skips it; the app's deletion path removes children first, so
  this doesn't happen there. Migration `ebf19d9add86` recounts once; its
  downgrade restores the every-owner triggers.
- Reactions (likes and dislikes on comments and reviews) are counted in Python,
  so a banned reactor's reaction is simply left out (`reaction_counts`). Nothing
  is stored, so an unban counts it again.
- Export. The three export routes (request, status, download) accept the token of
  a banned account (`get_current_user_even_banned`), so the account can take its
  own data (GDPR access and portability). Every other route still answers 403 with
  "This account has been banned".

Why: a stored total that a ban had to rewrite would drift; moving the contribution
inside the same transaction keeps the total exact at all times.

### A paired phone can do everything its admin can (decided 2026-12-19)

The user decided on 2026-12-19 that the whole panel works from the admin app
("so I can connect from my phone any time"). This replaces the decision of
2026-12-08, which kept pairing phones, legal notices and recovery codes for a
password-and-code sign-in. Do not flag these in an audit, and do not close
them to a phone's session:

- Without typing anything more: everything the account's role may open, the
  site settings (exempt IPs and `trust_proxy_headers` included), the one-click
  server update, deleting and editing accounts, setting passwords, premium and
  verification grants, removing phones and sending legal notices.
- With a current authenticator code: pairing another phone and making new
  recovery codes (a browser types one too), and "It was me" on the dashboard's
  new-phone notice (a browser doesn't: it typed one to sign in).

Why the code on "It was me": that notice is how the admin learns of a phone
someone else paired, so that phone's session alone must not be able to hide it.

What it costs: whoever can unlock a paired phone holds the whole panel, up to
the server update. What limits it: the phone's key needs its fingerprint or
screen lock for every sign-in, a session lasts 8 hours, and any other session
of the account can remove the phone at once.

On a phone the recovery codes page offers only Copy: the app's web view can't
save a file the page made, nor print, and the page would say "Saved" anyway.

### A moderator can't act on the content of an account with a role (decided 2026-12-19)

A moderator couldn't act on the account of an admin or another moderator, but
could delete or dismiss reports on its comments and reviews, because those
routes name the content, not the account. The user decided to refuse that too:
`routers/admin/_guard.py` looks up who a comment, review or decision belongs
to and answers 403, and the lists show such rows without buttons
(`_user_roles.out_of_reach`). Only an admin acts on them; a moderator's own
content counts as a role holder's.

One exception, on purpose: deleting an ordinary account's comment still removes
the replies under it, a role holder's included. Otherwise one reply from an
admin would keep an abusive comment out of every moderator's reach.

### Paired admin phones sign a challenge with a key that never leaves them

The Phones page pairs a phone: after a current authenticator code it shows a
QR code holding the panel's address and a pairing code (128 random bits,
five minutes, one use). The phone makes a P-256 key in its secure hardware
and sends the public half; the server keeps it in `admin_devices`, at most
five per account. To sign in the phone asks for a challenge (32 bytes,
60 seconds, one use, tied to that phone) and signs
`renar-admin-phone`, the host, its device id and the challenge; a valid
signature gets a panel session that names the device, so removing the phone
ends it at once. Pairing another phone and making recovery codes take an
authenticator code from any session. A new password, a
ban or a revoke removes every phone; a new phone shows on the dashboard for
a week, or until its admin presses "It was me" (`admin_devices.acknowledged_at`).
From a phone's session (not "strong") that also takes an authenticator code, so
a phone paired by someone else can't hide its own notice. An id with
no usable phone gets the same `200 {"challenge": …}` as a real phone, so the route doesn't reveal which ids are paired.
Pairing codes live in memory (one worker), bounded in number.

**The Rust server holds no challenge** (since 2026-12-27; the Python one keeps a phone's newest five in memory). Anyone can
ask for one with a phone's number, so five from a stranger pushed out the one the phone was about to sign, and its right
answer was then a strike. Now a challenge says when it was made and carries a keyed hash of that and of the phone's number,
with a key made at each start. Only those a phone signed are remembered, for the minute they would have lasted. The
signature is looked at first: a wrong one is a strike, but a used or expired challenge that the phone's own key signed is
refused without one, because nobody else can have sent it.

**Why:** keeping the panel signed in on a phone otherwise means saving the
password there. A key in secure hardware can't be copied off the phone, a
signed host stops a fake server from relaying the challenge, and each phone
can be cut off alone. A restart only means scanning or asking again, so the
codes don't need a table.

### The panel's own-account pages share one set of form pieces

Security, the recovery codes page, Phones (with its pairing QR) and Legal
notices are built from `routers/admin/_panel_ui.py`: a card with a title bar
and a padded body, notices, buttons, a code field, an empty state, numbered
steps and a meter. They used to drop paragraphs straight into `.card`, which
has no padding because it is made for tables, and each page had its own copy
of the same input and button styles. The recovery codes page adds Copy all,
Download .txt and Print, and greys out "I saved them" until a box is ticked
(CSS `:has`, so it needs no script). The Users pages show each account's
panel role as a pill (`_user_roles.py`), one query per page of ids.

### `GET /media` caps each page by plan and says so in `X-Page-Size`

A free account gets at most 60 entries per `GET /media` and a premium one
240 (the largest size the app offers), whatever `limit` asks for; below the
cap `limit` works as before, and 1..500 is the valid range (422 outside
it), as for every paged list. Every answer carries `X-Page-Size`, the size used after the cap, and
CORS exposes it so the web app can read it.

**Why:** the page size is a premium setting, but only the app enforced it,
so a script with a free account could make this 1 GB server build hundreds of
full entries per request. Asking for more gets the capped page rather than an
error so older apps and scripts keep working. The header exists because the
app decides "there is more" by comparing what it got with what it asked
for: an app that still believes it is premium would ask for 240, get 60 and
stop paging, silently hiding the rest of the library. Paging is by
`offset`, advanced by the entries received, so premium ending between two
pages is safe.

### The admin panel's About card sits at the end of Site Settings

`routers/admin/_about.py` renders it: name and icon, version and build (git
checkout or release), author, "Made by Breren" with the original
`breren-logo.svg` (copied unchanged into `static/`, served same-origin at
`/breren-logo.svg`), the license name read from `LICENSE` with its text in a
collapsed block, the runtime packages (the `renar-backend` dependency closure
from `importlib.metadata`, dev tools excluded) with their licenses, and a
"Report a problem" mail link.

**Why:** every app carries an About section (the user's About standard),
inline in Settings where there is one. The logo is an `<img>`, not inline
SVG: its own `prefers-color-scheme` block then picks the light or dark
colours, and its `.outer`/`.inner` class rules can't leak into the page's
CSS. The packages are listed, not their full texts, because a release is
source only and the server installs them from PyPI itself. No source,
release or changelog link while the repositories are private.

### Status history is a trigger, and its dates can be empty

`status_changes` keeps every status a library entry has had (`StatusChange`, item 58). It is written by a trigger on
`media_items` (`STATUS_HISTORY_TRIGGER_SQL` in `db_triggers.py`), not by Python calls: about ten code paths write
`media_items.status`, and a later one would forget to record it, the same reason `total_watch_minutes` is a trigger.
The trigger uses `clock_timestamp()`, not `now()`, so two changes in one transaction keep their order.

The previous status is not stored; it is the row before. Imports never invent a moment: a status a TV Time or Renar
import sets has an empty `changed_at` (`date_latest_status(..., None)` in `catalog/status_history.py`), unless the
file gives one. Entries that existed when the migration ran get one dateless row. `created_at` is not used for them,
because it is when the title was added, not when it got that status.

### Each watch keeps the clock it was made on

A watch carries the caller's offset from UTC in minutes (`utc_offset_minutes` on `episode_watches` and
`watch_events`, from the `X-UTC-Offset` request header, item 59). Without it, a watch made at 00:30 in Spain was
counted on the UTC day before, and the diary used the offset of today for every row. The header is optional and
never refuses a watch: a missing or invalid value stores NULL. It is a header and not a body field because five
endpoints record watches.

The same header says whether an episode is out yet: marking one is allowed from the day it airs where the caller is,
or in UTC if that day begins sooner. An offset over 14 hours either way isn't one, so nobody marks far ahead with it.

**One request goes by one day** (since 2026-12-28): what may be marked, whether that completes a season and whether the
series is finished all go by that same day (`latest_day`). The counts went by UTC, so ahead of it the last episode of a season
completed nothing, and a series was finished with one unseen. Who reads the counts later has another clock or none, and this holds:

- `episodes_aired` and `episodes_left` go by UTC, because a list says no clock. An episode is marked at most 14 hours before
  they count it, and one that is marked is never left.
- What looks at everybody's entries in the background knows nobody's clock. It finishes a series only when every episode out
  anywhere on earth (UTC + 14 hours) was seen, and takes a finished one up again only for an episode that is out in UTC.
- The notice of a new episode, and an import, go by UTC.

Stats and the diary read each watch's day from its own offset, else from the request's `utc_offset`. The 7 and 30
day counts stay rolling 24-hour windows, so they do not depend on the offset, and a request with no offsets gives the
numbers it gave before. Old watches, imports and older apps keep NULL: the offset is not guessed.

### Watch dates: the newest watch decides Home's stamp, never "now"

`media_items.last_watched_at` is the newest watch of the entry (`refresh_last_watched` in `catalog/watch_dates.py`),
not the moment of the last write. Before item 60, every episode write set it to now, so unmarking an old episode or
grading it moved its show to the top of Home. An entry with no watch left (every episode unmarked) has its stamp
cleared, and one that never had a watch has none.

The date of a watch can be given or corrected (`PATCH .../watch-date`, `PATCH .../rewatch-events/{id}/date`, and a
`watched_at` on the marking requests). Two rules keep the history sensible: a first watch can't be later than one of
its rewatches, and a rewatch can't be before its first watch. A date more than five minutes ahead of the server is
refused, since phone clocks drift a little but not into the future. A date before the air date is allowed, because
premieres are watched before they air. Editing a date recomputes the cached grade from the newest watch
(`sync_rating_cache`), so the grade shown always belongs to the watch that is now newest.

### A grade given before watching becomes the first watch (decided 2026-12-27)

A film can be graded while it is only planned. The grade needs a row of `watch_events`, so it gets one without
`date_origin`, which says that nobody told when it was watched. When its owner then says that they are watching it or
finished it, the Rust server turns that row into the watch: the moment of saying so, the caller's clock, `marked`, and
the grade it had. Before, the film kept the date of the grade, and no streak or badge counted it. An event that says where
its date comes from is a real watch and stays as it is.

The row decides, not the status before: a graded film that was paused or dropped first was never watched either, and an
import of TV Time's gives the row the date in the file. Watches from before December 2026 have no `date_origin` though they
are real. Their entry was being watched or finished at some time since it was last planned (`status_changes`), which one
with a grade alone never was, and so they keep their date. While a film is only planned, its row counts for nothing: not
in the picture of a year's badge, nor as "something earlier" beside the streak.

### Where a watch happened is stored per watch, copied from the newest watch that has one

Each watch (episode first watch, watch event) carries `screen` (tv, computer, tablet, phone, cinema) and `provider_id`,
the platform it came from, a `streaming_providers` row (item 66). Each is NULL when not said, and neither depends on the
other. They were one `place` until migration `4b7d1c92e6a0`: "streaming" or "tv", never both, so Prime Video on the TV
could not be recorded. A place is per watch, not per show, because people change services halfway; marking an episode or
a rewatch copies the place of the entry's newest watch that has one, so a run of episodes on one service takes one edit.
A film's first watch starts empty.

Platforms come from TMDB's movie and TV lists (merged by id, kept 24 hours in memory), and from `tmdb/own_services.py`
for what TMDB doesn't list: a TV channel, a disc, a file, pirated, Jellyfin, Emby, Kodi, other. Those have our own ids
(from 1000001, never reused) and are known with TMDB down. A service is stored, with TMDB's own name, the first time a
watch or an import names it (`store_provider`, `ON CONFLICT DO NOTHING`), checked against the same cached list the route
serves: listing every service on each read would write rows nobody uses, and an id nobody lists is refused (422), so no
caller can add rows of its own. An import keeps the watch without its platform and counts why: not listed, or TMDB could
not be asked (`ProviderListUnavailable`).

`GET /streaming/providers?country=ES` sorts by TMDB's `display_priorities` of those countries. It only reorders: people
watch abroad, and the app's search must find everything. TMDB's general order put services of other continents first.

`PUT …/watch-place` refuses unknown fields: an app that still sends `place` would otherwise clear both by mistake.

**Why:** a fixed list of screens can be counted; a free-text service name would fragment the same service into many
values. Private to the owner: no public schema carries either.

### Each watch says where its date came from

`date_origin` (`DateOrigin`: marked, bulk, edited, imported, assumed) on `episode_watches` and `watch_events`
(item 61). The moment a watch is recorded is not enough to judge it: three seasons tapped at once get nearly the same
time, and an import with no date gets the import's time, so both look like real evenings. Stats leave out `bulk` and
`assumed` from streaks, weekdays and the 7 and 30 day counts, and count every other watch, including NULL (recorded
before this was kept, unknown and not guessed). Totals and watch time count every watch.

A TV Time film gets its first watch from the file's date (`_stamp_film_watch`), and a film that already has a
whole-item watch keeps its own date. A Renar import restores `watch_events` with their grades, first-watch flag,
offset and origin; an event is the same when entry, season, episode and `watched_at` are, counted as a multiset: the
n-th row with one key is added only when the entry has fewer than n. So the same file twice adds nothing, and two watches
of one moment both survive (TV Time stamps a rewatch that has no date of its own with the first watch's; a real library
lost 4 of 828 events when such pairs counted as one). Each import is capped at `MAX_IMPORT_REWATCHES`.

### Usernames compare by a key (decided 2026-12-08)

A username was unique only by its exact spelling, so `Alice`, `alice`, `alice ` and `аlice` (Cyrillic `а`) could be
four accounts, and anyone could take a name that looks exactly like someone else's and comment or share as them.
`users.username_key` (`users/username_key.py`) is what two names share when they count as the same: NFKC, invisible
characters removed, trimmed, case folded, and every look-alike replaced by its prototype from Unicode's confusables
table (the UTS #39 skeleton), repeated until it stops changing. It is unique in the database, so a race between two
signups is settled by the index (`ix_users_username_key`, answered as 409). Each account keeps the spelling its owner
typed for display. `released_usernames.username_key` makes the cooldown cover every spelling. Sign-in, the admin
sign-in, the admin commands, the Renar import and the password budgets all look names up by the key.

Case is folded before the skeleton, as UTS #39 does for case-insensitive identifiers: the other order would make `i`
and `l` the same letter (capital `I` maps to `l`), so `alice` and `allce` would clash. The price is that `biII` (two
capital i) and `bill` stay distinct.

A new name is also refused when it has control or invisible characters, or mixes alphabets beyond UTS #39's "highly
restrictive" level (one script, or Latin with Japanese, Chinese with Bopomofo, or Korean). Names from before keep
working, as with `@`.

The tables are Unicode's own `confusables.txt` and `Scripts.txt` (18.0.0), kept verbatim in
`users/unicode/18.0.0/`. No Python library fits: `confusable_homoglyphs` and `confusables` don't compute the
skeleton, and PyICU needs ICU built for each platform. Python's own `unicodedata` (16.0) does the normalization. The
migration that fills the keys (872c8f8d95b8) holds a frozen copy of the rule, like every migration, but reads the
table from `users/unicode/18.0.0/`, which is too large to copy; so a version folder is never changed or removed. A
newer Unicode version goes in a folder of its own, with a migration that recomputes both key columns.
`tests/test_username_key.py` checks that the frozen copy and today's rule agree.

The key is a function of the username, so `released_usernames.username_key` depends on a non-key column: a
deliberate BCNF exception (in `users` both columns are unique, so both are keys and nothing is broken). It is stored
because the comparison has to be an index lookup and the rule (the confusables table) can't run inside Postgres; it
can't drift, since the models' username validators are its only writer and set it whenever the username is set.

### One authenticator per account, required for a role (decided 2026-12-07)

Any account may turn on an authenticator in the app; once it has one, the app's sign-in asks for its code (or one
recovery code) after the password. It is one authenticator per account, in `user_authenticators` (one row per
account; the secret in use, one being set up, the version and the replay guard), shared by the app and the admin
panel: setting it up in either place covers both, and `admin-reset-totp` clears it for both, for any account (an
ordinary user loses a phone too). A row is only cleared, never deleted, so its version only goes up and a panel
session signed under an older secret can never become valid again. The secrets stay sealed as before, with the same
associated data (`renar-admin-totp:<id>`), so the migration copied every admin's secret as it was.

An account with a role must have one: its app sign-in without one gets `authenticator_required` and a challenge that
opens only the set-up, which finishes the sign-in. Granting a role never waits for it; the next sign-in, panel or app,
asks for the set-up. An account with a role can't turn it off.

The password alone signs nothing in on such an account, anywhere: `/auth/login` answers with a ten-minute challenge
(its own JWT audience, `users/login_challenge.py`) instead of a token, and only the last step cancels a pending deletion
or records the login. `change_password` and the web account-deletion page ask for a current code too; the deletion
page asks only once the password is right, so it never tells who has one.

Turning one on from a signed-in session asks for the account's password again (decided 2026-12-23): an access token
lives seven days, and with a stolen one alone somebody could have put their own authenticator on the account, taken its
recovery codes and locked the owner out until `admin-reset-totp`. Only `begin` asks: `confirm` can only confirm the
secret `begin` made. A set-up opened by a sign-in's challenge doesn't ask, since that challenge already came from the
password. A wrong password is answered 400, never 401, which the app reads as an ended session, and counts in the same
budget as `change_password`'s.

A wrong code on a route used while signed in (set-up, new recovery codes, turning it off, `change_password`) is 400,
not 401: the app reads any 401 as an ended session and signs out, which a typo must not do. Only the sign-in's own
code step answers 401.

**Why:** the owner asked for it ("otp is asked to those that have it setup or required for admins"). Before, an
admin's password alone couldn't open the panel but did open the same account in the app, where changing its e-mail or
password takes the account, role included, away from its owner. One authenticator per account rather than one per
place means one phone entry, one set of recovery codes and one reset, and no way for the weaker of two to undo the
stronger.

### Free text a user stores has a ceiling: library notes 10,000 characters (2026-12-15 sweep)

Every free-text field the API stores had a `max_length` but a library entry's
private `notes`, which only the 20 MB body cap bounded. `LIBRARY_NOTES_MAX`
(`constants.py`, 10,000, five times a comment) caps them on `POST /media` and
`PATCH /media/{id}` (422 past it), and a Renar import cuts imported notes to the
same length (`import_limits.notes_text`) instead of refusing the file, as it
does for comments.

### The password alone never rewrites an address the authenticator guards (2026-12-15 sweep)

`POST /auth/change-unconfirmed-email` signs in with the username and password,
so for an account that turned an authenticator on (possible inside the
confirmation grace period) the password alone could point the account at
another address. It now takes an optional `code` and asks for it when the
account has an authenticator, the way the web account-deletion form does. A
request without a code gets 401 `code_required` and counts nothing: the app
can't know beforehand that the account has an authenticator, so its first,
code-less try must not spend a guess. A wrong code gets 401 "Wrong
authenticator code" and is counted against the account's code budget. The
signed-in `-session` route needed neither until 2026-12-29; now it asks for
[both](#another-address-takes-the-password-and-one-code-decided-2026-12-29).

### An upstream answer of the wrong shape: skip the field when storing, 502 when serving (2026-12-15 sweep)

TMDB, Open Library and Wikidata answers are JSON, so any field may come back
with the wrong type (a list where an object belongs, a number where text
belongs). Two rules:

- Storing (a title's sync, an episode list): each field goes through a typed
  reader (`upstream_fields.py`: `text_of`, `count_of`, `fits`, `dict_of`,
  `dicts_of`, `items_of`); a field of the wrong type, or too long for its column,
  is skipped and the rest of the row is kept, so one bad field never loses a
  title or an episode list.
- Serving (catalog details, seasons, search, trending, popular): an answer that
  isn't an object, or a field the response model can't take, is answered 502
  "The film catalog is unavailable", like an unreachable catalog, never 500.

The stored copy of such an answer is kept until it goes stale, so the 502
repeats until then (BACKLOG B40).

### An import is finished only once a new upload would be taken (2026-12-15 sweep)

The import worker marks its progress finished at the end of the run, then frees
the user's one-import claim in its `finally`. A client that uploaded again the
moment `GET /import/status` said finished could land in between and get 409
"An import is already running". The status now says `finished: false` while the
claim is still held (`routers/imports.py`, `_claimed`), so finished means a new
upload is taken.

### The test suite waits for the export worker before dropping tables

`export_queue` builds exports on one daemon thread. A test that requested an
export and ended at once left the build reading tables the next test's
`_fresh_db` was dropping, and Postgres broke the deadlock by failing the drop.
`export_queue.drain(timeout)` drops what is still queued and waits for the build
in progress (`_building`, changed under the queue's lock); `tests/conftest.py`
calls it before every drop.

### A forge's release answer is believed only for https addresses, read within caps (2026-12-15 sweep)

The update check shows the release page as a link in the admin panel and
downloads the files the feed names. `release_feeds` keeps a page or file address
only when it is `https://` with a host: a hijacked or broken feed can't put a
`javascript:` link in the panel or point the download at plain http. The `.b3`
(4 KiB, `MAX_CHECKSUM_BYTES`) and `.minisig` (`MAX_SIGNATURE_BYTES`) files are
streamed and refused past their cap, as the tarball already was, instead of
being held whole before the size check.

### A periodic task's row is written with one upsert (2026-12-15 sweep)

`task_runs` writes `periodic_task_runs` rows from the admin panel (switch,
interval) and from every task loop (`record_run`). Read-then-insert let two
first writes of one row both insert it and one fail on the key; every write is
now one `INSERT ... ON CONFLICT (task_key) DO UPDATE` of just its own columns.

## Clean-code limits in tests

The clean-code limits (40 lines per function, 4 parameters, no bool flag parameters, nesting of 3, complexity of 10)
apply to test helpers and test code in the same way as to application code. One exception is documented here.

**Exception: pytest-injected arguments.** A `test_*` function's arguments that pytest fills in (fixtures, and the
arguments of `@pytest.mark.parametrize` and `@hypothesis.given`) are dependency injection, not a parameter list. They
do not count toward the four-parameter limit, and a test that needs many fixtures keeps them as arguments. Any other
test function or helper counts its parameters normally.

**Why:** a test declares what it depends on by naming the fixture; wrapping those names in a bundle would hide the
dependency and make the fixture graph harder to read. Helpers receive their inputs explicitly, so their limits apply.

**How the limits were met in helpers:** a bool flag became two named helpers or a value (a `Literal`-style string or
a `NamedTuple` for a reference); a long parameter list became a frozen dataclass or a `**options` bag validated by
one; a long builder became a table of members (`tests/_gdpr_zip.py`); a fake's signature now matches the production
function it replaces.

### How the limits are enforced

`uv run ruff check` enforces the limits ruff can measure (`pyproject.toml`): complexity 10 (`C901`), 25 statements,
10 branches, 10 locals, nesting of 3, 6 returns, 5 boolean terms, and no unused or blanket `noqa`
(`RUF100`, `PGH004`). What ruff can't measure is checked by `tests/test_code_limits.py` (logic in
`tests/_code_limits.py`), which runs with the suite over `src/`, `tests/` and `alembic/`: at most 4 parameters and 3
positional ones, 40 code lines per function, 500 lines per file, and a reason after the codes of every `# noqa`.

**Exception: FastAPI-injected arguments.** Like pytest's, the arguments FastAPI fills in are dependency injection,
not a parameter list: every parameter of a route (`@router.get` and the other method decorators) and any parameter
whose default is a FastAPI marker (`Depends`, `Form`, `Query`, `Path`, `Body`, `Header`, `Cookie`, `File`,
`Security`). They don't count. ruff's `PLR0913`/`PLR0917` can't leave them out, so the parameter counts live in the
test instead of ruff.

**Reasons.** Anything over a hard stop carries its reason beside it: `# Size reason: …` on the line above a function
(or its first decorator), `# File-size reason: …` on a line of its own in a file. The check also reports a reason on
something within the limits, so a stale one goes. Every oversized file carries a reason that names the BACKLOG item
splitting it.

**How the backend was brought within them (2026-12-07):** a fourth positional parameter became keyword-only and is
passed by name; five or more became a value object (`Scope`, `Placement`, `Statement`, `SignedChallenge`, the
`_StatusChange` of a PATCH) or the whole object; long functions lost a step to a named helper; the migration tests
share one scratch-schema fixture (`tests/_migration_helpers.py`) and the query-count tests one recorder
(`tests/_query_count.py`). Two old migrations (`a1f4e9c30b77`, `c3a9f1d7e824`) had their `upgrade`/`downgrade`
cut into named helpers at their existing section comments: the same steps in the same order, so a database that
already ran them is unaffected. `tests/test_migration_split_titles.py` runs both ways of both with rows in place
(nothing else ran their downgrades); rows for a revision older than today's models go in through
`ScratchSchema.insert_old`, which writes only the given columns. Five autogenerated migrations whose `upgrade` is one
table definition after another carry a `# Size reason:`: applied history isn't refactored.

**Migration `c3a9f1d7e824` on Postgres:** written while the app ran on SQLite, it recreated the `mediatype` type the
initial schema had made, and wrote `media_type` as text into an enum column. A run from an empty database got past
the first only because SQLAlchemy remembers within one process that it made the type; a database stopped at
`2b07a12077a1` failed there, and any rows failed the second. Both are fixed (`postgresql.ENUM(…, create_type=False)`
for every use), which changes nothing for a database already past it.

**Finding every call a keyword-only change breaks:** an AST pass over the whole repo that lists every reference to
such a function *not* in call position (passed to `add_task`, `Thread(target=…, args=…)`, `pytest.param`, a
`monkeypatch` fake, a variable) found four that grep and the call-site sweep had missed. `Thread(args=…)` takes the
keyword through `kwargs={…}`.

**Pitfall when a parameter becomes keyword-only:** grep for the function's name in calls *and* wherever it is passed
as a value. `background_tasks.add_task(f, a, b, c, d)`, `asyncio.to_thread(f, …)`, `pool.submit(f, …)` and
`functools.partial` pass the arguments on positionally, so the call site has to name the keyword
(`add_task(send_confirmation_email, to, code, purpose, user_id=user.id)`), and a test fake standing in for the
function (`lambda *a: None`) has to take `**kwargs` too. Missing one only shows up as a `TypeError` when the
background task runs.

## The Rust server

Its own document is [rust-server.md](rust-server.md); these are the choices behind it.

### Recorded answers are the contract (decided 2026-12-25)

The Rust server must answer like the Python one, bugs that clients can see included, because the apps people have
installed read those answers. So nothing is ported from reading alone: `rust/scripts/contract.py` asks a real Python
server and writes down what it says, and the Rust tests ask the same and compare status, headers, body and what the
database holds afterwards. A route area is ported by recording it first. The alternative, one test suite run against
both servers over HTTP, would keep the Python server needed for every test run.

### One baseline schema, and alembic's version table (decided 2026-12-25)

An empty database gets `baseline.sql`, a dump of what the migrations make, and alembic's own version table with
the head's revision, and then the Rust server's own changes. Since the first of those (2026-12-27) the Python server can't be
started on the database any more, and `baseline.sql` stays as it is for good: what wrote it and compared it with alembic
(`baseline.py`, `cross_check.py`) is gone.

### The Rust server carries its database's changes, in alembic's table (decided 2026-12-26)

Someone who runs a server has one program and no checkout, so the program brings the database up to date itself:
`History::OURS` is the baseline and a list of changes in SQL, and `renar-server migrate` makes those a database lacks.
Which one it is at stays in `alembic_version`, where alembic wrote it. So today's database is taken over as it is, the
Python server goes on working on it, and that ends by itself with the first change made here: alembic doesn't know its
name and stops. sqlx's own migrations would need a table of their own that says the same as alembic's, or something
else.

- **All or nothing:** every missing change is made in one transaction, with the version. alembic could commit half of
  them (`autocommit_block`); here a test refuses `COMMIT` and `CONCURRENTLY` in a change. A new value of an enum can be
  added in the transaction, but only used by a later release.
- **The ownership check of `alembic/preflight.py` comes first**, with the same statement (a test compares them).
- **The server never changes an older database when it starts**: it refuses, and names the command. Starting by itself
  would skip the backup.
- **There is no way back in SQL.** A `downgrade` is written for every change and tried almost never, and one that drops
  a column can't bring its values back. The updater restores the dump it made a moment before, which works for all.

- **An index of a change is built with the server stopped**, inside the transaction, so not `CONCURRENTLY`. The first
  six changes take 18 s with a million accounts. On a larger database the operator can build the indexes before
  (`docs/rust-server.md`, "To change the schema").
- **The search for names needs `pg_trgm`.** It finds a part of a name by its groups of three letters; reading a million names
  took a second, now 2 to 85 ms. It is planned for each text, because one that nobody has and one that everybody has need
  different ways. Two letters that no name has still read all names, but in the index alone
  (`ix_users_shortest_name` holds the name too), which takes a third of the time. A name is also found by its key, in an
  index of the same kind: that finds it however it is spelt.

### No repository traits (decided 2026-12-25)

`renar-platform-database` has concrete methods with the SQL beside them, and the routes call them. A trait per
repository would have one implementation, and its fakes would hide exactly what goes wrong: constraints, locks, column
widths. Tests use a real PostgreSQL schema each, which takes a fraction of a second to make.

### Its own router and CORS (decided 2026-12-25)

axum serves the connections, but the choice of route is Renar's own (`routes.rs`, 100 lines): the first that fits wins,
a wrong method names only that route's method, `HEAD` isn't `GET`, and a missing or extra slash at the end redirects.
axum's router answers each of those differently, and so does tower-http's CORS layer with a preflight that fails.

The panel gets no CORS headers (decided 2026-12-28). A browser sends the panel's cookie along with a request of the web
app's page, which has the same site, so with them any script on that page could read the panel. Its own pages need none.

### Long bodies have places instead of a queue (decided 2026-12-28)

Up to 20 MB of pictures come as base 64 in JSON, so all of it is in memory until it is decoded: up to 60 MB with its copies.
Two places for an account let a phone and a computer send at once, and five in all stay within about 300 MB of a server with
1 GB. Whoever finds none is refused at once, since a queue would hold what it was meant to keep out. A place is held for 3
minutes at most while the body comes in: the connection's own limit only ends one that is still, not one that trickles.

### Mailed codes are counted in their own table (decided 2026-12-28)

An account has 10 codes mailed a day and an address gets 8, whichever accounts ask and whatever for: that is the hard most
that keeps an inbox from being flooded. By itself it would let a stranger use up all eight every day, and the owner of the
address could neither sign up nor confirm it. So two more limits are inside it:

- **An account asks for 3 codes a day to an address it hasn't proven**, whatever it wants there. One account alone can't use an
  address up, also not by naming it as its own unconfirmed one again and again.
- **Moves to an address get 3 of its 8, all accounts together.** Whoever wants to move there has another address and may be
  anybody. The other 5 are for the account that has the address and for a sign-up with it, however many accounts ask to move.

A move whose address another account has by now can never end. It is called off before a code is mailed for it (409), so it
takes none from the owner. What is left: several accounts that each sign up with the address, or name it as their own
unconfirmed one, and leave it again can use up all eight for a day. Nothing tells such a claim from the owner's, and every one
of those accounts had to pass the sign-up's own checks and limits. The price is that somebody who signs up can have the code
mailed twice more that day. With fewer than eight in all, two such strangers would be enough.

The day's count reads
`email_confirmation_codes`, which has each code anyway and keeps it a day after it expired. In memory a restart would forget
it, and a second server would have its own. Another table would keep more about people for longer. The one new column,
`address_hash`, is a BLAKE3 hash of the address's key, and goes with the code. The short limit (3 in five minutes) stays in
memory: a restart costs little there, and it also counts the tries that mail nothing.

### An authenticator ends the other sessions (decided 2026-12-28)

Whoever turns one on may do it because somebody else is signed in. A session from before it never showed a code, so all end but
the one that asked. That app expects no new token in the answer, so the server keeps the hash of the token it has
(`user_authenticators.kept_session`) and lets that one go on until it expires or the password changes. Turning the
authenticator off brings none back.

### Spaces don't make another name (decided 2026-12-27)

`Ada Lovelace`, `AdaLovelace` and a name with a wide space look the same in a list, and anyone could take the other one.
The Rust server's key of a name has no spaces at all. `0008_account_keys` makes the stored keys again, those of released
names too. If two accounts would then have one name it changes nothing and gives the numbers of both, not their names,
because the message goes to the log: an admin renames one and starts it again. Everybody keeps the name as they typed it.

### An address has a key too, but keeps its ASCII letters (decided 2026-12-27)

`users.email_key` (`email_key` in `rust/crates/model/auth/src/name.rs`) is what no two accounts share, and what every
lookup compares: NFKC, case folded, and every letter **outside ASCII** replaced by the one it looks like. So nobody signs up
with `jоhn@…` (Cyrillic `о`) beside `john@…`. ASCII characters are never replaced, unlike in a name: `john1@` and `johnl@`,
or `m` and `rn`, are different mailboxes of different people, and refusing one would lock its owner out. Mail goes to
`email`, the address itself, never to the key.

- **Every place reads an address by the rule of the sign-up** (`typed_email`): signing in, the panel, the commands. An
  accent typed in two pieces, a capital or a domain in its `xn--` form is then the same address. An old address that the
  rule refuses today is still found as it is.
- **The database makes the key of an ASCII address** (a trigger), since that is the address in small letters. It has no table
  of look-alikes, so the key of any other is given by the server, and a migration step in Rust (`schema/keys.rs`) makes
  those of the accounts there are. Two that would be one stop the migration, with their numbers.
- **The list of testers compares the address itself**, not the key: premium isn't for somebody whose address only looks like
  an invited one.
- **"Email already taken" costs a mail.** The answer tells who has an account, so changing one's address claims the slot of a
  code before looking, and there are three in five minutes.

### Usernames are folded with Unicode 16.0 (decided 2026-12-25)

`users.username_key` is stored, so what a name folds to may not change with a library. `unicode-normalization` is
pinned to the version that knows Unicode 16.0, and case folding comes from a table written by the Python that made the
stored keys. A test folds every character there is and compares with Python. Moving to a newer Unicode needs a
migration that makes the keys again, as `username_key.py` says.

### E-mail addresses are lower-cased with Unicode 16.0 too (decided 2026-12-25)

`users.email` is stored lower-cased and unique, so two servers that lower-case differently would let one address have
two accounts, or lock its owner out. The Rust toolchain's own `to_lowercase` follows whatever Unicode it was built
with: it already knows the 28 capitals of Unicode 17. So lower-casing reads the same table as the usernames
(`data/folding.txt`, its `lower;` lines), made by the Python that wrote the stored addresses, with the one rule that
depends on a letter's place: a capital sigma at the end of a word. A test lower-cases every character there is and
compares with Python. As with usernames, a newer Unicode needs a migration.

### The contract server is a program of its own (decided 2026-12-25)

The contract's checker needs routes that empty the database and give anyone a role. `renar-server` can't have them:
they are in `renar-contract-server`, a crate nothing else in the workspace names (`tests/apart.rs` fails if one does),
and it puts them in front of the ordinary server instead of adding them to it. No environment variable, cargo feature
or file turns anything on, because a feature that one crate asks for is on for the whole build. What differs from the
real server enters as arguments: `renar_server::prepare_with` takes the services outside it (`Outside`), and
`renar-server`'s own `main` has only `prepare`, which takes the real ones. The contract server also refuses a database that
isn't on this PC or isn't named as a scratch one, and works in a schema it makes itself. A test asks the ordinary
server for each of the routes and gets 404.

### No transaction is open while a catalogue is asked (decided 2026-12-25)

TMDB may take ten seconds and the database has few connections, so a route reads what it needs, lets go, asks, and
begins again. What it read may have changed by then: it takes the title again with `hold_title`, which follows a title
that was joined to another, and refuses when it is gone. The Python server does so in some places, such as adding a
title; the Rust one does it everywhere, so a season's episodes are kept even when the request that wanted them fails
later.

### Each area got its crate before it was ported (decided 2026-12-25)

Every area is ported now. Several people did it at once, and what they would all have edited is the workspace's
`Cargo.toml`, the route list, the server's own `Cargo.toml` and the database crate's `lib.rs`. So each area had its crate
and its SQL module from the start, named in all four, with no routes in it. What several areas need is in
`renar-api-titles` and `renar-api-shared`, written before the split. A route the order of the areas would hide is caught by a test (`every_route_can_be_reached`), not by whoever
merges.

### Each periodic task of the Rust server has a loop of its own (decided 2026-12-25)

The Python server does the same with asyncio tasks. A shared queue would let a scan of every title, which takes hours
when TMDB is slow, hold up the deletion of accounts, which the privacy policy promises. A run reads only numbers first
and takes one title, account or export at a time in a transaction of its own, because production has about 150 MB free
and other requests want the same rows. A failure or a panic ends the run, is written in `periodic_task_runs`, and the
task tries again after its interval. At a stop the loops are dropped where they are, except for what changes the
database and the disk together (an account with its pictures, an export with its file): that runs apart
(`to_its_end`) and the server waits for it, up to 5 seconds.

### The Rust server's commands are part of the server (decided 2026-12-25)

`renar-server site-task …` instead of forty small programs: production then gets one file, and a command can't be of
another version than the server beside it. A command never makes or changes tables, because an empty database there
means a wrong address, and never writes in the daily log files, because two programs would both start a new one at
midnight. It doesn't read `.env`; whoever starts it loads the server's environment.
### Archives are read in the server itself (decided 2026-12-25)
The Python server reads an uploaded archive in a process of its own, because py7zr can't be bounded any other way: the
process is killed at its memory or time limit. In Rust the reader is a thread of the server, and each limit is kept
where the resource is used:
- **Memory.** The live server has about 150 MB to spare, so nothing is read whole. The upload and what is unpacked are
  files, JSON is read one row at a time and a table one line at a time, both with a limit on the row. A 7z's packing
  is checked before a decoder is made: LZMA or LZMA2 with at most the x86 filter, a dictionary of 32 MB at most, and a
  list of files of 16 MB at most. sevenz-rust2's own limit isn't enough: it allows several dictionaries in a chain.
  The form itself is taken in one piece at a time (`paced.rs`), because multer keeps whatever has arrived. Measured on
  2026-12-25 with a debug build on Windows: with a library of 60 MB, 620,000 comments, 330,000 episodes and an upload of
  200 MB one after the other, the server never took more than 41 MB, 20 MB of which it takes when idle. A picture takes
  more: it is decoded by the rules of any uploaded picture, which allow 50 million pixels.
- **Unpacked size.** What an archive says it holds is added up first (512 MB, 50,000 files, no name twice), and what
  comes out is counted again (64 MB at once), because the first number is the uploader's.
- **Time.** Reading has a minute. The clock is looked at with every read of the archive and every piece unpacked, so
  neither an archive that sends its reader back and forth nor one that unpacks without end goes on.
- **One person can't block the others.** One archive is read at a time, on a thread that answers no request, and each
  account has one import at a time, counted from the moment its upload begins. Uploads in progress and those kept for
  running imports have a room of their own on the disk each.
- **Stopping.** When the server stops, or whoever asked is gone, the reader is told so and ends at its next look at
  the clock. What it leaves on the disk is deleted when the server starts.
- **Crashes.** A panic in a crate that unpacks means a damaged file and nothing else. The tests change each byte of a
  small archive in turn.
A process would add a second program to install, a protocol between the two and some 10 MB for each reader, and would
bound only what the list above already does. What it would still protect against is a fault that ends the whole
process. Safe Rust leaves that to running out of memory or stack, which the limits and the depth-limited JSON reader
are there for. In the crates that open archives (sevenz-rust2, lzma-rust2 and zip), two places that see a stranger's
bytes aren't safe Rust, and both were read for this decision: a loop of the LZMA decoder in assembly
(`decode_direct_bits` in lzma-rust2, which sevenz-rust2 always turns on), which holds its place to the end of a buffer
of fixed length, and zip's headers (`format/blocks.rs`), which are read as plain numbers of fixed length. They are
worth another look when either crate is updated. csv, flate2 and the checksum crate have some too, which wasn't read.
A name in an archive is only ever compared with the names an export has. No path is made from one.

### The Rust server is updated by a program apart from it (decided 2026-12-26)

The panel's **Update** button stays (the owner's decision): whoever runs a server of their own has no other way. But a
compiled server isn't updated by changing files under a reloader, and the server that answers the internet must not be
able to replace itself: whoever breaks into it would stay in it for good. So the button only leaves a request, and
`renar-server update`, started by systemd with rights of its own, does the work. How to install both is in the
[user guide](user-guide.md#install-the-rust-server-on-linux).

**What each side may do**

| | The server (`renar`) | The updater (root) | PostgreSQL's programs (`renar-postgres`) |
|---|---|---|---|
| Answers the internet | yes | no, it only asks the forges | no |
| May write | its own folder, and `asked/` | the program and `/var/lib/renar-update` | nothing |
| May start and stop services | no | yes | no |

**What an attacker could try**

- **From inside the server, install something.** All that a request says is that the file changed. The updater never
  opens it, nor anything else in a folder the server can write, so no path, link, address or version comes from there.
  It finds the release itself. What can be had that way is an update to the newest signed release, which is no harm,
  or many requests, which systemd limits.
- **From inside the server, reach the updater's files.** The program, the environment file, the journal and the dumps
  are root's, and the updater refuses to begin when the program, its own folder or any folder above them can be written
  by another account. The dumps can't be read by the server either.
  What the updater makes is its own from the first moment, also in a folder whose default ACL opens new files to
  others: nobody can change a program between its check and its first run.
- **From inside the server, through the database.** The updater dumps and restores what the server's role wrote, and
  that role can name a function as it likes. In older versions of `pg_dump`, such a name could become a command of `psql`
  and run as whoever restores (CVE-2025-8714, CVE-2025-8715). Two things stand against it, because the next hole of the
  kind isn't known yet: `pg_dump`, `pg_restore` and `psql` run as `renar-postgres`, an account that owns nothing, may
  write nowhere, and gets neither the server's keys nor a file but the open one it needs; and a script that doesn't begin
  with `\restrict`, which forbids `psql` every further command, isn't played. That is tried before the server is
  stopped, so an old client means that nothing happens.
- **From inside the server, hold on to the database.** Its role can take any lock on its own tables. The updater waits a
  minute for a lock, and only when that is what fails does it stop the server for it. Once the server is stopped, it ends
  every other session of that role in the database, whatever it holds: one that holds nothing yet could take a lock a
  moment later. An administrator's `psql` or a backup under that role ends too, which the user guide says.
- **On the same computer, answer for the new version.** While the server is away, any account can take its port and say
  what the updater hopes for, so a version that doesn't work would stay. An answer counts only when the service is
  active, has the same process before and after it, and every socket that listens there belongs to that process's
  account. The last is what holds: a service that runs but hasn't opened its port yet leaves it to others.
- **With a forge, or on the way to it.** The version, the name and the BLAKE3 hash of the program are signed with the
  release key, and the signature is checked against the keys inside the installed program before the program is
  downloaded, and against its bytes afterwards. No setting adds a key. Two forges must agree on the newest version
  while both answer.
- **With an old release that is really signed**, to bring back a hole that was closed. Only a higher version than the
  installed one is installed, and the signature says the version.
- **By hiding a new release.** A forge that is broken into can go on saying that the old one is the newest, if the other
  one doesn't answer. Nothing here can tell; the panel shows the version and when it was last checked.
- **With the release key.** Whoever has it has every server that updates, as root: the updater of the next update is
  the program of this one. It was the server's own account with the Python server. So the key stays off the forges, and the
  program that is signed is built on the maintainer's PC, not by a forge's machine, whose work the key would only
  vouch for blindly.
- **On the same computer, by looking.** The database's password reaches `pg_dump` and `psql` in the environment, never
  as an argument, also when `DATABASE_URL` has it as `?password=`, and the status, which everyone may read, never quotes what these programs or the database say. That goes to the
  journal of the service.

**What can go wrong**

- **At any moment, the power.** Before anything is changed, a journal says how things were and how they shall be. Every
  file is written beside its place, flushed, and renamed. Whoever runs the updater next looks at the installed program
  and at the database's revision, not at a list of steps done: if both are the new ones, only the check was missing;
  otherwise the dump and the old program are put back, whichever isn't there. `renar-update-recover.service` does so
  when the computer starts and whenever the updater dies.
- **Going back that fails too**, as when the disk is full. The server may be away until somebody mends it, maybe hours later,
  so `renar-update-recover.service` tries every two minutes without a limit, and ends when the journal is gone. It used to
  stop after 20 attempts, and systemd then refused a start by hand as well. More often would only write the same dump again.
- **A migration.** The new program makes it, because only that has it, with the server stopped. It is one transaction. If the program
  is killed in the middle, the updater waits for the database's own lock before it looks at the revision, so a
  transaction that is still being undone, or that was committed after all, isn't mistaken.
- **A new version that doesn't work.** It has two minutes to answer `GET /` with its version. Then the old program and,
  if it was changed, the database come back. The dump is made after the server has stopped, so nothing written before
  the update is lost. What the new version accepted before it was given up is kept in a second dump beside the first,
  whose name the panel shows. When that one can't be written, nothing is put back: a person has to make room first.
- **A server that listens somewhere else.** A good new version would be looked for in the wrong place and taken back, and
  so would the old one. So the running server has to be found first, as the version it is. Where it listens is said once,
  in `SERVER_HOST` and `SERVER_PORT`, which both read.
- **Two at once.** The kernel's lock on a file, which goes with whoever holds it. The Python server's went by the age of
  a file, because its helper had no process to hold one.
- **No room.** What the program and the dumps need is looked at first, and running out all the same is a failed step
  like any other.

**Why root.** It has to write a program the server can't, and to stop a service. An account of its own would need rules
for polkit, which many servers don't have, and would be root in all but name: it chooses what the service runs. Its file
system is read-only but for two folders, it can get no new privileges, and of root's capabilities it keeps the three that
let it start a program as another account and end it (`CAP_SETUID`, `CAP_SETGID`, `CAP_KILL`). That gives it nothing it
didn't have: who may start services may start one as anybody.

**Why an account of its own for PostgreSQL's programs, and not `DynamicUser=`:** systemd would have to start each of them
as a service, and a password given to a service can be read by every account of the computer (`systemctl show`).

**Why no TLS to a database on the same computer, unless the address says so:** sqlx, which the server speaks with,
tries TLS first when no `sslmode` is named, as `psql` does. But when the handshake fails, such as with an X.509 v1
certificate, or a `hostnossl` rule refuses it, `psql` tries again without TLS and sqlx gives up. The Python server got
in there, and nothing is gained by encrypting what never leaves the computer. To another computer, giving up is right:
going on in plain text should be somebody's decision, so the error names `?sslmode=`. Where the connection really goes
counts (`hostaddr` before the host), and `PGSSLMODE` counts as naming a mode, because PostgreSQL's programs read it too.

**Why `GET /` and not `/health`:** `/health` answers `{"status": "ok"}` and nothing else, and clients read that. `GET /`
says the version, which is what shows that the new program answers and not the old one. A server that answers it has
read its settings and found its database at the right revision, or it wouldn't have started.

### A request's work follows its answer, not anyone's history (decided 2026-12-27)

Many people at once should need more computers, not other code. So a request reads as much as it answers, however long
someone's history or however popular a title is. What was measured is in the changelog.

- **How many connect** is a setting, `SERVER_MAX_CONNECTIONS` and `DB_MAX_CONNECTIONS`, because it follows from the
  computer's memory and the database's cores. The defaults are what fits today's small server. The limit of one address
  stays fixed: it is about how many people share one, not about the computer.
- **Live events** are found by account in one map. A session takes itself out when it closes, so nothing ever walks over
  the others. The map isn't split into parts with a lock each: a lock held for less than a microsecond is no queue, even
  with a few hundred thousand sessions, which is more than one copy of the server can hold.
- **What an answer shows is read, and written once a day.** The date a title or a person was last seen is for the
  cleanup, which counts in weeks. Writing it each time made everybody who opened the same list wait for the others' rows.
  One statement finds the known ones and writes the rest, so two answers that show a new title at once still give it
  one number. A title that lacks a year or a poster takes it at once, and so does a person a new name or photo. What is
  only read isn't locked any more: whoever then points at the title takes it with `lock_title`. A title seen within
  the last day is only read, so it spends no number of `titles.id`. A new one spends one, and so does a known one that
  is written again, once a day at most.
- **A list doesn't load episodes.** For each entry the database looks up the last episode seen, the next one and the
  size of their seasons (`library/positions.rs`), and the counts of episodes shown and left are worked out per entry too. The rule
  of what comes next is in that statement and nowhere else. Counting with one join over all series was as fast when
  PostgreSQL guessed right, but it reads the whole table of episodes when it takes the page for larger than it is.
  Storing the next episode per entry would save little more and need care at every change of an episode.
- **A search in a library** asks for each of its titles whether a stored name fits. It takes time by the size of that
  library, which one person fills, and not by the number of titles stored. A table of names with an index would only
  pay for libraries of many thousands.
- **The feed** takes the newest entries of each account followed, no more than the page and those before it, and merges
  them. Each account's come from an index in order, so the size of a library doesn't count, but the number of accounts
  followed and how far down the page is do. A feed written in advance for each reader would cost a write per follower at
  every change. It has a row of its own with the fields it shows; before, it made the whole answer of an entry, with
  genres, authors and episodes, to pick fifteen of its fields.
- **Profiles show the stored watch time** (`users.total_watch_minutes`), which the triggers keep. They used to add it up
  from the library at each view, a second way to say the same.
- **The log has a thread of its own**, with room for 10,000 lines. A full queue loses lines, and says how many, because
  a slow disk must not hold up answers; waiting would stop all of them at once. At the end the server gives the last lines
  5 seconds. A line is dated when it is made, not when it is written. Commands still write to the console directly: they have
  nobody to hold up and may end right after a line.
- **Statistics are worked out where the request is answered.** Moving them to a thread of their own was considered: once
  the weekday of each watch was no longer written out as text, five thousand watches take 1 ms, less than
  what a small server gains by moving them. What still grows with someone's history is reading it from the database.

- **Finishing a series doesn't wait for its catalogue.** All of its episodes have to be known to be marked, and asking for
  thirty seasons one by one takes as long as TMDB likes. The request gives it 3 seconds, marks what is known and answers.
  The rest is noted in `late_seasons` in the same transaction, fetched beside the requests and marked with the date of
  finishing (`api/library/src/finishing.rs`). It is a row and not a task in memory, so that a server stopped in between
  goes on with it. It is tried every 10 minutes for a day. Whatever the owner then says of the series deletes the row, so
  nothing is marked in a series they took up again. Taking the mark off an episode is such a word: a later try would
  mark it again. A series whose number of seasons nobody knows (it was added while TMDB was away) isn't known whole
  either: its details are asked for first. All that one request asks of a catalogue ends at the same moment, 3 seconds
  after it began, and what is on its way by then is stored all the same.
- **One asks for the list of streaming services, and the others don't wait.** A list older than a day is given while a new one
  is fetched, and for 30 seconds after a failure nobody asks. Holding a lock during the question made every screen with
  that list wait for TMDB one after another.
- **Whose badges a catalogue's change concerns** is asked from the few titles that changed lately
  (`ix_title_fact_changes_changed_at`), each looked up in the library, not from the library of thousands.

### Whoever writes a watch holds the account first (decided 2026-12-27)

A watch changes two rows of its owner: the minutes in `users` and the line in `badge_dues`. One request that took them in
one order and another in the other waited for each other until PostgreSQL ended one of them. The rule is: accounts first, in
order of `id`, then anything else of theirs. The triggers of `0006_badge_dues` lock them themselves
(`FOR NO KEY UPDATE`), because a statement that inserts a watch doesn't know of either row.

### Another address takes the password and one code (decided 2026-12-29)

Whoever changes the account's address proves to be its owner with the password, and with a code of the authenticator when
there is one, every time and also when signed in (`api/account/src/owner.rs`). Then one code goes to the new address. When it
is confirmed, the address before gets a letter that says so, without naming the new one; not if that address was let through
without a code, since it may be a stranger's. One that an operator typed counts as confirmed, so it does get the letter. An
account that never confirmed its address gets the new one at once, from the profile too, so an address waits
(`pending_email`) only beside a confirmed one, and a refused sign-in always knows where its code goes. An operator who changes an address in the panel or with `user-edit` signs in for
that, and mails nothing.

**Why:** the first code used to go to the present address, and only then one to the new. Whoever could no longer read the
old address, or had mistyped it, could never leave it, which is when somebody most wants to. And a session alone began the
change. The password covers both: it is asked where a session may be a stolen token's or an unlocked phone's, and it
doesn't depend on a mailbox. The letter at the end is what is left of the old check: an owner who didn't ask hears of it.

A missing or wrong proof is a 400, never a 401, which the app takes for the end of the session. The proof is checked before
whether the address is free, so a stolen token can't ask who has an account either. The account is held when the move is
written, and an authenticator turned on or off since the proof asks for another.

`0019_one_code_to_move` calls off the changes that waited: they were begun without the password.

### Episodes that got out before their air date (decided 2026-12-29)

A leak is a second, earlier air time, and only for the accounts that ask for it (`users.shows_leaks`, off at first). Everybody
else goes by the official dates, and no answer tells them that anything leaked: a refusal to mark such an episode reads as for
any other that hasn't aired. A leak is a row of `episode_leaks`, by series, season and number and not by the episode's row,
which a catalogue may take away and give again.

- **One condition says what is out** (`platform/database/src/library/out.rs`), and every statement that asks whether an episode
  aired takes it from there: what is next, the counts, the positions, marking, finishing a series.
- **What was watched early stays**, also when the setting is turned off or the leak was false. It counts in what its owner
  watched, but can't stand for one of the episodes that are out, so a status or a number of episodes left isn't wrong.
- **What others see depends on the air date alone.** A watch, a grade or a place of an episode that hasn't aired is told to nobody but
  its owner before that day, whether its leak is open, closed or waiting, or nothing is known of one. The entry is in
  their feed and in a library that they open as it was before that watch, in the same place: a row that goes tells as much as one that changes. A
  comment doesn't say that its writer saw the episode, and the grade isn't among the community's. A level of On air or Binge names the show,
  so others don't see one that only early watches are enough for, nor in the picture of a year a series seen only early. The minutes
  of a profile and the badges that name no show aren't corrected: they don't say which episode it was.
- **An episode without a day, or that its catalogue doesn't list any more, hasn't aired if a leak of it is known.** Of any other
  nobody can say that it hasn't, so nothing is hidden.
- **What others saw before an early watch is kept** (`early_statuses`): the status and the date of change, because the new ones don't tell
  what they were. Somebody who was watching a series without a mark, or had paused it, stays so for others. The kept date is for as long
  as nothing else dates the entry: a grade or an ordinary watch afterwards moves it as ever. What was kept counts while one of the marks
  it was kept for is hidden, not up to a day: a catalogue puts days off, and a later early watch is another matter.
- **That somebody watches or finished a series isn't told while it has an early watch**, even if they say so themselves. The app's "next
  episode" marks one and then says by itself that a paused series is being watched, and that would tell. That they pause it, drop it or
  want to watch it is told at once.
- **Without an early watch others see what is stored**, field by field. Nothing is worked out again but for two things that tell of an
  episode that hasn't aired: progress typed in up to one, and a finished series that a leak opened again.
- **Progress that is typed in is taken as it is** and may count episodes that haven't aired; others see as many as have, and the last of
  them as the place. A number is only cut when every older season is known, as it says nothing otherwise. Its date of change isn't
  corrected.
- **An import keeps early watches**, with the setting off too and without any leak: it brings back what somebody already had, and nothing of it is
  lost. They earn no badge, as nothing in a file does, and others hear of them on the air date. An entry that came with nothing else isn't
  begun for them.
- **A leak alone changes nothing for others.** Whoever finished an ended series has one episode more when it leaks, and is watching it
  again; others see the status by the official dates, worked out when they ask. Such a change, by a leak or by turning the setting on
  or off, doesn't date the entry (`unsettled_titles.by_leak`), or it would come first in feeds. Whoever turns the setting on or off has
  only their own entries looked at (`unsettled_accounts`), not those of everybody who follows the same series.
- **When two titles turn out to be one**, the last decision about a leak stays, and any before none.
- **A leak is told as one until the air date begins where its reader is** (`leaked_at`, `next_leaked`), though the counts have the
  episode as aired from its day in UTC.
- **No notification for a leak**, and on the air date none to whoever saw the episode already.
- **`/upcoming` keeps the official dates**, as it is a calendar of them.
- **Two have to agree before the server opens one by itself**: two uploaders of subtitles, among whom all without a name are one,
  or one upload and a listed release. Only what is dated more than 24 hours before the air date begins in UTC counts, because ordinary
  releases come up to 18 hours before it, and not more than 60 days, since some subtitles are of another episode and years older. Anything less waits for an admin, and what
  an admin refused the server never opens again.
- **The badges count from when Renar opened it**, not from the first sign: nobody could mark it before. When a leak is closed,
  the levels that only it was enough for are deleted when the badges are next worked out from the whole history, which a closed leak
  brings about for whoever tapped the episode while it was open. One that is opened again counts from then on.
- **It is asked only through a SOCKS5 proxy that resolves the names** (`LEAKS_PROXY_URL`), by a client that ignores the
  environment's proxies and doesn't follow redirects. Without the proxy there is no client, so nothing can go directly by mistake.
- **Of an answer three things are read**: the moment, the episode, and a number that tells uploaders apart. No name of a release or of
  a person leaves the crate (`outside/leaks`), not to the log either, and only the moment of the first sign is stored.
- **The dates of OpenSubtitles are the time of Madrid**, though they end in `Z` (checked against releases whose moment is known), and are
  read so (`outside/leaks/src/madrid.rs`). Its uploader 3282 ("os-auto") stands for all that came from its old site without an account, so
  it counts among those without a name.
- **Asked for are the shows of whoever shows leaks**, each season in one request where the answer has room: every hour for what
  airs within 14 days, once a day up to 60 days ahead. A service that answers 429 is left alone for as long as it says.

**Why its own table and not a column of `episodes`:** a season that is fetched again writes those rows, and the leak has to outlive
them, with who decided and what was refused.
