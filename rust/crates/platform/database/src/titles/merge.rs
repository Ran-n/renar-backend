/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.618213
+ Revised: 	2026/12/29 19:45:26.860519
*/

//! Joining two titles that turn out to be one.

use chrono::Utc;
use sqlx::AssertSqlSafe;

use crate::{Database, Result, Work};

/// Tables whose rows move to the title that stays, unless it has one with the same key: then that
/// one counts, since it goes with the title that is known for sure.
const MOVED: [(&str, &[&str]); 4] = [
    ("reviews", &["user_id"]),
    ("list_items", &["list_id"]),
    ("user_badges", &["user_id", "badge_code", "tier"]),
    ("user_badge_titles", &["badge_id"]),
];
/// Links of which the title that stays keeps its own and takes the others'.
const JOINED: [(&str, &str); 4] = [
    ("title_genres", "genre_id"),
    ("title_companies", "company_id"),
    ("title_networks", "network_id"),
    ("title_countries", "country_code"),
];
/// What the title that stays takes from the other where it has nothing. The number at `TheTVDB` is
/// one title's only, so it moves by itself.
const FILLED: [&str; 13] = [
    "poster_url",
    "backdrop_url",
    "runtime_minutes",
    "total_episodes",
    "total_seasons",
    "original_language",
    "overview",
    "tagline",
    "imdb_id",
    "wikidata_id",
    "year",
    "release_date",
    "page_count",
];

/// How many entries move in one transaction. Their owners wait for it, half a second or so: one of a
/// thousand took several, because each entry and grade adds to the same totals.
const AT_ONCE: i64 = 250;

/// Of two leaks of one episode the last decision stays, and any before none. The first sign is the older one.
const LEAKS: &str = "INSERT INTO episode_leaks AS kept
        (title_id, season, episode_number, first_seen_at, opened_at, refused_at, decided_by)
    SELECT $2, season, episode_number, first_seen_at, opened_at, refused_at, decided_by
    FROM episode_leaks WHERE title_id = $1
    ON CONFLICT (title_id, season, episode_number) DO UPDATE
    SET first_seen_at = least(kept.first_seen_at, excluded.first_seen_at),
        (opened_at, refused_at, decided_by) = (SELECT opened, refused, who
            FROM (VALUES (kept.opened_at, kept.refused_at, kept.decided_by),
                    (excluded.opened_at, excluded.refused_at, excluded.decided_by))
                AS decided (opened, refused, who)
            ORDER BY greatest(opened, refused) DESC NULLS LAST LIMIT 1)";

impl Work {
    /// Runs a statement about the two: `$1` is the title that goes, `$2` the one that stays. Its
    /// text is made only of this file's own names.
    async fn between(&mut self, (gone, kept): (i32, i32), sql: String) -> Result<()> {
        let run = sqlx::query(AssertSqlSafe(sql)).bind(gone).bind(kept);
        run.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Makes one title of two: everything that points at `gone` points at `kept` afterwards, and
    /// `gone`'s number leads there. Gives the pictures that were taken down with entries that
    /// someone had for both, for whoever ends the transaction to drop.
    ///
    /// It holds the titles before the entries, which requests don't, so it is for a transaction that
    /// gives way ([`Database::begin_giving_way`]), after [`Database::join_step`] took most entries over.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn merge_titles(&mut self, gone: i32, kept: i32) -> Result<Vec<i32>> {
        if gone == kept {
            return Ok(Vec::new());
        }
        let pair = (gone, kept);
        self.take_time().await?;
        self.hold_pair(pair).await?;
        let entries = "SELECT id FROM media_items WHERE title_id = $1 ORDER BY id";
        let entries = sqlx::query_scalar(entries).bind(gone);
        let entries: Vec<i32> = entries.fetch_all(&mut *self.0).await?;
        let pictures = self.merge_entries(pair, &entries).await?;
        self.merge_episodes(pair).await?;
        self.merge_rows(pair).await?;
        self.merge_links(pair).await?;
        self.merge_facts(pair).await?;
        for sql in [
            "UPDATE title_redirects SET new_id = $2 WHERE new_id = $1",
            "INSERT INTO title_redirects (old_id, new_id) VALUES ($1, $2)",
        ] {
            self.between(pair, sql.to_owned()).await?;
        }
        let delete = sqlx::query("DELETE FROM titles WHERE id = $1").bind(gone);
        delete.execute(&mut *self.0).await?;
        tracing::info!("title {gone} was joined to title {kept}");
        Ok(pictures)
    }

    /// Holds two titles by number. Whether both are there.
    async fn hold_pair(&mut self, (one, other): (i32, i32)) -> Result<bool> {
        let hold = "SELECT id FROM titles WHERE id IN ($1, $2) ORDER BY id FOR NO KEY UPDATE";
        let hold = sqlx::query(hold).bind(one).bind(other);
        Ok(hold.fetch_all(&mut *self.0).await?.len() == 2)
    }

    /// Of these entries of the title that goes, those of whoever has both titles go, and the others
    /// move.
    async fn merge_entries(
        &mut self,
        (gone, kept): (i32, i32),
        entries: &[i32],
    ) -> Result<Vec<i32>> {
        self.hold_owners(entries).await?;
        let twice = "SELECT gone.id FROM media_items AS gone
            JOIN media_items AS kept ON kept.user_id = gone.user_id AND kept.title_id = $2
            WHERE gone.id = ANY($1) AND gone.title_id = $3 ORDER BY gone.id";
        // Another server may have moved some since: those are of the title that stays.
        let twice = sqlx::query_scalar(twice).bind(entries);
        let twice = twice.bind(kept).bind(gone);
        let twice: Vec<i32> = twice.fetch_all(&mut *self.0).await?;
        if !twice.is_empty() {
            let count = twice.len();
            tracing::warn!("{count} people have both title {gone} and title {kept}: one goes");
        }
        let pictures = self.delete_entries(&twice).await?;
        let moved = "UPDATE media_items SET title_id = $2, updated_at = $3
            WHERE id = ANY($1) AND title_id = $4";
        let moved = sqlx::query(moved).bind(entries).bind(kept);
        let moved = moved.bind(Utc::now()).bind(gone);
        moved.execute(&mut *self.0).await?;
        Ok(pictures)
    }

    /// Two lists of episodes don't make one, as each catalogue numbers in its own way: the title that
    /// stays keeps its own, with the lengths only the other knew, or takes the other's if it has none.
    async fn merge_episodes(&mut self, pair: (i32, i32)) -> Result<()> {
        let runtimes = "UPDATE episodes AS kept SET runtime_minutes = gone.runtime_minutes
            FROM episodes AS gone WHERE kept.title_id = $2 AND gone.title_id = $1
                AND kept.season = gone.season AND kept.episode_number = gone.episode_number
                AND kept.runtime_minutes IS NULL AND gone.runtime_minutes IS NOT NULL";
        self.between(pair, runtimes.to_owned()).await?;
        let moved = "UPDATE episodes SET title_id = $2 WHERE title_id = $1
            AND NOT EXISTS (SELECT FROM episodes WHERE title_id = $2)";
        let moved = sqlx::query(moved).bind(pair.0).bind(pair.1);
        if moved.execute(&mut *self.0).await?.rows_affected() > 0 {
            let has_number = "SELECT tmdb_id IS NOT NULL FROM titles WHERE id = $1";
            let has_number = sqlx::query_scalar(has_number).bind(pair.1);
            if has_number.fetch_one(&mut *self.0).await? {
                self.borrow_episodes(pair.1).await?;
            }
            return Ok(());
        }
        let twice = sqlx::query("DELETE FROM episodes WHERE title_id = $1").bind(pair.0);
        if twice.execute(&mut *self.0).await?.rows_affected() > 0 {
            self.settle_entries(pair.1).await?;
        }
        Ok(())
    }

    async fn merge_rows(&mut self, pair: (i32, i32)) -> Result<()> {
        for likes in ["review_likes", "review_reports"] {
            let sql = format!(
                "DELETE FROM {likes} WHERE review_id IN (SELECT gone.id FROM reviews AS gone
                    JOIN reviews AS kept ON kept.user_id = gone.user_id AND kept.title_id = $2
                    WHERE gone.title_id = $1)"
            );
            self.between(pair, sql).await?;
        }
        for (table, key) in MOVED {
            let same = key
                .iter()
                .map(|name| format!("AND kept.{name} = gone.{name}"));
            let same = same.collect::<Vec<_>>().join(" ");
            let twice = format!(
                "DELETE FROM {table} AS gone USING {table} AS kept
                WHERE gone.title_id = $1 AND kept.title_id = $2 {same}"
            );
            self.between(pair, twice).await?;
            let moved = format!("UPDATE {table} SET title_id = $2 WHERE title_id = $1");
            self.between(pair, moved).await?;
        }
        // No two titles have one number, so whatever was told of this one isn't about the other.
        self.forget_answers(pair.0).await?;
        let unsettled = "INSERT INTO unsettled_titles AS kept (title_id, after_entry, by_leak)
            SELECT $2, 0, by_leak FROM unsettled_titles WHERE title_id = $1
            ON CONFLICT (title_id) DO UPDATE SET after_entry = 0, by_leak = kept.by_leak AND excluded.by_leak";
        self.between(pair, unsettled.to_owned()).await?;
        self.between(pair, LEAKS.to_owned()).await?;
        let comments = "UPDATE comments SET title_id = $2 WHERE title_id = $1";
        self.between(pair, comments.to_owned()).await?;
        // Triggers moved each rating with its watch: these are down to zero.
        let ratings = "DELETE FROM episode_rating_aggregates WHERE title_id = $1";
        let ratings = sqlx::query(ratings).bind(pair.0);
        ratings.execute(&mut *self.0).await?;
        Ok(())
    }

    async fn merge_links(&mut self, pair: (i32, i32)) -> Result<()> {
        for (table, column) in JOINED {
            let take = format!(
                "INSERT INTO {table} (title_id, {column})
                SELECT $2, {column} FROM {table} WHERE title_id = $1 ON CONFLICT DO NOTHING"
            );
            self.between(pair, take).await?;
        }
        for table in ["title_people", "title_authors"] {
            // All of them or none: two casts don't make one.
            let take = format!(
                "UPDATE {table} SET title_id = $2 WHERE title_id = $1
                    AND NOT EXISTS (SELECT FROM {table} WHERE title_id = $2)"
            );
            self.between(pair, take).await?;
        }
        for (side, other) in [
            ("source_title_id", "adaptation_title_id"),
            ("adaptation_title_id", "source_title_id"),
        ] {
            let take = format!(
                "UPDATE title_adaptations AS link SET {side} = $2
                WHERE link.{side} = $1 AND link.{other} <> $2 AND NOT EXISTS (
                    SELECT FROM title_adaptations AS own
                    WHERE own.{side} = $2 AND own.{other} = link.{other})"
            );
            self.between(pair, take).await?;
        }
        let editions = "UPDATE editions SET title_id = $2 WHERE title_id = $1";
        self.between(pair, editions.to_owned()).await?;
        let linked = JOINED.map(|(table, _)| table);
        for table in linked.into_iter().chain(["title_people", "title_authors"]) {
            let drop = format!("DELETE FROM {table} WHERE title_id = $1");
            let drop = sqlx::query(AssertSqlSafe(drop)).bind(pair.0);
            drop.execute(&mut *self.0).await?;
        }
        Ok(())
    }

    async fn merge_facts(&mut self, pair: (i32, i32)) -> Result<()> {
        let fill = FILLED.map(|name| format!("{name} = coalesce(kept.{name}, gone.{name})"));
        let fill = format!(
            "UPDATE titles AS kept SET {} FROM titles AS gone WHERE kept.id = $2 AND gone.id = $1",
            fill.join(", ")
        );
        self.between(pair, fill).await?;
        let find = "SELECT gone.tvdb_id FROM titles AS gone, titles AS kept
            WHERE gone.id = $1 AND kept.id = $2 AND kept.tvdb_id IS NULL
                AND gone.tvdb_id IS NOT NULL";
        let number = sqlx::query_scalar(find).bind(pair.0).bind(pair.1);
        let number: Option<i32> = number.fetch_optional(&mut *self.0).await?;
        if let Some(number) = number {
            for (id, value) in [(pair.0, None), (pair.1, Some(number))] {
                let write = sqlx::query("UPDATE titles SET tvdb_id = $2 WHERE id = $1");
                let write = write.bind(id).bind(value);
                write.execute(&mut *self.0).await?;
            }
        }
        Ok(())
    }
}

impl Database {
    /// Whether so few have a title that it can be joined to another in one transaction.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn fits_one_step(&self, title: i32) -> Result<bool> {
        let mut work = self.begin().await?;
        let count = "SELECT count(*) <= $2 FROM (SELECT FROM media_items WHERE title_id = $1
            LIMIT $2 + 1) AS few";
        let count = sqlx::query_scalar(count).bind(title).bind(AT_ONCE);
        Ok(count.fetch_one(&mut *work.0).await?)
    }

    /// Takes the next 250 entries of a title over to the one it is about to be joined to
    /// ([`Work::merge_titles`]), as long as it has more than that. Gives the pictures that were taken
    /// down with some, to be dropped; none when the rest is few enough to go with the title.
    ///
    /// Both titles are whole after each step, and an owner has the entry on one of them. What a
    /// failure leaves is taken over by the next attempt.
    ///
    /// # Errors
    ///
    /// When the database fails, or it gave way to a request ([`crate::Failure::gave_way`]).
    pub async fn join_step(&self, gone: i32, kept: i32) -> Result<Option<Vec<i32>>> {
        let mut work = self.begin_giving_way().await?;
        let next = "SELECT id FROM media_items WHERE title_id = $1 ORDER BY id LIMIT $2";
        let next = sqlx::query_scalar(next).bind(gone).bind(AT_ONCE + 1);
        let mut entries: Vec<i32> = next.fetch_all(&mut *work.0).await?;
        if entries.pop().is_none() || i64::try_from(entries.len()).unwrap_or_default() < AT_ONCE {
            return Ok(None);
        }
        // In the order of requests: the entries and their owners, and then the titles.
        work.hold_owners(&entries).await?;
        if gone == kept || !work.hold_pair((gone, kept)).await? {
            return Ok(None);
        }
        let pictures = work.merge_entries((gone, kept), &entries).await?;
        work.commit().await?;
        Ok(Some(pictures))
    }
}
