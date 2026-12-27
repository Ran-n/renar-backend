/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.618213
+ Revised: 	2026/12/27 18:04:53.046108
*/

//! Joining two titles that turn out to be one.

use chrono::Utc;
use sqlx::{AssertSqlSafe, FromRow};

use crate::{Result, Work};

/// Tables whose rows move to the title that stays, unless it has one with the same key: then that
/// one counts, since it goes with the title that is known for sure.
const MOVED: [(&str, &[&str]); 6] = [
    ("episodes", &["season", "episode_number"]),
    ("tmdb_cache", &["kind", "season", "language"]),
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

#[derive(FromRow)]
struct Twice {
    entry: i32,
}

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
    /// # Errors
    ///
    /// When the database fails.
    pub async fn merge_titles(&mut self, gone: i32, kept: i32) -> Result<Vec<i32>> {
        if gone == kept {
            return Ok(Vec::new());
        }
        let pair = (gone, kept);
        let pictures = self.merge_entries(pair).await?;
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

    /// The entries of whoever has both titles go, and the others move.
    async fn merge_entries(&mut self, (gone, kept): (i32, i32)) -> Result<Vec<i32>> {
        let twice = "SELECT gone.id AS entry FROM media_items AS gone
            JOIN media_items AS kept ON kept.user_id = gone.user_id AND kept.title_id = $2
            WHERE gone.title_id = $1";
        let twice = sqlx::query_as(twice).bind(gone).bind(kept);
        let twice: Vec<Twice> = twice.fetch_all(&mut *self.0).await?;
        let twice: Vec<i32> = twice.into_iter().map(|row| row.entry).collect();
        if !twice.is_empty() {
            let count = twice.len();
            tracing::warn!("{count} people have both title {gone} and title {kept}: one goes");
        }
        let pictures = self.delete_entries(&twice).await?;
        let moved = "UPDATE media_items SET title_id = $2, updated_at = $3 WHERE title_id = $1";
        let moved = sqlx::query(moved).bind(gone).bind(kept).bind(Utc::now());
        moved.execute(&mut *self.0).await?;
        Ok(pictures)
    }

    async fn merge_rows(&mut self, pair: (i32, i32)) -> Result<()> {
        let runtimes = "UPDATE episodes AS kept SET runtime_minutes = gone.runtime_minutes
            FROM episodes AS gone WHERE kept.title_id = $2 AND gone.title_id = $1
                AND kept.season = gone.season AND kept.episode_number = gone.episode_number
                AND kept.runtime_minutes IS NULL AND gone.runtime_minutes IS NOT NULL";
        self.between(pair, runtimes.to_owned()).await?;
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
        let unsettled = "INSERT INTO unsettled_titles (title_id, after_entry)
            SELECT $2, 0 FROM unsettled_titles WHERE title_id = $1
            ON CONFLICT (title_id) DO UPDATE SET after_entry = 0";
        self.between(pair, unsettled.to_owned()).await?;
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
