/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:18.126383
+ Revised: 	2026/12/29 17:07:27.554614
*/

//! What the badges are worked out from, and the awards themselves.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// A watch that counts for badges, with when its episode was shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Viewing {
    /// The title watched.
    pub title_id: i32,
    /// The season; none for a film or a book.
    pub season: Option<i32>,
    /// The episode; none for a film or a book.
    pub episode: Option<i32>,
    /// When it was watched.
    pub at: DateTime<Utc>,
    /// The minutes the watcher's clock was ahead of UTC, if known.
    pub offset: Option<i16>,
    /// Whether it was tapped here at that moment. If not it was brought from elsewhere, or is from
    /// before Renar kept where a date comes from.
    pub is_tapped: bool,
    /// The day the episode was first shown, if known.
    pub air_date: Option<NaiveDate>,
    /// When the episode was opened as leaked, if it ever was.
    pub leaked_at: Option<DateTime<Utc>>,
    /// Whether that leak was closed since: it was none, and counts for nothing.
    pub is_false_leak: bool,
}

/// A daily streak as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Streak {
    /// The latest day with a tapped watch.
    pub last_day: NaiveDate,
    /// The days in a row up to it.
    pub run_days: i32,
    /// The longest run ever.
    pub longest: i32,
}

/// A tier about to be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewBadge<'a> {
    /// Which badge.
    pub code: &'a str,
    /// The title it is about, if it is about one.
    pub title_id: Option<i32>,
    /// Its tier, or the days of a streak's milestone.
    pub tier: i32,
    /// When it was reached.
    pub earned_at: DateTime<Utc>,
    /// Set for one that needs no card.
    pub seen_at: Option<DateTime<Utc>>,
}

/// The watches of an account that count for badges, oldest first, with one condition on those it
/// tapped and one on the others. The others can only count as seen on air, which is judged by who
/// asks: here they are only narrowed down to about those, as an import has whole libraries. A mark
/// (`episode_watches`) is the first watch, so no later one could count instead.
macro_rules! viewings {
    ($tapped:literal, $brought:literal) => {
        concat!(
            "SELECT seen.title_id, seen.season, seen.episode, seen.at, seen.\"offset\",
                seen.is_tapped, episodes.air_date, leak.opened_at AS leaked_at,
                leak.refused_at IS NOT NULL AS is_false_leak
            FROM (
                SELECT media_items.title_id, season, episode, watched_at AS at,
                    utc_offset_minutes AS \"offset\", true AS is_tapped, watch_events.id
                FROM watch_events JOIN media_items ON media_items.id = media_item_id
                WHERE user_id = $1 AND date_origin = 'marked' AND ",
            $tapped,
            " UNION ALL
                SELECT media_items.title_id, episode_watches.season, episode, watched_at,
                    utc_offset_minutes, false, episode_watches.id
                FROM episode_watches JOIN media_items ON media_items.id = media_item_id
                    JOIN episodes ON episodes.title_id = media_items.title_id
                        AND episodes.season = episode_watches.season AND episode_number = episode
                WHERE user_id = $1 AND _is_brought(date_origin, from_export)
                    AND air_date BETWEEN (watched_at AT TIME ZONE 'UTC')::date - 3
                        AND (watched_at AT TIME ZONE 'UTC')::date + 2 AND ",
            $brought,
            ") AS seen LEFT JOIN episodes ON episodes.title_id = seen.title_id
                AND episodes.season = seen.season AND episodes.episode_number = seen.episode
            LEFT JOIN episode_leaks AS leak ON leak.title_id = seen.title_id
                AND leak.season = seen.season AND leak.episode_number = seen.episode
                AND leak.opened_at IS NOT NULL
            ORDER BY seen.at, seen.is_tapped, seen.id"
        )
    };
}

const LAST_EPISODES: &str = "SELECT DISTINCT ON (title_id) title_id, season, episode_number
    FROM episodes JOIN titles ON titles.id = title_id
    WHERE title_id = ANY($1) AND show_status = ANY($2) AND air_date IS NOT NULL
    ORDER BY title_id, season DESC, episode_number DESC";

const SAVE_STREAK: &str = "INSERT INTO user_streaks (user_id, last_day, run_days, longest)
    VALUES ($1, $2, $3, $4)
    ON CONFLICT (user_id) DO UPDATE SET last_day = excluded.last_day,
        run_days = excluded.run_days, longest = greatest(user_streaks.longest, excluded.longest)";

/// A level an account has.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct HeldBadge {
    /// Which badge.
    #[sqlx(rename = "badge_code")]
    pub code: String,
    /// The title it is about.
    pub title_id: Option<i32>,
    /// Its tier.
    pub tier: i32,
    /// When it was reached.
    pub earned_at: DateTime<Utc>,
    /// Whether it was ever complete.
    pub was_complete: bool,
}

const ADD: &str = "INSERT INTO user_badges
        (user_id, badge_code, title_id, tier, earned_at, seen_at)
    SELECT $1, code, title, level, at, seen
    FROM unnest($2::text[], $3::int[], $4::int[], $5::timestamptz[], $6::timestamptz[])
        WITH ORDINALITY AS given (code, title, level, at, seen, place)
    ORDER BY place
    ON CONFLICT ON CONSTRAINT uq_user_badge_tier DO NOTHING RETURNING badge_code, title_id, tier";
const DATE_BACK: &str = "UPDATE user_badges SET earned_at = at
    FROM unnest($2::text[], $3::int[], $4::int[], $5::timestamptz[]) AS given (code, title, level, at)
    WHERE user_id = $1 AND badge_code = code AND title_id IS NOT DISTINCT FROM title
        AND tier = level AND earned_at > at";

/// Some badges by column.
#[derive(Default)]
struct Columns<'a> {
    codes: Vec<&'a str>,
    titles: Vec<Option<i32>>,
    tiers: Vec<i32>,
    earned_at: Vec<DateTime<Utc>>,
    seen_at: Vec<Option<DateTime<Utc>>>,
}

impl<'a> Columns<'a> {
    fn of(badges: &[NewBadge<'a>]) -> Self {
        let mut columns = Self::default();
        for badge in badges {
            columns.codes.push(badge.code);
            columns.titles.push(badge.title_id);
            columns.tiers.push(badge.tier);
            columns.earned_at.push(badge.earned_at);
            columns.seen_at.push(badge.seen_at);
        }
        columns
    }
}

/// Of a badge with several places the first one counts.
const RAISE_SHOWCASE: &str = "WITH placed AS (
        SELECT shown.id, shown.showcase_position AS place, best.id AS best
        FROM user_badges AS shown CROSS JOIN LATERAL (
            SELECT id FROM user_badges WHERE user_id = $1 AND badge_code = shown.badge_code
                AND title_id IS NOT DISTINCT FROM shown.title_id ORDER BY tier DESC LIMIT 1) AS best
        WHERE shown.user_id = $1 AND shown.showcase_position IS NOT NULL
            AND shown.badge_code = ANY($2) AND best.id <> shown.id
    ), freed AS (
        UPDATE user_badges SET showcase_position = NULL FROM placed WHERE user_badges.id = placed.id
        RETURNING placed.best, placed.place
    )
    UPDATE user_badges SET showcase_position = least(showcase_position, moved.place)
    FROM (SELECT best, min(place) AS place FROM freed GROUP BY best) AS moved WHERE id = moved.best";

impl Work {
    /// The language of an account whose row is now held until the transaction ends, so two that
    /// change its badges take turns; `None` when it was deleted.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn hold_badge_owner(&mut self, user: i32) -> Result<Option<String>> {
        let hold = "SELECT language FROM users WHERE id = $1 FOR NO KEY UPDATE";
        let hold = sqlx::query_scalar(hold).bind(user);
        Ok(hold.fetch_optional(&mut *self.0).await?)
    }

    /// The watches of an account that count, oldest first: what it tapped from `from` to `until`, and
    /// what was brought from elsewhere, of any date until then.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn viewings(
        &mut self,
        user: i32,
        (from, until): (DateTime<Utc>, DateTime<Utc>),
    ) -> Result<Vec<Viewing>> {
        let list = viewings!("watched_at BETWEEN $2 AND $3", "watched_at <= $3");
        let list = sqlx::query_as(list).bind(user).bind(from).bind(until);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Those of them that are of some titles.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn viewings_of(
        &mut self,
        (user, titles): (i32, &[i32]),
        (from, until): (DateTime<Utc>, DateTime<Utc>),
    ) -> Result<Vec<Viewing>> {
        let list = viewings!(
            "watched_at BETWEEN $2 AND $3 AND media_items.title_id = ANY($4)",
            "watched_at <= $3 AND media_items.title_id = ANY($4)"
        );
        let list = sqlx::query_as(list).bind(user).bind(from).bind(until);
        Ok(list.bind(titles).fetch_all(&mut *self.0).await?)
    }

    /// The watches an account tapped from this event on, whatever their date.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn tapped_since(&mut self, user: i32, event: i64) -> Result<Vec<Viewing>> {
        let list = sqlx::query_as(viewings!("watch_events.id >= $2", "false"));
        Ok(list.bind(user).bind(event).fetch_all(&mut *self.0).await?)
    }

    /// The first watch of an account that is dated after a moment, of those that count then.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn first_viewing_after(
        &mut self,
        user: i32,
        moment: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>> {
        let find = "SELECT least(
            (SELECT min(watched_at) FROM watch_events
                JOIN media_items ON media_items.id = media_item_id
                WHERE user_id = $1 AND date_origin = 'marked' AND watched_at > $2),
            (SELECT min(watched_at) FROM episode_watches
                JOIN media_items ON media_items.id = media_item_id
                WHERE user_id = $1 AND _is_brought(date_origin, from_export)
                    AND watched_at > $2))";
        let find = sqlx::query_scalar(find).bind(user).bind(moment);
        Ok(find.fetch_one(&mut *self.0).await?)
    }

    /// The last dated episode of each of these shows that are in one of these states, as title,
    /// season and number.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn last_episodes(
        &mut self,
        titles: &[i32],
        states: &[&str],
    ) -> Result<Vec<(i32, i32, i32)>> {
        let list = sqlx::query_as(LAST_EPISODES).bind(titles).bind(states);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// An account's streak, if one was ever stored.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn streak(&mut self, user: i32) -> Result<Option<Streak>> {
        let find = "SELECT last_day, run_days, longest FROM user_streaks WHERE user_id = $1";
        let find = sqlx::query_as(find).bind(user);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Stores a streak; the longest never goes down. With none, the present run is over.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn save_streak(&mut self, user: i32, streak: Option<Streak>) -> Result<()> {
        let Some(streak) = streak else {
            let end = "UPDATE user_streaks SET run_days = 0 WHERE user_id = $1";
            sqlx::query(end).bind(user).execute(&mut *self.0).await?;
            return Ok(());
        };
        let save = sqlx::query(SAVE_STREAK).bind(user).bind(streak.last_day);
        let save = save.bind(streak.run_days).bind(streak.longest);
        save.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The levels an account has.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn held_badges(&mut self, user: i32) -> Result<Vec<HeldBadge>> {
        let list = "SELECT badge_code, title_id, tier, earned_at,
                completed_at IS NOT NULL AS was_complete
            FROM user_badges WHERE user_id = $1";
        let list = sqlx::query_as(list).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Gives levels that an account has an earlier day: more of its history is known now.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn date_badges_back(&mut self, user: i32, badges: &[NewBadge<'_>]) -> Result<()> {
        if badges.is_empty() {
            return Ok(());
        }
        let columns = Columns::of(badges);
        let date = sqlx::query(DATE_BACK).bind(user).bind(columns.codes);
        let date = date.bind(columns.titles).bind(columns.tiers);
        date.bind(columns.earned_at).execute(&mut *self.0).await?;
        Ok(())
    }

    /// Moves the place of each showcased badge of these to its best level. Hold the account's row
    /// ([`Work::hold_badge_owner`]) first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn raise_showcase(&mut self, user: i32, codes: &[&str]) -> Result<()> {
        let raise = sqlx::query(RAISE_SHOWCASE).bind(user).bind(codes);
        raise.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Gives tiers, in this order. Answers the code, title and tier of those the account didn't have.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_badges(
        &mut self,
        user: i32,
        badges: &[NewBadge<'_>],
    ) -> Result<Vec<(String, Option<i32>, i32)>> {
        if badges.is_empty() {
            return Ok(Vec::new());
        }
        let columns = Columns::of(badges);
        let add = sqlx::query_as(ADD).bind(user).bind(columns.codes);
        let add = add.bind(columns.titles).bind(columns.tiers);
        let add = add.bind(columns.earned_at).bind(columns.seen_at);
        Ok(add.fetch_all(&mut *self.0).await?)
    }

    /// The name of a title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn title_name(&mut self, title: i32) -> Result<Option<String>> {
        let find = "SELECT title FROM titles WHERE id = $1";
        let find = sqlx::query_scalar(find).bind(title);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }
}
