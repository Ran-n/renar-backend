/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:06.118030
+ Revised: 	2026/12/28 00:57:51.954355
*/

//! What a change of a series makes of the entries of everyone who has it, a thousand at a time: one
//! that very many people have would hold them all, and the title, for too long.

use chrono::Utc;
use renar_model_library::{Cause, Standing, Status, has_ended};
use sqlx::FromRow;

use crate::titles::Title;
use crate::{Database, Result, Work};

/// How many entries are looked at in one go.
const AT_ONCE: i64 = 1000;

#[derive(FromRow)]
struct Row {
    id: i32,
    status: String,
    watched: i32,
    specials: i64,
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
    fn of(rows: Vec<Row>, title: &Title, total: Option<i32>) -> Self {
        let mut changed = Self::default();
        for row in rows {
            let Some(status) = Status::named(&row.status) else {
                continue;
            };
            let standing = Standing {
                status,
                watched: row.watched,
                specials: i32::try_from(row.specials).unwrap_or(i32::MAX),
                total,
                is_airing: !has_ended(title.show_status.as_deref()),
            };
            let settled = standing.settled(Cause::Catalogue);
            if settled != status {
                changed.ids.push(row.id);
                changed.watched.push(row.watched);
                changed.before.push(row.status);
                changed.after.push(settled.name());
            }
        }
        changed
    }
}

impl Work {
    /// How many episodes of a series were shown, the specials aside. None when its episodes aren't
    /// known yet: the number the catalogue announces must do then, though it counts some that are
    /// still to come.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn shown_episodes(&mut self, title: i32) -> Result<Option<i32>> {
        let count = "SELECT count(*)::int AS known,
                (count(*) FILTER (WHERE air_date <= $2))::int AS shown
            FROM episodes WHERE title_id = $1 AND season > 0";
        let count = sqlx::query_as(count)
            .bind(title)
            .bind(Utc::now().date_naive());
        let (known, shown): (i32, i32) = count.fetch_one(&mut *self.0).await?;
        Ok((known > 0).then_some(shown))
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
        self.note_unsettled(title, Some(0)).await
    }

    /// Writes down from where on a title's entries are still to be looked at, or that none are.
    async fn note_unsettled(&mut self, title: i32, last: Option<i32>) -> Result<()> {
        let note = if let Some(last) = last {
            let note = "INSERT INTO unsettled_titles (title_id, after_entry) VALUES ($1, $2)
                ON CONFLICT (title_id) DO UPDATE SET after_entry = excluded.after_entry";
            sqlx::query(note).bind(title).bind(last)
        } else {
            sqlx::query("DELETE FROM unsettled_titles WHERE title_id = $1").bind(title)
        };
        note.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Looks at the entries after one, as many as fit. The last of them, unless it was the title's.
    async fn settle_after(&mut self, title: &Title, after: i32) -> Result<Option<i32>> {
        let entries = "SELECT id, status::text AS status, episodes_watched AS watched,
                (SELECT count(*) FROM episode_watches WHERE media_item_id = media_items.id
                    AND season <= 0) AS specials
            FROM media_items WHERE title_id = $1 AND id > $2
                AND status IN ('watching', 'completed') ORDER BY id LIMIT $3";
        let entries = sqlx::query_as(entries).bind(title.id).bind(after);
        let rows: Vec<Row> = entries.bind(AT_ONCE).fetch_all(&mut *self.0).await?;
        let is_full = i64::try_from(rows.len()).is_ok_and(|count| count >= AT_ONCE);
        let last = rows.last().filter(|_| is_full).map(|row| row.id);
        let shown = self.shown_episodes(title.id).await?;
        let changed = Settled::of(rows, title, shown.or(title.total_episodes));
        if !changed.ids.is_empty() {
            self.hold_owners(&changed.ids).await?;
            let count = self.set_statuses(&changed).await?;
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
    async fn set_statuses(&mut self, changed: &Settled) -> Result<u64> {
        let set = "UPDATE media_items SET status = given.after::watchstatus, updated_at = $5
            FROM unnest($1::int[], $2::int[], $3::text[], $4::text[])
                AS given (entry, watched, before, after)
            WHERE id = given.entry AND episodes_watched = given.watched
                AND status = given.before::watchstatus";
        let set = sqlx::query(set).bind(&changed.ids).bind(&changed.watched);
        let set = set.bind(&changed.before).bind(&changed.after);
        let set = set.bind(Utc::now()).execute(&mut *self.0).await?;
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
        let from = "SELECT after_entry FROM unsettled_titles WHERE title_id = $1
            FOR UPDATE SKIP LOCKED";
        let from = sqlx::query_scalar(from).bind(title);
        let from: Option<i32> = from.fetch_optional(&mut *work.0).await?;
        let Some(after) = from else {
            return Ok(false);
        };
        let last = match work.title(title).await? {
            Some(title) => work.settle_after(&title, after).await?,
            None => None,
        };
        work.note_unsettled(title, last).await?;
        work.commit().await?;
        Ok(last.is_some())
    }
}
