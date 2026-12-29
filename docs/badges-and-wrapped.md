<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 12:18:33.636383
+ Revised: 	2026/12/29 19:45:26.192662
-->

# Badges and Wrapped (proposal)

Status: the live badges are built (On air, Binge, Premiere night, Finale, Time Traveller, Fresh from the Future, daily streak), with the ladder of eleven levels, and the badge of a year (All year round); the rest is planned in `TODO.md`.

Two features the owner loved in TV Time: a yearly **Wrapped** (the year in numbers, shown as cards) and
**badges** earned by watching. The rule that shapes both: a badge rewards how someone watches, never a
count of taps. TV Time's badges for reacting, giving opinions or voting on actors were farmed by tapping
without meaning it, so Renar has none of those.

## What Renar already records

| Need | Where it is | Enough? |
|------|-------------|---------|
| When each episode and film was watched | `episode_watches.watched_at`, `watch_events.watched_at` (rewatches too) | Yes |
| Whether that time is real | `date_origin`: `marked` (tapped, server time), `bulk`, `edited`, `imported`, `assumed` | Yes: see [Imports](#imports) |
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

A badge is either **per title** (Gold "On air" for *Breaking Bad*) or **once** (a streak's milestone, All year round). Most
have levels, on one ladder for all of them ([below](#the-ladder)).

| Badge | Earned by | Can't be farmed because |
|-------|-----------|-------------------------|
| **On air** (per show) | episodes of a show watched within a day of airing | it needs a watch at the right time; typed dates don't count |
| **Visionary** (per show) | added a show early, and it became big later | awarded later, when the show grows; adding many unknown shows earns nothing |
| **Binge** (per show) | episodes of one show within a day, and from Gold up within some days | `marked` only; bulk "mark season" doesn't count |
| **Premiere night** | the pilot or a season premiere on its air day or the next local day, of different shows | live only |
| **Finale** | a series finale on its air day or the next local day, of different shows | live only |
| **Time Traveller** (`time_traveller`) | episodes watched before their air date, once they had leaked | `marked` only, between the moment Renar opened the leak and the air date by the watcher's clock; each episode counts once |
| **Fresh from the Future** (`fresh_from_the_future`) | the same, within 24 hours of that moment | same |
| **Long haul** (per show) | finished a long show | real episodes, any date origin |
| **Faithful** (per show) | watched every season of a show live, premiere to finale | live only |
| **Daily streak** | a `marked` watch on consecutive local days; one missed day resets it | `marked` only |
| **All year round** (one a year) | a `marked` watch in every one of the 12 local months, given once the year is over | `marked` only |
| **The Book Was Better** | finished a book, then watched its adaptation, and graded the book higher | dates and both grades; Renar knows the adaptation link |
| **Actually, the Movie Was Better** | the same order, with the adaptation graded higher (the rare twin) | same |
| **Why Not Both?** | the same order, with the book and the adaptation graded the same | same |
| **Big screen** | films with screen = cinema | an honest-mistake risk only |
| **Opening week** | a film at the cinema within 7 days of release | `marked` + cinema |
| **World tour** | finished titles in N original languages | needs finished titles, not adds |

### The ladder

Eleven levels (decided 2026-12-29, instead of bronze, silver and gold): Unranked, the plain first badge without a rank, then Wood,
Iron, Bronze, Silver, Gold, Platinum, Emerald, Ruby, Diamond and **Eclipse, which is secret**: nothing in the app or in the
API's answers says that it exists until somebody earns it. The badges that are built:

| Level | On air (one show) | Premiere night (shows) | Finale (shows) | Binge (one show) | Daily streak (days) |
|---|---|---|---|---|---|
| 1 Unranked | 1 | 2 | 2 | 2 in 1 day | 3 |
| 2 Wood | 2 | 3 | 3 | 3 in 1 day | 7 |
| 3 Iron | 3 | 5 | 5 | 5 in 1 day | 14 |
| 4 Bronze | 5 | 11 | 7 | 8 in 1 day | 30 |
| 5 Silver | 8 | 17 | 11 | 13 in 1 day | 60 |
| 6 Gold | 13 | 29 | 13 | 21 in 3 days | 100 |
| 7 Platinum | 21 | 41 | 19 | 34 in 5 days | 200 |
| 8 Emerald | 34 | 59 | 29 | 55 in 10 days | 365 |
| 9 Ruby | 55 | 73 | 37 | 89 in 14 days | 730 |
| 10 Diamond | 89 | 101 | 43 | 144 in 21 days | 1095 |
| 11 Eclipse | 144 | 127 | 53 | 233 in 30 days | 1825 |

Time Traveller and Fresh from the Future go by the Fibonacci numbers, over all shows: 1, 2, 3, 5, 8, 13, 21, 34, 55, 89 and 144
episodes, from Unranked to Eclipse.

And those still to be built:

| Badge | Levels, first to last |
|---|---|
| Long haul (finished show, episodes) | Bronze 55, Silver 89, Gold 144, Platinum 233, Emerald 377, Ruby 610, Diamond 987, Eclipse 1597 |
| Big screen (films at the cinema) | 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233 from Unranked to Eclipse |
| Opening week (films) | 1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144 from Unranked to Eclipse |
| World tour (languages of finished titles) | 2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31 from Unranked to Eclipse |
| The Book Was Better, Actually, the Movie Was Better, Why Not Both? (pairs, each) | 1, 2, 3, 5, 8, 13, 21, 34 from Unranked to Emerald, its top |
| Review liked, List saved, List watched, Tastemaker (people) | Bronze 25, Silver 50, Gold 100, Platinum 250, Emerald 500, Ruby 1000, Diamond 2500, Eclipse 10000 |
| Followers (people) | Bronze 100, Silver 250, Gold 500, Platinum 1000, Emerald 2500, Ruby 5000, Diamond 10000, Eclipse 100000 |
| Faithful, Visionary, All year round | one level each, with a look of their own and no rank |

The rules behind the numbers:

- **Hard, not impossible.** On most badges a devoted fan reaches Diamond in roughly 5 to 10 years and Eclipse in 6 to 15, taking
  15 premieres and 5 finales seen on time in a year (an estimate).
- **Checked against a real history** of more than 12 years and 14,000 episodes: its best show has 48 episodes on air (Emerald), and it
  has the premieres of 44 shows and about 25 finales (Platinum both). Steeper prime ladders were left out: they took decades, and
  skipping as many primes as the number itself reaches 1,811 at the fifth level.
- **What is about one show climbs by the Fibonacci numbers** (On air, Binge): each level asks for about 1.6 times the one before.
- **Premiere night goes by primes**, skipping one more after every second level (0, 0, 1, 1, 2, 2, 3, 3, 4, 4).
- **Finale takes every prime up to Gold**, then every other one: a finale is much rarer than a premiere.
- **Binge goes over more days from Gold up**, since nobody watches 34 episodes in one. A day is 24 hours, and n days are n times
  that, sliding. So Gold can come without Silver: seven a day for three days is no day of 13.
- **The daily streak keeps its days**, which give it a level. After 1825 a milestone comes every full year, without end, and stays
  Eclipse.
- **A badge starts at Bronze** when even its first level is a feat, and stops early when nobody could go further in a lifetime.

### How far a show goes, and "complete"

A show has only so many episodes, so its badges have a top: the highest level that its regular episodes (season 1 and later)
are enough for. No level above it is offered. Whoever holds the top level and has **every episode aired so far** has it
**complete**: on air, each was seen within a day of airing; for Binge, all of them were in one window of that level. It goes with every
level, not only Gold: a show of 10 episodes tops at Silver (8), so 8 or 9 on air are Silver and 10 are Silver complete, and one of 7
tops at Bronze (5). New episodes can raise the top, and end a complete until they are watched the same way. An episode without a
date isn't known to have aired, so it is left out of this.

Left out on purpose: reacting, commenting, voting, rating, logging in every day. Badges from other people's
actions (a review liked by 25 people) are possible but open to friends gaming them; see the questions.

### "Within a day of airing"

TMDB gives the air date without an hour. The rule that works everywhere: the watch's **local date**
(`watched_at` + `utc_offset_minutes`) is the air date or the day after. A show that airs in the US at
21:00 is seen in Spain the next morning, so "the day after" has to count. Streaming drops at midnight
Pacific land the next day in Europe, same rule.

A tap within 24 hours of a leak counts as well, for On air, Premiere night, Finale and "complete": whoever sees an episode when it
gets out sees it as early as anybody can. Only accounts that show leaks can tap one then.

### Leaks

An episode [that got out before its air date](design-decisions.md#episodes-that-got-out-before-their-air-date-decided-2026-12-29)
gives Time Traveller and Fresh from the Future. The clock starts when Renar opens the leak, not when somebody first published
something, because nobody can mark the episode before. When a leak turns out to be false and is closed, the
watches stay, and every level that only that leak was enough for goes; the place of one that was showcased passes to the
best level left. Turning the setting off takes nothing away. An import never counts for these two.

Others see both on a shelf at once. On air and Binge name the show: a level that only watches from before the air date are enough for is shown to its
owner alone until the episodes air, and one that later watches are enough for too has their date for others. Neither do they see
in the picture of a whole year a series that was only seen early.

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
not in the export (the importer has no badge data).

Since 2026-12-29 that history counts for what is seen on air: **On air, Premiere night and Finale**, with its real times. So do
the watches kept before Renar stored where a date comes from. What isn't a real time never counts (`assumed`, `bulk`, `edited`),
and neither does a file of Renar's own export, which anybody can edit. It never counts for **Binge, the daily streak or the
year**: an import often holds whole shows that were entered at once (one had 448 episodes in a day). And it never gives
**Eclipse**, which needs its whole count from `marked` watches. What an import brings goes on the shelf without a notification or a card.

### Storage and timing

One table, `user_badges` (user, badge, title or none, tier, earned_at), unique per user, badge, title and tier. Badges from a watch are checked when the watch is saved; Visionary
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

- ~~**Imports don't count** for live badges: only watches tapped in Renar (`marked`).~~ Reversed on 2026-12-29 for On air, Premiere
  night and Finale: people come with years of real history from TV Time, and it is worth its badges, all but Eclipse
  ([Imports](#imports)). For Binge, the daily streak and the year it stands. Badges that need no live timing (Long haul, The Book Was
  Better, World tour) use every real date, as decided then; for Long haul and World tour, imports go up to Diamond.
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
  profile shows the current streak in days and the longest ever, and milestones keep coming
  ([the ladder's days](#the-ladder), then every further full year). A milestone badge, once earned, stays after the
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
- **Earning one**: a short full-screen card in the app plus a notification, from Silver up; the levels below only as a
  notification (2026-12-29, when the ladder got eleven levels; before, all but bronze had a card). Of several levels at once only the
  highest is told.
- **First Wrapped: December 2027.** Prod data is pre-release and is wiped at 1.0, so there's no rushed 2026.

Settled after review (2026-12-23):

- **Each tier is its own row**: `user_badges` is unique per user, badge, title and tier, so Bronze keeps its
  own date when Silver arrives and the shelf can show when each tier was earned.
- **Visionary has one level**, no tiers.
- **Visionary for shows added before the snapshot existed**: only adds before the premiere can earn it (no
  TMDB count was stored for them; a show not yet aired had none to guard against).
- **Big screen and Opening week** count only from 0.30.0 on, when the screen started being recorded.
- **The web app sends no clock yet** (frontend backlog B68), so web watches have no local date: On air,
  Premiere, Finale, the streak and Wrapped's local year use UTC for them until B68 is done. B68 becomes a
  prerequisite of these badges.

Needed first for the list and Tastemaker badges, since Renar has neither today: saving or following someone
else's list, and recording where an add came from (which list or review it was added from).
