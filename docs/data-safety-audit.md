<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/08/27 09:52:03.159327
+ Revised: 	2026/12/28 06:04:29.230368
-->

# Data Safety Audit

[README](../README.md) · [User guide](user-guide.md) · [Development guide](development.md) · [API reference](api.md) · [Environment variables](environment-variables.md) · [Anti-abuse](anti-abuse.md) · [Design decisions](design-decisions.md) · **Data safety audit**

Enumerates every user-linked data field Renar's backend stores, why, and how
long it's kept. Written to be reusable, field-for-field, for both Google
Play's Data Safety form and Apple's Privacy Nutrition Label at store
submission time — see `TODO.md`'s Publishing section.

Scope: `src/renar_backend/models.py`'s user-linked tables only. TMDB/TheTVDB
and Open Library catalog data (titles, episodes, genres, authors, page counts)
isn't user data and is out of scope.

## Account (`User`)

| Field | Purpose | Retention |
|---|---|---|
| `username` | Public display identity, login | Until account deletion (see Account deletion below) |
| `email` | Login, transactional email (confirmation codes, password reset) | Until account deletion |
| `password_hash` | Authentication (bcrypt, never the plaintext) | Until account deletion |
| `pending_email` | In-flight email-change confirmation | Cleared once confirmed, cancelled (saving the current address alone) or account deleted |
| `avatar_id` / `background_id` | User-uploaded profile images | Until replaced or account deletion |
| `language`, `show_original_titles`, `theme`, `home_*`, `episode_label_style`, `*_color`, `countdown_colors`, `status_colors`, `has_seen_welcome` | Display/UX preferences, synced across the user's own devices | Until account deletion |
| `premium_until`, `verified`, `verification_requested` | Premium/verification entitlement state | Until account deletion |
| `tester_since` | When a closed-test tester got lifetime premium and the public tester mark | Until account deletion |
| `tester_invites.email` | The address of an invited tester who has no confirmed account yet, so the perks reach them at sign-up | Until an account confirms the address, or the operator removes it |
| `banned`, `ban_reason` | Moderation state | Until account deletion |
| `deletion_requested_at` | Self-service deletion grace-period marker | Cleared on re-login (cancels); otherwise until the grace period elapses and the row is purged |
| `total_watch_minutes` | Precomputed ranking/leaderboard metric, derived from the user's own watch data | Until account deletion |
| `released_usernames` (`username`, `released_at`, `user_id`) | A name given up is kept from others for a time. After a change `user_id` says whose it was, so that its owner can take it back (Rust server); after a deletion only the name and the date stay | The username cooldown, 30 days unless set otherwise (daily task `account_purge`) |
| `created_at`, `last_active_at` | Account age, usage-based admin metrics | Until account deletion |

## Library / watch history

| Table | Purpose | Retention |
|---|---|---|
| `LibraryEntry` | Tracked titles, status, rating, notes, custom poster/backdrop/episode-still uploads | Until the user removes the item or deletes their account |
| `LibraryEntry.pages_read`, `LibraryEntry.edition_pages` | A book's reading progress and the page count of the reader's own copy | Same as above |
| `LibraryEntry.edition_id`, `LibraryEntry.edition_source` | The reader's edition of a book and how it was chosen (guessed, picked, scanned ISBN) | Same as above; the `editions` rows themselves are Open Library catalogue data, shared and not personal |
| `EpisodeWatch`, `WatchEvent` | Per-episode/per-watch-through watch history, ratings | Same as above; deleted with the owning `LibraryEntry` |
| `EpisodeCustomStill` | User-uploaded per-episode images | Same as above |
| `EpisodeWatch.date_origin`, `WatchEvent.date_origin` | How each watch date came about (marked, bulk, edited, imported, assumed), NULL when unknown | Same as above |
| `EpisodeWatch.utc_offset_minutes`, `WatchEvent.utc_offset_minutes` | The caller's clock (minutes from UTC) when a watch was made, NULL when unknown | Same as above |
| `UserBadge`, `UserStreak` | The badges earned (which, with which title, when, shown first or not) and the daily streak; other users see them on the profile | Until account deletion |
| `StatusChange` | Each status a title has had and when it was set (`changed_at`, empty when unknown) | Same as above; deleted with the owning `LibraryEntry` |
| `EpisodeWatch.screen`, `WatchEvent.screen` | What a watch was seen on (tv, computer, tablet, phone, cinema), NULL when not said | Same as above; owner-only, no public schema carries it |
| `EpisodeWatch.provider_id`, `WatchEvent.provider_id` | The platform of a watch (TMDB's provider id, or ours for a disc, a file, pirated, Jellyfin…), NULL when not said | Same as above; the service rows (`streaming_providers`) are catalog data, shared and not deleted with a user |

## Social

| Table | Purpose | Retention |
|---|---|---|
| `Comment`, `CommentLike`, `CommentReport` | User-authored comments on titles/episodes, reactions, abuse reports | Until deleted by the author or moderated (see `routers/admin/moderation.py`); until account deletion otherwise |
| `Review`, `ReviewLike`, `ReviewReport`, `ReviewWhitelist` | User-authored title reviews, reactions, abuse reports (with an optional free-text reason), reviewer-flair eligibility | Until deleted by the author or moderated (see `routers/admin/reports.py`); until account deletion otherwise |
| `Follow`, `List`, `ListItem` | Social follow graph, user-created custom lists | Until account deletion |
| `UserBlock` | Who a user blocked (blocker, blocked, date); hides each side's content from the other | Until unblocked, or account deletion of either side |
| `UserReport` | A profile flagged for the moderators (reported user, reporter, optional free-text reason) | Until retracted by the reporter, or account deletion of either side |

## Notifications

| Table | Purpose | Retention |
|---|---|---|
| `Notification` | New-episode/new-film alerts, in-app only (no push yet — see `BACKLOG.md`'s push-notifications entry) | Until read/dismissed by the user or account deletion |

## Security / abuse prevention

| Field/Table | Purpose | Retention |
|---|---|---|
| `LoginEvent.user_id` + timestamp | Per-day login chart on the admin panel | 400 days, or until account deletion (daily task `account_purge`) |
| `EndpointStat` | Aggregated per-route request counters (usage metrics), keyed by `user_id` where authenticated | Until account deletion (aggregated counts, not raw request logs); `endpoint_totals` holds the sum of each route, of nobody in particular |
| `RequestDay` | Requests per account and day (usage metrics) | 400 days, or until account deletion (daily task `account_purge`) |
| `email_confirmation_codes` | Hashes of the one-time codes sent by e-mail, and of the address each went to, which limits the codes an address gets in a day (Rust server) | A day after they expire (task `email_confirmation_cleanup`) |
| `user_authenticators.sessions_since`, `kept_session` | When an authenticator was turned on, and the hash of the session that did it: every other older session has ended (Rust server) | Until account deletion |
| `told_episodes` | Which new episodes an entry's owner was told of, so that a deleted notice isn't made again | 30 days, or until the entry is deleted |
| `BannedIP.ip`, `Strike.ip` | Abuse-prevention: banned/repeat-offender client IPs | `BannedIP` until an admin unbans; `Strike` until the ban threshold or the row ages out (see `docs/anti-abuse.md`) |
| Request IP (rate-limit middleware) | Transient in-process rate/flood detection (see `docs/anti-abuse.md`) | Not persisted per-account; only `BannedIP`/`Strike` (keyed by IP, not by user) survive a restart |

## Not collected

- Precise device location (no GPS/location permission requested).
- Payment/card data (premium is currently admin-granted only — see
  `BACKLOG.md`'s Monetization section; no payment processor is
  integrated yet).
- Contacts, SMS, call logs, or any other device data beyond what's listed
  above.
- Advertising identifiers (no ad SDK integrated — see `BACKLOG.md`'s
  parked Ads item).

## Account deletion

`DELETE /auth/me` (self-service) or an admin hard-delete both funnel through
`users/accounts.py::delete_account`, which removes every row above tied to
the account (library, watches, comments, reviews, lists, blocks, reports
made by or about the account, notifications, login events, images) in FK-safe order, then the `User` row itself — see
that function for the exact deletion order. A grace period
(`SiteSettings.deletion_grace_days`) delays the final purge so a self-service
deletion can be cancelled by logging back in before then.

## Third parties data is shared with

- **TMDB / TheTVDB / Open Library / Wikidata**: outbound catalog lookups by
  title, ISBN or the supplier's own id only — no user PII is sent, only
  catalog queries.
- **Brevo** (transactional email): recipient email address + confirmation
  code, for account-related email only (see
  `users/email_confirmation.py`).
- No analytics, advertising, or data-broker third parties are integrated.
