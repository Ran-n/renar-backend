<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/08/27 09:52:03.159327
+ Revised: 	2026/12/29 23:41:39.741251
-->

# Data Safety Audit

[README](../README.md) · [User guide](user-guide.md) · [Development guide](development.md) · [API reference](api.md) · [Environment variables](environment-variables.md) · [Anti-abuse](anti-abuse.md) · [Design decisions](design-decisions.md) · **Data safety audit**

Lists every field about a person that Renar's server stores, why, and how long it is kept. Written to be used field by field
in Google Play's Data Safety form and Apple's Privacy Nutrition Label when the apps are submitted: see the publishing items of
`TODO.md`. What users read is the [privacy policy](privacy-policy.md): whoever changes one of the two checks the other.

**Scope:** the database of the Rust server (`rust/crates/platform/database/migrations/`: `baseline.sql` and the changes up to
`0020_badge_ladder`), its files, its logs and its backups. The tables have the names they have in the database. At the end
are [the tables that hold nothing about a person](#tables-without-personal-data), so that every table is in this document.
"The account" as a retention means until the account is deleted (see [Account deletion](#account-deletion)).

## Account

Table `users`, unless another is named.

| Field | Purpose | Retention |
|---|---|---|
| `id` | Number that everything else points at | The account |
| `username`, `username_key` | Public name, sign-in; the key is the form in which two names count as the same | The account, then see `released_usernames` |
| `email`, `email_key` | Sign-in, and the mails under [Third parties](#third-parties-data-is-shared-with); the key is the form in which two addresses count as the same | The account |
| `pending_email` | The new address while a change waits for its code | Until confirmed, cancelled or the account |
| `email_confirmed`, `email_confirmation_bypassed` | Whether the address was proven, or didn't have to be | The account |
| `password_hash` | Authentication (bcrypt, never the password) | The account |
| `password_changed_at` | When the password last changed: sessions from before it have ended | Until the next change or the account |
| `terms_accepted_at` | When the sign-up box was ticked: the Terms, the privacy policy and being 14 or older. Empty for an account the operator made | The account |
| `created_at`, `last_active_at` | Age of the account, usage counts in the panel | The account |
| `avatar_id`, `background_id` | Pictures of the profile, uploaded (see [Files](#files)) | Until replaced, removed or the account |
| `language`, `show_original_titles`, `theme`, `home_hero_enabled`, `home_on_launch`, `home_progress_style`, `home_season_color`, `home_series_color`, `episode_label_style`, `ring_color`, `name_color`, `countdown_colors`, `status_colors`, `has_seen_welcome`, `shows_leaks` | Preferences, the same on all of the person's devices | The account |
| `premium_until`, `verified`, `verification_requested` | Premium, the verified mark and a request for it | The account |
| `tester_since` | When a tester of the closed test got lifetime premium and the public mark | The account |
| `banned`, `ban_reason` | Suspension; the reason names the admin who did it | Until lifted or the account |
| `deletion_requested_at` | When its owner asked for the deletion | Until a sign-in cancels it, or the account goes |
| `total_watch_minutes` | Total watch time, for the profile and the ranking, worked out from the library | The account |
| `follow_counts` (`followers`, `following`) | The two numbers of the profile | The account |
| `review_whitelist` (`user_id`, `created_at`) | Who may write reviews, and since when | Until withdrawn or the account |
| `released_usernames` (`username`, `username_key`, `released_at`, `user_id`) | A name given up is kept from others for a time. After a change `user_id` says whose it was, so that its owner can take it back; an account keeps its last five. After a deletion only the name and the date stay | The username cooldown, 30 days unless set otherwise (task `account_purge`) |
| `tester_invites` (`email`, `created_at`) | Address of an invited tester without a confirmed account, so that the perks reach them | Until an account confirms the address, or the operator removes it |
| `legal_notices` (`user_id`, `document_date`, `applies_on`, `notified_at`, `emailed_at`, `created_at`) | Which change of the Terms or the policy the account was told of, in the app and by mail, and from when it applies | The account |

## Signing in and the authenticator

| Field | Purpose | Retention |
|---|---|---|
| `user_authenticators.secret_enc`, `pending_secret_enc` | Secret of the authenticator, and of one being set up, encrypted (AES-256-GCM; the key is a file outside the database) | Until turned off, reset or the account |
| `user_authenticators.last_step` | Time step of the last code used, so that no code works twice | Same as above |
| `user_authenticators.version` | Counts the changes, which end the sessions of the panel | The account |
| `user_authenticators.sessions_since`, `kept_session` | When it was turned on, and the hash of the session that did it: every other older session has ended | The account, also once it is turned off |
| `authenticator_recovery_codes` (`code_hash`, `used_at`) | The ten recovery codes, as hashes, and when each was used | Until replaced, the authenticator is turned off or reset, or the account |
| `email_confirmation_codes` (`code_hash`, `purpose`, `attempts`, `created_at`, `expires_at`, `consumed_at`, `address_hash`) | Mailed codes, as hashes, wrong tries, and a hash of the address each went to, which limits the codes an address gets in a day | A day after they expire (task `email_confirmation_cleanup`) or the account |
| `login_events` (`user_id`, `created_at`) | When the account signed in, for the panel's chart. No address is kept | 400 days (task `account_purge`) or the account |
| `turnstile_widget_sessions` (`id`, `token`, `created_at`) | The page with the bot check at sign-up: a random number and Cloudflare's token, tied to no account | Until used; one over 10 minutes old is void and goes when the next begins |
| `admin_accounts` (`user_id`, `role`, `granted_at`) | Who is a moderator or an admin | Until the role is taken away or the account |
| `admin_devices` (`user_id`, `name`, `public_key`, `created_at`, `last_used_at`, `acknowledged_at`) | Phones paired with the admin app: their name, key, and when they were paired, last signed in and were confirmed | Until removed, the authenticator is reset, the role is taken away or the account |

The session itself is a signed token on the person's device; the server stores none. The panel's is in a cookie.

## Library and watch history

What hangs from an entry (`media_items`) goes with it: when its owner removes the title, and with the account.

| Table | Purpose | Retention |
|---|---|---|
| `media_items`: `title_id`, `status`, `rating`, `notes`, `url`, `is_favorite`, `current_season`, `current_episode`, `episodes_watched`, `created_at`, `updated_at`, `last_watched_at` | A tracked title and where its owner is with it | The entry |
| `media_items`: `custom_poster_image_id`, `custom_backdrop_image_id`; `episode_custom_stills` | Pictures its owner chose for the title and its episodes | Until replaced, removed or the entry |
| `media_items`: `pages_read`, `edition_pages`, `edition_id`, `edition_source`, `wanted_edition_id` | Progress in a book, the pages of the reader's copy, its edition and how it was chosen (guessed, picked, ISBN) | The entry |
| `media_items`: `renar_trackers_at_add`, `tmdb_votes_at_add` | How many people had the title when it was added, for a badge to come | The entry |
| `episode_watches` (`season`, `episode`, `rating`, `watched_at`, `utc_offset_minutes`, `date_origin`, `provider_id`, `screen`) | First watch of each episode and its grade: when, by which clock, how the date came about, on which platform and which screen | Until unmarked or the entry |
| `watch_events` (the same fields, `is_initial`) | Every watch and rewatch | Same as above |
| `season_ratings` (`season`, `rating`, `created_at`, `updated_at`) | Grades of whole seasons | Until taken back or the entry |
| `status_changes` (`status`, `changed_at`) | Each status and since when | The entry |
| `late_seasons` (`watched_at`, `utc_offset_minutes`, `next_try`) | A finished series whose episodes are still to be marked | A day at most, or the entry |
| `early_statuses` (`status`, `watched`, `changed_at`, `updated_at`, `last_mark`) | The status and the date of change that others go on seeing of a series with a watch from before the air date | The next change of its watches after the air date, or the entry |
| `told_episodes` (`season`, `episode`, `told_at`) | Which new episodes its owner was told of, so that a deleted notice isn't made again | 30 days or the entry |
| `unguessed_books` | Books whose edition is still to be looked for, and when that last failed | Until looked for or the entry |
| `lists` (`name`, `created_at`, `updated_at`), `list_items` | Lists, which only their owner sees | Until deleted or the account |
| `user_badges` (`badge_code`, `title_id`, `tier`, `earned_at`, `seen_at`, `completed_at`, `showcase_position`), `user_badge_titles` | Badges, the titles they are about, when one was first complete and which are shown first; others see them on the profile | The account |
| `user_streaks` (`last_day`, `run_days`, `longest`) | The daily streak; others see it on the profile | The account |
| `badge_dues`, `badge_evaluations`, `badge_completions` | Whose badges are to be worked out, when they last were, and until which day someone has all of a show that a badge asks for | The first until done; the account |
| `episode_watches.from_export` | Whether a watch came from a file of Renar's own export, which earns no badge | The entry |
| `owed_watch_minutes`, `accounts_to_recount` | Accounts whose watch time is to be corrected after a title changed: their number and minutes | Until handed out, usually seconds |

**What others see:** any signed-in user who isn't blocked, either way, sees the profile and the whole library (`GET /users/{user_id}/media`,
a page at a time), without the notes, the link and `last_watched_at`. No setting hides them. A suspended account shows nothing.

## Social

| Table | Purpose | Retention |
|---|---|---|
| `comments` (`text`, `title_id`, `season`, `episode`, `parent_id`, `created_at`) | Comments on titles and episodes | Until deleted by the author or a moderator, or the account. One that others answered stays without author or text |
| `reviews` (`text`, `rating`, `title_id`, `created_at`, `updated_at`) | Reviews | Until deleted by the author or a moderator, or the account |
| `comment_likes`, `review_likes` (`user_id`, `value`) | Likes and dislikes | Until taken back, what they are about goes, or the account |
| `follows` (`follower_id`, `followed_id`, `created_at`) | Who follows whom | Until undone or either account |
| `user_blocks` (`blocker_id`, `blocked_id`, `created_at`) | Who blocked whom; hides each from the other | Until undone or either account |

## Notifications

| Table | Purpose | Retention |
|---|---|---|
| `notifications` (`kind`, `title`, `body`, `media_item_id`, `season`, `episode`, `read`, `created_at`) | Told in the app only: a new episode, a badge earned, a change of the Terms or the policy | Until its owner deletes it or removes the title, or the account. Reading one doesn't delete it, and none goes by age |

## Reports and moderation

| Table | Purpose | Retention |
|---|---|---|
| `comment_reports`, `review_reports`, `user_reports` (reporter, what is reported, `reason`, `created_at`) | Reports for the moderators, with a text if the reporter wrote one | Until the reporter takes it back, a moderator decides (a dismissal deletes it too), what is reported goes, or either account |
| `moderation_decisions` (`action`, `reason`, `note`, `moderator`, `user_id`, `username`, `new_username`, `target_id`, `content_excerpt`, `from_report`, `created_at`, `measure_ended_at`, `email_status`, `reporters_notified`) | What was decided about whom, why and by whom, with up to 300 characters of the text concerned, for the statement of reasons and complaints (DSA) | 183 days after the measure ended (task `account_purge`): a removal, a dismissal, a new name and a closed account end at once, a suspension and the loss of reviews when lifted or when the account goes. **It outlives the account**, with the name and without the number |
| `moderation_decision_reporters` (`decision_id`, `reporter_id`, `email_status`) | Who reported it, to tell them the outcome, also of a dismissal | With the decision, or the reporter's account if that goes first |

Names of moderators and admins (`moderator`, and `created_by_admin` below) stay when their own account goes.

## Imports, exports and invites

| Field/Table | Purpose | Retention |
|---|---|---|
| `import_jobs` (`kind`, `finished`, `error`, `summary`, `updated_at`) | The last import: counts of what was added and left out, the error, and up to 20 names of titles that no catalogue knew (TV Time) | Until the next import or the account |
| The file of an import | Read, unpacked in `<media>/transfers/` | Deleted when the import ends, or when a server that was stopped meanwhile starts again |
| `export_jobs` (`queued_at`, `finished`, `error`, `completed_at`) and `<media>/exports/<id>.7z` | An export of everything of the account, at its owner's request | 7 days, 1 with premium (task `export_cleanup`), or the account |
| `invite_codes` (`code`, `max_uses`, `uses`, `expires_at`, `revoked`, `created_at`, `last_used_at`, `created_by_user_id`, `created_by_admin`) | Invites, who made each and when it was last used, not by whom | Until an admin deletes it. The number of its maker goes with their account; `created_by_admin`, their name, stays |

## Security, abuse and use

| Field/Table | Purpose | Retention |
|---|---|---|
| `endpoint_stats` (`user_id`, `method`, `path`, `count`, `last_at`) | How often an account called each route, and when last | The account. `endpoint_totals` has the sum of each route, of nobody in particular |
| `request_days` (`user_id`, `day`, `count`) | Requests of an account by day | 400 days (task `account_purge`) or the account |
| `strikes` (`ip`, `count`, `reason`, `banned_until`, `last_offense_at`) | Addresses that misbehaved, IPv6 by their first 64 bits | 30 days after the last offence (task `strike_cleanup`) |
| `banned_ips` (`ip`, `network`, `reason`, `created_at`) | Addresses banned for good | Until an admin lifts it |
| Log files (`logs/renar-backend.log`, `renar-backend-errors.log`) | Finding faults and abuse. **Every request's address (IP)**, moment, route and result; numbers of accounts in what was done; never the values of `token`, `username`, `email`, `q` and `search` | 30 days, a file a day |
| Counters in memory | Limits by address and account (see [Anti-abuse](anti-abuse.md)) | Until the server restarts, or minutes to a day |

## Files

| What | Purpose | Retention |
|---|---|---|
| `images` (`hash`, `size_bytes`, `created_at`, `source_url`) and `<media>/images/` | Uploaded and chosen pictures, written anew, which removes what a camera put in them. Those of the catalogues are in the same table | Until nothing shows them; what is left is found daily (task `title_gc`) |
| Dumps of the database: `/var/backups/renar`, and before each update `/var/lib/renar-update/backups` | Restoring | 14 days |
| Copy on the operator's own computer (`uv run backup-pull`) | Restoring when the server is lost: the dumps and the pictures. Exports of accounts and the files of imports stay on the server | Dumps 14 days; a file deleted on the server, 14 days more |

## Not collected

- Precise device location (no GPS or location permission).
- Payment or card data (premium is given by admins only; see the monetization items of `BACKLOG.md`).
- Contacts, SMS, call logs, or any other device data beyond what is listed above.
- Advertising identifiers (no ad SDK).
- Pictures of the camera: a barcode is read on the phone, and only the ISBN is sent.

## Account deletion

Its owner (`DELETE /auth/me`, or the web page) or an admin deletes an account. The owner's request waits for a grace period
(`site_settings.deletion_grace_days`, 30 days), which a sign-in ends. An account that never proved its address goes after
`unconfirmed_account_cleanup_days`, 14 days. `Work::remove_account` (`rust/crates/platform/database/src/panel/removal.rs`) then
deletes every row above, and the server its pictures and its export. What stays:

- the name in `released_usernames`, for the cooldown;
- decisions about it, with its name, for the 183 days above, and its name in what it did as a moderator or admin;
- an empty comment where others had answered;
- its number in the log files for up to 30 days, and what the backups hold, for 14 days.

## Third parties data is shared with

- **Hetzner** (Germany, processor): hosts the server, so everything above but the copy on the operator's computer is there.
- **Cloudflare** (USA, processor): the traffic passes through it, so it sees the address and the content of each request. Its
  **Turnstile** checks sign-ups: the browser or app loads it from Cloudflare, and the server sends it the token and the address.
- **Brevo** (France, processor): sends the mail, and gets the address, the subject and the text. There are four kinds: codes to
  confirm an address or change it; a word to the address an account had, once it has another; decisions of moderators, to whom they fall on (with the reason, the note and up to 300
  characters of the text concerned) and to whoever reported it; and changes of the Terms or the policy. There is no mail to
  reset a password.
- **TMDB, TheTVDB, Open Library, Wikidata**: asked for titles by the server, with the text somebody searches for, an ISBN or the
  catalogue's own numbers, never with anything of the account.
- **OpenSubtitles and xREL**: asked by the server, through a proxy, for the series whose followers turned `shows_leaks` on, by name,
  number at IMDb, season and episode, never with anything of the account. Nothing of who published what is kept.
- **GitHub and GitLab**: the Windows app asks them for updates itself, so they see its address and version.
- **Google**: distributes the Android app, under its own policy.
- No analytics, advertising or data brokers.

## Tables without personal data

- **Catalogues:** `titles`, `episode_leaks` (its `decided_by` is the admin who opened or refused one, emptied with that account),
  `title_adaptations`, `title_authors`, `title_companies`, `title_countries`, `title_genres`, `title_networks`,
  `title_people`, `title_redirects`, `title_fact_changes`, `title_episode_counts`, `episodes`, `editions`, `authors`, `companies`, `genres`, `networks`,
  `people` (those who made or act in a title), `streaming_providers`, `external_images`, `tmdb_cache`, `borrowed_episodes`.
- **Counts of many people together:** `title_trackers`, `episode_rating_aggregates`, `endpoint_totals`, `app_counters`.
- **The server's own:** `alembic_version`, `app_releases`, `periodic_task_runs`, `site_settings` (its exempt addresses are the
  operator's), `new_lengths`, `unsettled_titles`. `unsettled_accounts` names, for some seconds, the accounts that turned `shows_leaks` on or off.
