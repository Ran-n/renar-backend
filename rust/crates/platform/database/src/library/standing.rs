/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:06.118030
+ Revised: 	2026/12/29 23:41:40.192962
*/

//! What a change of a series makes of the entries of everyone who has it, a thousand at a time: one
//! that very many people have would hold them all, and the title, for too long.

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use renar_model_library::{Cause, Standing, Status, has_ended};
use sqlx::FromRow;

use super::out::{early, has_leaked, is_out, shows_leaks};
use crate::titles::Title;
use crate::{Database, Result, Work};

/// How many entries are looked at in one go.
const AT_ONCE: i64 = 1000;
/// How far ahead of UTC the first clock on earth is.
const FURTHEST_AHEAD: TimeDelta = TimeDelta::hours(14);

/// How many specials the owner of an entry of `media_items` marked.
macro_rules! specials {
    () => {
        "(SELECT count(*)::int FROM episode_watches WHERE media_item_id = media_items.id
            AND season <= 0)"
    };
}
/// How many regular episodes they marked that their series doesn't list, or not any more. Those count
/// in what was watched, but not as one of the episodes there are. None as long as none are known.
///
/// With `told`, only those that others may know of: one that leaked can be missing in the list too.
macro_rules! unlisted {
    () => {
        "(SELECT count(*)::int FROM episode_watches AS mark WHERE media_item_id = media_items.id
            AND season > 0 AND NOT EXISTS (SELECT FROM episodes WHERE title_id = media_items.title_id
                AND season = mark.season AND episode_number = mark.episode)
            AND EXISTS (SELECT FROM episodes WHERE title_id = media_items.title_id AND season > 0))"
    };
    (told) => {
        concat!(
            "(SELECT count(*)::int FROM episode_watches AS mark WHERE media_item_id = media_items.id
                AND season > 0 AND NOT EXISTS (SELECT FROM episodes WHERE title_id = media_items.title_id
                    AND season = mark.season AND episode_number = mark.episode)
                AND EXISTS (SELECT FROM episodes WHERE title_id = media_items.title_id AND season > 0)
                AND NOT ",
            $crate::library::is_unaired!("media_items.title_id", "mark.season", "mark.episode"),
            ")"
        )
    };
}
pub(super) use {specials, unlisted};

/// How many episodes are marked in an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Marked {
    /// All of them.
    pub watched: i32,
    /// The specials.
    pub specials: i32,
    /// The regular ones that don't stand for one that is out: the series doesn't list them, or not any more,
    /// or they leaked and their owner isn't to know of leaks, or not of that one, any more.
    pub unlisted: i32,
}

/// How many episodes of a series there are to see.
#[derive(Clone, Copy)]
struct Total {
    /// Those that aired, if that is known.
    aired: Option<i32>,
    /// Those that leaked before.
    leaked: i32,
}

/// The same by two clocks.
#[derive(Clone, Copy)]
struct Totals {
    /// Those out by today in UTC.
    out: Total,
    /// Those out anywhere.
    out_somewhere: Total,
}

impl Totals {
    /// The one to look at an entry with. Nobody here knows its owner's clock, so none is finished while
    /// they may have one left to see, nor opened again for one that may not be out where they are.
    /// What leaked is only there for whoever is to know.
    fn of(self, status: Status, row: &Row) -> Option<i32> {
        let total = match status {
            Status::Completed => self.out,
            _ => self.out_somewhere,
        };
        let leaked = if row.shows_leaks { total.leaked } else { 0 };
        total.aired.map(|aired| aired + leaked)
    }
}

#[derive(FromRow)]
struct Row {
    id: i32,
    status: String,
    #[sqlx(flatten)]
    marked: Marked,
    shows_leaks: bool,
}

/// Which entries of a title are looked at.
#[derive(Clone, Copy)]
struct Whose {
    /// Those after this one.
    after: i32,
    /// Those of this account, or everybody's.
    user: Option<i32>,
}

/// The entries whose status changes: each with what it was looked at with, and the new one.
#[derive(Default)]
struct Settled {
    ids: Vec<i32>,
    watched: Vec<i32>,
    before: Vec<String>,
    after: Vec<&'static str>,
}

impl Settled {
    fn of(rows: Vec<Row>, title: &Title, totals: Totals) -> Self {
        let mut changed = Self::default();
        for row in rows {
            let Some(status) = Status::named(&row.status) else {
                continue;
            };
            let standing = Standing {
                status,
                watched: row.marked.watched,
                specials: row.marked.specials,
                unlisted: row.marked.unlisted,
                total: totals.of(status, &row),
                is_airing: !has_ended(title.show_status.as_deref()),
            };
            let settled = standing.settled(Cause::Catalogue);
            if settled != status {
                changed.ids.push(row.id);
                changed.watched.push(row.marked.watched);
                changed.before.push(row.status);
                changed.after.push(settled.name());
            }
        }
        changed
    }
}

impl Work {
    /// How many episodes of a series are out by a day for an account, or for whoever goes by the official
    /// days, the specials aside. None when its episodes aren't known yet: the number the catalogue
    /// announces must do then, though it counts some that are still to come.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn shown_episodes(
        &mut self,
        (title, account): (i32, Option<i32>),
        today: NaiveDate,
    ) -> Result<Option<i32>> {
        let count = concat!(
            "SELECT count(*)::int AS known, (count(*) FILTER (WHERE ",
            is_out!("episodes", "$2", "$3"),
            "))::int AS shown FROM episodes WHERE title_id = $1 AND season > 0"
        );
        let count = sqlx::query_as(count).bind(title).bind(today).bind(account);
        let (known, shown): (i32, i32) = count.fetch_one(&mut *self.0).await?;
        Ok((known > 0).then_some(shown))
    }

    /// How many there are by a day: those that aired, and those that leaked and didn't.
    async fn total(&mut self, title: &Title, day: NaiveDate) -> Result<Total> {
        let aired = self.shown_episodes((title.id, None), day).await?;
        let count = concat!(
            "SELECT count(*)::int FROM episodes WHERE title_id = $1 AND season > 0
                AND (air_date <= $2) IS NOT TRUE AND ",
            has_leaked!("episodes", "now()")
        );
        let count = sqlx::query_scalar(count).bind(title.id).bind(day);
        Ok(Total {
            aired: aired.or(title.total_episodes),
            // The number that the catalogue announces has them all.
            leaked: match aired {
                Some(_) => count.fetch_one(&mut *self.0).await?,
                None => 0,
            },
        })
    }

    /// How many episodes are marked in an entry, by the day it is for its owner.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn marked(&mut self, entry: i32, today: NaiveDate) -> Result<Marked> {
        let count = concat!(
            "SELECT (SELECT count(*)::int FROM episode_watches WHERE media_item_id = $1) AS watched, ",
            specials!(),
            " AS specials, ",
            unlisted!(),
            " + ",
            early!("$2", "media_items.user_id"),
            " AS unlisted FROM media_items WHERE id = $1"
        );
        let count = sqlx::query_as(count).bind(entry).bind(today);
        Ok(count.fetch_one(&mut *self.0).await?)
    }

    /// Has the status of those who are watching a series or have finished it looked at again, after the
    /// catalogue said that it ended or goes on. It only notes the title, for [`Database::settle_step`]:
    /// whoever tells of the series holds it, and an owner who grades it holds their entry and waits for
    /// the title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn settle_entries(&mut self, title: i32) -> Result<()> {
        let note = "INSERT INTO unsettled_titles (title_id, after_entry) VALUES ($1, 0)
            ON CONFLICT (title_id) DO UPDATE SET after_entry = 0, by_leak = false";
        sqlx::query(note).bind(title).execute(&mut *self.0).await?;
        Ok(())
    }

    /// The same after a leak of this title was opened or closed.
    /// Nothing happened that others may know of, so it dates no entry, unless the catalogue said something
    /// of the title too.
    pub(crate) async fn settle_leak(&mut self, title: i32) -> Result<()> {
        let note =
            "INSERT INTO unsettled_titles (title_id, after_entry, by_leak) VALUES ($1, 0, true)
            ON CONFLICT (title_id) DO UPDATE SET after_entry = 0";
        sqlx::query(note).bind(title).execute(&mut *self.0).await?;
        Ok(())
    }

    /// Writes down from where on a title's entries are still to be looked at, or that none are.
    async fn note_unsettled(&mut self, title: i32, last: Option<i32>) -> Result<()> {
        let note = if let Some(last) = last {
            let note = "UPDATE unsettled_titles SET after_entry = $2 WHERE title_id = $1";
            sqlx::query(note).bind(title).bind(last)
        } else {
            sqlx::query("DELETE FROM unsettled_titles WHERE title_id = $1").bind(title)
        };
        note.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Looks at the entries after one, or at an account's, as many as fit. The last of them, unless it was the title's.
    /// A finished one whose episodes are still to be marked ([`Work::await_seasons`]) is looked at when
    /// they are. Those that change are dated so, or keep their date.
    async fn settle_after(
        &mut self,
        (title, whose): (&Title, Whose),
        dated: Option<DateTime<Utc>>,
    ) -> Result<Option<i32>> {
        let entries = concat!(
            "SELECT id, status::text AS status, episodes_watched AS watched, ",
            specials!(),
            " AS specials, ",
            unlisted!(),
            " + ",
            early!("$4", "media_items.user_id"),
            " AS unlisted, ",
            shows_leaks!("media_items.user_id"),
            " AS shows_leaks FROM media_items WHERE title_id = $1 AND id > $2
                AND ($5::int IS NULL OR user_id = $5)
                AND (status = 'watching' OR (status = 'completed' AND NOT EXISTS
                    (SELECT FROM late_seasons WHERE media_item_id = media_items.id))) ORDER BY id LIMIT $3"
        );
        let now = Utc::now();
        let [out, somewhere] = [now, now + FURTHEST_AHEAD].map(|at| at.date_naive());
        let entries = sqlx::query_as(entries).bind(title.id).bind(whose.after);
        let entries = entries.bind(AT_ONCE).bind(somewhere).bind(whose.user);
        let rows: Vec<Row> = entries.fetch_all(&mut *self.0).await?;
        let is_full = i64::try_from(rows.len()).is_ok_and(|count| count >= AT_ONCE);
        let last = rows.last().filter(|_| is_full).map(|row| row.id);
        let totals = Totals {
            out: self.total(title, out).await?,
            out_somewhere: self.total(title, somewhere).await?,
        };
        let changed = Settled::of(rows, title, totals);
        if !changed.ids.is_empty() {
            self.hold_owners(&changed.ids).await?;
            let count = self.set_statuses(&changed, dated).await?;
            tracing::info!("{count} entries of title {} have another status", title.id);
        }
        Ok(last)
    }

    /// Holds entries and then the accounts they are of, each by number: in the order requests do, and all
    /// that write to many of them.
    pub(crate) async fn hold_owners(&mut self, entries: &[i32]) -> Result<()> {
        for hold in [
            "SELECT FROM media_items WHERE id = ANY($1) ORDER BY id FOR NO KEY UPDATE",
            "SELECT FROM users WHERE id IN (SELECT user_id FROM media_items WHERE id = ANY($1))
                ORDER BY id FOR NO KEY UPDATE",
        ] {
            let hold = sqlx::query(hold).bind(entries);
            hold.execute(&mut *self.0).await?;
        }
        Ok(())
    }

    /// One that its owner changed since it was looked at stays: it was settled then, by itself.
    async fn set_statuses(
        &mut self,
        changed: &Settled,
        dated: Option<DateTime<Utc>>,
    ) -> Result<u64> {
        let set = "UPDATE media_items SET status = given.after::watchstatus,
                updated_at = coalesce($5, updated_at)
            FROM unnest($1::int[], $2::int[], $3::text[], $4::text[])
                AS given (entry, watched, before, after)
            WHERE id = given.entry AND episodes_watched = given.watched
                AND status = given.before::watchstatus";
        let set = sqlx::query(set).bind(&changed.ids).bind(&changed.watched);
        let set = set.bind(&changed.before).bind(&changed.after);
        let set = set.bind(dated).execute(&mut *self.0).await?;
        Ok(set.rows_affected())
    }
}

impl Database {
    /// The next title after one of which entries are to be looked at ([`Work::settle_entries`]).
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn next_unsettled(&self, after: i32) -> Result<Option<i32>> {
        let mut work = self.begin().await?;
        let next =
            "SELECT title_id FROM unsettled_titles WHERE title_id > $1 ORDER BY title_id LIMIT 1";
        let next = sqlx::query_scalar(next).bind(after);
        Ok(next.fetch_optional(&mut *work.0).await?)
    }

    /// Looks at the next thousand entries of such a title. Whether there are more; none also when
    /// another server is at them.
    ///
    /// # Errors
    ///
    /// When the database fails, or it gave way to a request ([`crate::Failure::gave_way`]).
    pub async fn settle_step(&self, title: i32) -> Result<bool> {
        let mut work = self.begin_giving_way().await?;
        let from = "SELECT after_entry, by_leak FROM unsettled_titles WHERE title_id = $1
            FOR UPDATE SKIP LOCKED";
        let from = sqlx::query_as(from).bind(title);
        let from: Option<(i32, bool)> = from.fetch_optional(&mut *work.0).await?;
        let Some((after, by_leak)) = from else {
            return Ok(false);
        };
        let dated = (!by_leak).then(Utc::now);
        let last = match work.title(title).await? {
            Some(title) => {
                let whose = Whose { after, user: None };
                work.settle_after((&title, whose), dated).await?
            }
            None => None,
        };
        work.note_unsettled(title, last).await?;
        work.commit().await?;
        Ok(last.is_some())
    }

    /// The next account after one that chose otherwise about leaks and whose entries are still to be looked at.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn next_undecided(&self, after: i32) -> Result<Option<i32>> {
        let mut work = self.begin().await?;
        let next =
            "SELECT user_id FROM unsettled_accounts WHERE user_id > $1 ORDER BY user_id LIMIT 1";
        let next = sqlx::query_scalar(next).bind(after);
        Ok(next.fetch_optional(&mut *work.0).await?)
    }

    /// Looks at the entries of such an account that are of a series with a leak that hasn't aired. Others see
    /// no change by it, so it dates none.
    ///
    /// # Errors
    ///
    /// When the database fails, or it gave way to a request ([`crate::Failure::gave_way`]).
    pub async fn settle_account(&self, user: i32) -> Result<()> {
        let mut work = self.begin_giving_way().await?;
        let hold = "SELECT user_id FROM unsettled_accounts WHERE user_id = $1
            FOR UPDATE SKIP LOCKED";
        let hold = sqlx::query_scalar(hold).bind(user);
        let waiting: Option<i32> = hold.fetch_optional(&mut *work.0).await?;
        if waiting.is_none() {
            return Ok(());
        }
        let titles = "SELECT title_id FROM media_items WHERE user_id = $1 AND title_id IN (
                SELECT title_id FROM episode_leaks
                    LEFT JOIN episodes USING (title_id, season, episode_number)
                WHERE opened_at IS NOT NULL AND (air_date <= $2) IS NOT TRUE)
            ORDER BY media_items.id";
        let titles = sqlx::query_scalar(titles).bind(user);
        let titles = titles.bind(Utc::now().date_naive());
        let titles: Vec<i32> = titles.fetch_all(&mut *work.0).await?;
        for title in titles {
            if let Some(title) = work.title(title).await? {
                let whose = Whose {
                    after: 0,
                    user: Some(user),
                };
                work.settle_after((&title, whose), None).await?;
            }
        }
        let done = sqlx::query("DELETE FROM unsettled_accounts WHERE user_id = $1").bind(user);
        done.execute(&mut *work.0).await?;
        work.commit().await
    }
}
