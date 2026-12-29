/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 19:18:09.654335
+ Revised: 	2026/12/29 23:41:40.163347
*/

//! What others see of an entry: how far its owner is, without what they watched of episodes that haven't aired.
//!
//! An early watch can change the status, and it dates the entry; nobody can tell from the new ones what they were.
//! So what others saw before it is kept (`early_statuses`). Of an entry without an early watch they see what is
//! stored, but for two things that tell of an episode that hasn't aired: progress that was typed in up to one,
//! and a finished series that a leak opened again.

use chrono::{DateTime, Utc};
use renar_model_library::{Cause, Standing, Status, has_ended};
use sqlx::FromRow;

use super::Entry;
use super::out::{hidden_marks, is_kept, is_open, is_unaired, official_day, shows_leaks, unaired};
use super::standing::{specials, unlisted};
use crate::{Result, Work};

/// What others see of an entry at some moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    status: Status,
    watched: i32,
    changed_at: DateTime<Utc>,
}

/// An entry of a series with an episode that hasn't aired, as others may know it.
#[derive(FromRow)]
pub(crate) struct Shown {
    pub(crate) id: i32,
    /// What its owner sees.
    #[sqlx(try_from = "String")]
    status: Status,
    updated_at: DateTime<Utc>,
    show_status: Option<String>,
    /// How many episodes its owner saw, how many of those were specials, and how many regular ones aren't
    /// listed, as far as others know.
    watched: i32,
    specials: i32,
    unlisted: i32,
    /// How many of them they saw early, the specials too, and the regular ones alone.
    early: i32,
    early_regular: i32,
    /// How many regular episodes aired.
    aired: i32,
    /// The most there can be to have seen, besides marked specials and what isn't listed. None when nothing
    /// is still to come, or the older seasons aren't known: then a higher number says nothing.
    most: Option<i32>,
    /// Whether a regular one is known to be still to come.
    is_unfinished: bool,
    /// Whether it was finished and its episodes are still to be marked.
    is_late: bool,
    /// Whether its owner is watching it and has a leak left to see.
    has_leak_left: bool,
    /// What was kept, if that counts still, and the date the entry had then.
    kept_status: Option<String>,
    kept_watched: Option<i32>,
    kept_changed_at: Option<DateTime<Utc>>,
    kept_updated_at: Option<DateTime<Utc>>,
    /// Where its owner is.
    season: Option<i32>,
    episode: Option<i32>,
}

/// The last place is the last mark that isn't hidden. Without hidden marks it is where the owner says they are,
/// or, if that hasn't aired, at the last episode before it that did.
///
/// A number that was typed in counts the specials there are, unless the place says that it is of regular
/// episodes. A leak is left also as long as nobody looked at the entry since it was closed, or since its owner
/// turned leaks off.
const SHOWN: &str = concat!(
    "SELECT media_items.id, media_items.status::text AS status, media_items.updated_at, show_status,
        episodes_watched AS watched, ",
    specials!(),
    " AS specials, ",
    unlisted!(told),
    " AS unlisted, early.count AS early, early.regular AS early_regular, aired,
        CASE WHEN known > may_have_aired AND seasons = last_season THEN may_have_aired
            + CASE WHEN is_ahead THEN 0 ELSE greatest(0, listed_specials - ",
    specials!(),
    ") END END AS most, known > may_have_aired AS is_unfinished,
        EXISTS (SELECT FROM late_seasons WHERE media_item_id = media_items.id) AS is_late,
        media_items.status = 'watching' AND EXISTS (SELECT FROM episode_leaks AS leak
            JOIN episodes USING (title_id, season, episode_number)
            WHERE title_id = media_items.title_id AND season > 0 AND opened_at IS NOT NULL AND (air_date <= ",
    official_day!(),
    ") IS NOT TRUE AND ((",
    is_open!(),
    " AND ",
    shows_leaks!("media_items.user_id"),
    ") OR EXISTS (SELECT FROM unsettled_titles WHERE title_id = media_items.title_id)
                OR EXISTS (SELECT FROM unsettled_accounts WHERE user_id = media_items.user_id)))
            AS has_leak_left,
        kept.status::text AS kept_status, kept.watched AS kept_watched, kept.changed_at AS kept_changed_at,
        kept.updated_at AS kept_updated_at,
        CASE WHEN early.count > 0 THEN last.season WHEN is_ahead THEN place.season
            ELSE current_season END AS season,
        CASE WHEN early.count > 0 THEN last.episode WHEN is_ahead THEN place.episode_number
            ELSE current_episode END AS episode
    FROM media_items JOIN titles ON titles.id = media_items.title_id
    LEFT JOIN early_statuses AS kept ON kept.media_item_id = media_items.id AND ",
    is_kept!(),
    "
    CROSS JOIN LATERAL (SELECT count(*)::int AS count,
        (count(*) FILTER (WHERE mark.season > 0))::int AS regular ",
    hidden_marks!(),
    ") AS early
    CROSS JOIN LATERAL (SELECT count(*) FILTER (WHERE season > 0) AS known,
            count(DISTINCT season) FILTER (WHERE season > 0) AS seasons, max(season) AS last_season,
            (count(*) FILTER (WHERE season <= 0))::int AS listed_specials,
            (count(*) FILTER (WHERE season > 0 AND air_date <= ",
    official_day!(),
    "))::int AS aired, (count(*) FILTER (WHERE season > 0 AND (air_date > ",
    official_day!(),
    ") IS NOT TRUE))::int AS may_have_aired
        FROM episodes WHERE title_id = media_items.title_id) AS counted
    CROSS JOIN LATERAL (SELECT coalesce(bool_or((ahead.season, ahead.episode_number)
                <= (current_season, current_episode)), false)
            AND (coalesce(bool_or((ahead.season, ahead.episode_number)
                    = (current_season, current_episode)), false)
                OR NOT EXISTS (SELECT FROM episodes WHERE title_id = media_items.title_id
                    AND season = current_season AND episode_number = current_episode)) AS is_ahead FROM ",
    unaired!("media_items.title_id"),
    " AS ahead WHERE ahead.season > 0) AS stands
    LEFT JOIN LATERAL (SELECT season, episode FROM episode_watches AS seen
        WHERE early.count > 0 AND media_item_id = media_items.id AND NOT EXISTS (SELECT ",
    hidden_marks!(),
    " WHERE (mark.season, mark.episode) = (seen.season, seen.episode))
        ORDER BY season DESC, episode DESC LIMIT 1) AS last ON true
    LEFT JOIN LATERAL (SELECT season, episode_number FROM episodes
        WHERE is_ahead AND title_id = media_items.title_id AND season > 0 AND air_date <= ",
    official_day!(),
    " AND (season, episode_number) <= (current_season, current_episode)
        ORDER BY season DESC, episode_number DESC LIMIT 1) AS place ON true
    WHERE media_items.id = ANY($1) AND EXISTS (SELECT FROM ",
    unaired!("media_items.title_id"),
    " AS ahead)"
);

impl Work {
    /// How others may know those of these entries that are of a series with an episode that hasn't aired.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub(crate) async fn shown_to_others(&mut self, entries: &[i32]) -> Result<Vec<Shown>> {
        let shown = sqlx::query_as(SHOWN).bind(entries);
        Ok(shown.fetch_all(&mut *self.0).await?)
    }

    /// Makes of entries what somebody else is to see: as if their owners hadn't watched what hasn't aired, and
    /// had nothing more to see for a leak. Not of the grade of a whole title, which says nothing of one episode.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub(super) async fn hide_early(&mut self, entries: &mut [Entry]) -> Result<()> {
        let ids: Vec<i32> = entries.iter().map(|entry| entry.id).collect();
        for one in self.shown_to_others(&ids).await? {
            if let Some(entry) = entries.iter_mut().find(|entry| entry.id == one.id) {
                one.write(entry);
            }
        }
        Ok(())
    }

    /// What others see of an entry, for [`Work::show_chosen_status`] once it is another.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn seen_by_others(&mut self, entry: &Entry) -> Result<Seen> {
        let shown = self.shown_to_others(&[entry.id]).await?;
        Ok(shown.first().map_or_else(
            || Seen {
                status: entry.status,
                watched: entry.episodes_watched,
                changed_at: entry.updated_at,
            },
            Shown::seen,
        ))
    }

    /// Keeps what others go on seeing after the marks of an entry changed, if one of them is of an episode that
    /// hasn't aired. `before` is the entry as it was until then.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn keep_shown_status(&mut self, before: &Entry) -> Result<()> {
        self.keep(before.id, |shown| (shown.seen_before(before), None))
            .await
    }

    /// The same after something else about the watch of one episode, by season and number: only if that hasn't
    /// aired. Of any other it is theirs to know.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn hide_change(&mut self, before: &Entry, episode: (i32, i32)) -> Result<()> {
        let find = concat!("SELECT ", is_unaired!("$1", "$2", "$3"));
        let find = sqlx::query_scalar(find).bind(before.title.id);
        let find = find.bind(episode.0).bind(episode.1);
        if find.fetch_one(&mut *self.0).await? {
            self.keep_shown_status(before).await?;
        }
        Ok(())
    }

    /// The same for an entry that came with its early watches: with nothing else it isn't begun.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn keep_first_status(&mut self, entry: i32) -> Result<()> {
        self.keep(entry, |shown| (shown.seen(), None)).await
    }

    /// The same after the owner of an entry chose a status. That they leave a series or put it off is told at
    /// once. That they watch it or finished it may be for the early episode alone, and an app says it by itself
    /// after one was marked: `seen`, from before the change, stays.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn show_chosen_status(
        &mut self,
        entry: i32,
        (seen, status): (Seen, Status),
    ) -> Result<()> {
        let told = Some(status).filter(|one| !matches!(one, Status::Watching | Status::Completed));
        self.keep(entry, |_| (seen, told)).await
    }

    /// Keeps what others saw before, or the status that they are told now.
    async fn keep(
        &mut self,
        entry: i32,
        before: impl Fn(&Shown) -> (Seen, Option<Status>),
    ) -> Result<()> {
        let shown = self.shown_to_others(&[entry]).await?;
        let Some(shown) = shown.first().filter(|shown| shown.early > 0) else {
            let forget = "DELETE FROM early_statuses WHERE media_item_id = $1";
            let forget = sqlx::query(forget).bind(entry);
            forget.execute(&mut *self.0).await?;
            return Ok(());
        };
        let (seen, told) = before(shown);
        let next = shown.after(seen, told);
        let keep = concat!(
            "INSERT INTO early_statuses (media_item_id, status, watched, changed_at, updated_at, last_mark)
            SELECT id, $2::watchstatus, $3, $4, updated_at, (SELECT max(mark.id) ",
            hidden_marks!(),
            ") FROM media_items WHERE id = $1
            ON CONFLICT (media_item_id) DO UPDATE SET status = excluded.status, watched = excluded.watched,
                changed_at = excluded.changed_at, updated_at = excluded.updated_at,
                last_mark = excluded.last_mark"
        );
        let keep = sqlx::query(keep).bind(entry).bind(next.status.name());
        let keep = keep.bind(next.watched).bind(next.changed_at);
        keep.execute(&mut *self.0).await?;
        Ok(())
    }
}

impl Shown {
    /// So many episodes, without those that can't have been seen: a number that was typed in can count some
    /// that haven't aired.
    fn capped(&self, count: i32) -> i32 {
        let marked = self.specials - (self.early - self.early_regular) + self.unlisted;
        let most = self.most.map_or(i32::MAX, |most| most + marked);
        count.min(most).max(0)
    }

    /// How many episodes others know of.
    pub(crate) fn watched(&self) -> i32 {
        self.capped(self.watched - self.early)
    }

    fn seen(&self) -> Seen {
        Seen {
            status: self.status(),
            watched: self.watched(),
            changed_at: self.changed_at(),
        }
    }

    /// What was kept, with the date it is for an entry that was last changed so.
    fn kept(&self, updated_at: DateTime<Utc>) -> Option<Seen> {
        let is_last = self.kept_updated_at == Some(updated_at);
        Some(Seen {
            status: Status::named(self.kept_status.as_deref()?)?,
            watched: self.kept_watched?,
            changed_at: self
                .kept_changed_at
                .filter(|_| is_last)
                .unwrap_or(updated_at),
        })
    }

    /// What others saw of the entry while it was still as given, when these marks are of a moment ago.
    fn seen_before(&self, before: &Entry) -> Seen {
        self.kept(before.updated_at).unwrap_or(Seen {
            status: before.status,
            watched: self.capped(before.episodes_watched),
            changed_at: before.updated_at,
        })
    }

    /// What they see from now on.
    fn after(&self, seen: Seen, told: Option<Status>) -> Seen {
        let watched = self.watched();
        let is_news = told.is_some() || watched != seen.watched;
        Seen {
            status: told.unwrap_or_else(|| self.status_after(seen)),
            watched,
            changed_at: if is_news {
                self.updated_at
            } else {
                seen.changed_at
            },
        }
    }

    fn changed_at(&self) -> DateTime<Utc> {
        let kept = self.kept(self.updated_at);
        kept.map_or(self.updated_at, |kept| kept.changed_at)
    }

    /// The status for others: what is stored, unless there is something to hide. When nothing was kept, as
    /// after a day was put off, an entry that has nothing but early watches isn't begun.
    pub(crate) fn status(&self) -> Status {
        if self.early == 0 && !self.has_leak_left {
            return self.status;
        }
        let is_at_it = matches!(self.status, Status::Watching | Status::Completed);
        match self.kept(self.updated_at) {
            Some(kept) => self.status_after(kept),
            None if self.early > 0 && self.watched() == 0 && is_at_it => Status::WantToWatch,
            None => self.status_after(Seen {
                status: self.status,
                watched: self.watched(),
                changed_at: self.updated_at,
            }),
        }
    }

    /// The status by the official dates of whoever was seen so before. One that they chose, such as paused, says
    /// nothing of an early watch, and changes with another one only.
    fn status_after(&self, before: Seen) -> Status {
        let standing = Standing {
            status: before.status,
            watched: self.watched(),
            specials: self.specials - (self.early - self.early_regular),
            unlisted: self.unlisted,
            total: Some(self.aired),
            is_airing: !has_ended(self.show_status.as_deref()),
        };
        match before.status {
            Status::Completed if self.is_late => Status::Completed,
            // Nothing of it aired that they could have finished.
            Status::Completed if self.aired == 0 && self.is_unfinished => Status::WantToWatch,
            Status::Watching | Status::Completed => standing.settled(Cause::Catalogue),
            status if self.watched() == before.watched => status,
            _ => standing.settled(Cause::Catalogue),
        }
    }

    fn write(&self, entry: &mut Entry) {
        entry.status = self.status();
        entry.episodes_watched = self.watched();
        (entry.current_season, entry.current_episode) = (self.season, self.episode);
        entry.updated_at = self.changed_at();
    }
}
