<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 12:18:33.636383
+ Revised: 	2026/12/27 18:04:50.265720
-->

# Badges and Wrapped (proposal)

Status: the live badges are built (On air, Binge, Premiere night, Finale, daily streak), and the badge of a year (All year round); the rest is planned in `TODO.md`.

Two features the owner loved in TV Time: a yearly **Wrapped** (the year in numbers, shown as cards) and
**badges** earned by watching. The rule that shapes both: a badge rewards how someone watches, never a
count of taps. TV Time's badges for reacting, giving opinions or voting on actors were farmed by tapping
without meaning it, so Renar has none of those.

## What Renar already records

| Need | Where it is | Enough? |
|------|-------------|---------|
| When each episode and film was watched | `episode_watches.watched_at`, `watch_events.watched_at` (rewatches too) | Yes |
| Whether that time is real | `date_origin`: `marked` (tapped, server time), `bulk`, `edited`, `imported`, `assumed` | Yes: live badges count `marked` only |
| The watcher's local clock | `utc_offset_minutes` on both watch tables | Yes, from item 59 on (NULL before and on imports) |
| When an episode aired | `episodes.air_date` | Date only, no hour or time zone (TMDB gives none) |
| Runtime | `episodes.runtime_minutes`, film runtime | Yes (NULL when TMDB and TheTVDB have none) |
| Screen and platform | `screen`, `provider_id` on both watch tables | Yes, from 0.30.0 on |
| Status history | `status_changes` | Yes (NULL dates on old rows) |
| Genres, cast, language, country | `titles`, `title_people`, `original_language` | Yes |
| Books and their adaptations | `title_adaptations` | Yes |
| When a show was added | `media_items.created_at` | Yes |
| How popular a show was back then | nothing | **No**: TMDB has no history, so it has to be stored from now on |

## Badges

### Kinds

A badge is either **per title** (gold "On air" for *Breaking Bad*) or **once** (a streak milestone, All year round). Tiers are
bronze, silver and gold where a count makes sense.

| Badge | Earned by | Tiers | Can't be farmed because |
|-------|-----------|-------|-------------------------|
| **On air** (per show) | episodes of a show watched within a day of airing | 5 / 10 / 20 | only `marked` watches count: server time, not a typed date |
| **Visionary** (per show) | added a show early, and it became big later | one level | awarded later, when the show grows; adding many unknown shows earns nothing |
| **Binge** (per show) | episodes of one show in 24 hours | e.g. 5 / 10 / 20 | `marked` only; bulk "mark season" doesn't count |
| **Premiere night** | the pilot or a season premiere on its air day or the next local day | 1 / 5 / 10 | live only |
| **Finale** | a series finale on its air day or the next local day | 1 / 5 / 10 | live only |
| **Long haul** | finished a show of 100+ / 250+ / 500+ episodes | 3 | real episodes, any date origin |
| **Faithful** | watched every season of a show live, premiere to finale | per show | live only |
| **Daily streak** | a `marked` watch on consecutive local days; one missed day resets it | 7 / 30 / 100 / 365, then every year | live only |
| **All year round** (one a year) | a `marked` watch in every one of the 12 local months, given once the year is over | the year itself | live only |
| **The Book Was Better** | finished a book, then watched its adaptation, and graded the book higher | count | dates and both grades; Renar knows the adaptation link |
| **Actually, the Movie Was Better** | the same order, with the adaptation graded higher (the rare twin) | count | same |
| **Why Not Both?** | the same order, with the book and the adaptation graded the same | count | same |
| **Big screen** | films with screen = cinema | 10 / 25 / 50 | an honest-mistake risk only |
| **Opening week** | a film at the cinema within 7 days of release | count | `marked` + cinema |
| **World tour** | finished titles in N original languages | 5 / 10 / 20 | needs finished titles, not adds |

Left out on purpose: reacting, commenting, voting, rating, logging in every day. Badges from other people's
actions (a review liked by 25 people) are possible but open to friends gaming them; see the questions.

### "Within a day of airing"

TMDB gives the air date without an hour. The rule that works everywhere: the watch's **local date**
(`watched_at` + `utc_offset_minutes`) is the air date or the day after. A show that airs in the US at
21:00 is seen in Spain the next morning, so "the day after" has to count. Streaming drops at midnight
Pacific land the next day in Europe, same rule.

### Visionary needs a snapshot from now on

"Before it was famous" needs the show's popularity at the moment it was added, which nothing stores. Two
sources, both written to the library entry when it's added:

- **TMDB `vote_count`** at add time (the stable measure; `popularity` swings daily).
- **Renar trackers** at add time (how many Renar users had it already).

Awarded by a nightly job: the user was among the first few per cent of the show's Renar trackers, the show
has since become big on Renar, and TMDB's vote count was still small when they added it. Shows added before
the snapshot existed can earn it only if they were added **before the premiere** (`created_at` < first air
date). The thresholds are in item 97 of `TODO.md`.

### Imports

TV Time exports carry real timestamps, but they arrive as `imported`, and the TV Time badges themselves are
not in the export (the importer has no badge data). Imported history could count for the badges that only
need dates (Binge, On air), or for none.

### Storage and timing

One table, `user_badges` (user, badge, title or none, tier, earned_at), unique per user, badge and title:
the tier is a fact of that triple (BCNF). Badges from a watch are checked when the watch is saved; Visionary
and anything depending on later facts by the nightly job. A notification and a badge shelf on the profile;
a badge shows the date earned and why ("17 episodes within a day of airing").

## Wrapped

Every card comes from data that is already there:

- Minutes watched, episodes, films, books; split by month (busiest month), weekday and hour.
- Top 5 shows and films (by minutes), top genres, top actors (by minutes of their titles).
- Longest binge, longest streak of days, first and last watch of the year.
- Platforms (Netflix 40 %…) and screens (phone vs TV vs cinema).
- Ratings: the average, the highest-rated new show, ratings against the community's.
- New shows started, shows finished, shows dropped (status history).
- Badges earned in the year.
- Rank against other users (the ranking code exists: `routers/stats.py`).

Shown as swipeable full-screen cards in the app, each one shareable as an image (no names of other users
on it). Computed once per user into a stored result when it opens, so the cards load instantly and stay the
same.

The year is the user's **local** year (from `utc_offset_minutes`). Watches without a reliable date
(`assumed`) are left out; `imported` ones count, since they are the user's real history.

## Open decisions

Asked 2026-12-23; answers go here.

Decided 2026-12-23:

- **Imports don't count** for live badges: only watches tapped in Renar (`marked`). Badges that need no live
  timing (Long haul, The Book Was Better, World tour) still use every real date.
- **Wrapped opens twice**: a preview in early December (January to November), the full year after
  31 December.
- **Badge set**: On air, Visionary, Binge, Premiere night, Finale, Long haul, Faithful, The Book Was Better (and its twin), Big
  screen, Opening week, World tour, plus the ones below.
- **Free for everyone, with premium extras** (which extras: open).
- **Badges are public** on the profile (to whoever may see the profile); **Wrapped is private**, shared only
  as card images.
- **Visionary is measured inside Renar first.** Many shows are added before they air, so the moment that
  matters is when someone added it compared with everyone else on Renar: among the first trackers of a show
  that later reaches many Renar trackers. TMDB is the guard against Renar being small at the start: a show
  that already had many TMDB votes when it was added (Breaking Bad added in 2026) never counts, however
  early that user was on Renar. So two facts are stored when a title is added: the Renar tracker count and
  TMDB's `vote_count`. Awarded by the nightly job once the show is big on Renar.
- **Year badge**: All year round; its rule is below.
- **Daily habit badge**: for coming back and logging a watch day after day; most people watch an episode a
  day, not marathons, and that deserves recognition. A **strict streak** of consecutive local days with a
  `marked` watch: one missed day starts it again. It is a **forever count**, not capped at a year: the
  profile shows the current streak in days and the longest ever, and milestones keep coming (7, 30, 100,
  365 days, then every further full year: 730, 1095…). A milestone badge, once earned, stays after the
  streak breaks.
- **Visionary before a premiere**: Renar's own order decides. For a show added before it airs, only the
  first few per cent of all its eventual Renar trackers count, so adding a hyped franchise early is not
  enough on its own.
- **Year badge** (decided 2026-12-27, instead of 10 months and of coming with Wrapped): one badge a year, "All year round", for
  a `marked` watch in every one of the 12 months. It is given by itself once the year is over, from 2026 on.
- **Wrapped is not a badge** (decided 2026-12-27): someone gets a year's Wrapped with a `marked` watch in at least 10 of its 12
  months. It opens from its own place in Stats, and also from that year's All year round badge: 12 months include the 10, so
  whoever has the badge has the Wrapped.
- **Premium extras**: Wrapped card themes, Wrapped of past years (free users see the latest one), a badge
  showcase (choose which badges come first on the profile), and progress details (how close every next tier
  is). Earning badges and seeing the latest Wrapped stay free.
- **Social badges, high bars**: a review liked by many different people; a list followed by many; a
  Tastemaker for people who added titles after seeing them in your review or list; followers; and a list
  badge for people who saved your list and then watched what's on it.

- **The Book Was Better** (decided 2026-12-23) replaces "Read it first": named after the meme, earned when
  the book was finished before the adaptation was watched and the book got the higher grade; its twin
  "Actually, the Movie Was Better" goes to the opposite, and "Why Not Both?" (after the "¿Por qué no los
  dos?" meme) to equal grades. A missing grade earns none of the three. Both artworks are original drawings that reference
  the meme (a smug open book wearing a small crown, side-eyeing a film clapperboard; the twin flips who
  wears the crown, and "Why Not Both?" has the book and the clapperboard sharing one crown), never a
  copied meme image.
- **Backfill at launch**: badges are awarded from the Renar history people already have (live `marked`
  watches only), so the update opens on badges already earned.
- **Earning one**: a short full-screen card in the app plus a notification; bronze tiers only as a
  notification.
- **First Wrapped: December 2027.** Prod data is pre-release and is wiped at 1.0, so there's no rushed 2026.

Settled after review (2026-12-23):

- **Each tier is its own row**: `user_badges` is unique per user, badge, title and tier, so bronze keeps its
  own date when silver arrives and the shelf can show when each tier was earned.
- **Visionary has one level**, no tiers.
- **Visionary for shows added before the snapshot existed**: only adds before the premiere can earn it (no
  TMDB count was stored for them; a show not yet aired had none to guard against).
- **Big screen and Opening week** count only from 0.30.0 on, when the screen started being recorded.
- **The web app sends no clock yet** (frontend backlog B68), so web watches have no local date: On air,
  Premiere, Finale, the streak and Wrapped's local year use UTC for them until B68 is done. B68 becomes a
  prerequisite of these badges.

Needed first for the list and Tastemaker badges, since Renar has neither today: saving or following someone
else's list, and recording where an add came from (which list or review it was added from).
