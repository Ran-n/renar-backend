/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.325042
+ Revised: 	2026/12/28 00:58:27.197050
*/

//! Writing down what the film catalogue says of a title.

use chrono::Utc;
use renar_model_titles::{Facts, ShowFacts};
use sqlx::{Acquire, AssertSqlSafe};

use super::Title;
use crate::{Failure, Result, Work};

const TVDB_INDEX: &[&str] = &["uq_title_tvdb"];

/// A kind of organisation behind a title.
#[derive(Clone, Copy)]
struct Organisations {
    table: &'static str,
    link: &'static str,
    column: &'static str,
}

const COMPANIES: Organisations = Organisations {
    table: "companies",
    link: "title_companies",
    column: "company_id",
};
const NETWORKS: Organisations = Organisations {
    table: "networks",
    link: "title_networks",
    column: "network_id",
};

impl Work {
    /// Keeps the facts of a film or a series, its name among them: whoever named it first, a file
    /// maybe, named it only until its catalogue answered. A series that ended, or goes on after all, changes
    /// the status of everyone who watches it, soon after ([`Work::settle_entries`]).
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn store_facts(&mut self, title: &Title, facts: &Facts) -> Result<()> {
        self.store_shared_facts(title.id, facts).await?;
        if let Some(number) = facts.tvdb_id.filter(|id| Some(*id) != title.tvdb_id) {
            self.store_tvdb_number(title.id, number).await?;
        }
        if !facts.genres.is_empty() {
            self.set_genres(title.id, &facts.genres).await?;
        }
        if !facts.countries.is_empty() {
            self.set_countries(title.id, &facts.countries).await?;
        }
        for (kind, list) in [(COMPANIES, &facts.companies), (NETWORKS, &facts.networks)] {
            if !list.is_empty() {
                self.set_organisations(title.id, (kind, list)).await?;
            }
        }
        match &facts.show {
            Some(show) => self.store_show_facts(title, show).await,
            None => self.store_release(title.id, facts).await,
        }
    }

    /// Gives a title the name its catalogue has for it. An empty one, the same, or a book's id,
    /// which stands for a name the catalogue lacks, writes nothing.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn name_title(&mut self, title: i32, name: &str) -> Result<()> {
        let store = "UPDATE titles SET title = $2, updated_at = $3 WHERE id = $1
            AND $2 NOT IN ('', title, coalesce(openlibrary_work_id, ''))";
        let store = sqlx::query(store).bind(title).bind(name);
        store.bind(Utc::now()).execute(&mut *self.0).await?;
        Ok(())
    }

    async fn store_shared_facts(&mut self, title: i32, facts: &Facts) -> Result<()> {
        let store = "UPDATE titles SET overview = $2, tagline = $3,
                original_title = coalesce($4, original_title), imdb_id = coalesce($5, imdb_id),
                wikidata_id = coalesce($6, wikidata_id), poster_url = coalesce($7, poster_url),
                backdrop_url = coalesce($8, backdrop_url),
                tmdb_vote_count = coalesce($9, tmdb_vote_count), year = coalesce($10, year),
                runtime_minutes = coalesce($11, runtime_minutes),
                original_language = coalesce($12, original_language), updated_at = $13,
                title = coalesce($14, title)
            WHERE id = $1";
        let store = sqlx::query(store)
            .bind(title)
            .bind(&facts.overview)
            .bind(&facts.tagline)
            .bind(&facts.original_title)
            .bind(&facts.imdb_id)
            .bind(&facts.wikidata_id)
            .bind(&facts.poster_url)
            .bind(&facts.backdrop_url)
            .bind(facts.votes)
            .bind(facts.year)
            .bind(facts.runtime)
            .bind(&facts.language)
            .bind(Utc::now())
            .bind(&facts.title);
        store.execute(&mut *self.0).await?;
        Ok(())
    }

    async fn store_release(&mut self, title: i32, facts: &Facts) -> Result<()> {
        let store = sqlx::query("UPDATE titles SET release_date = $2 WHERE id = $1");
        let store = store.bind(title).bind(facts.release_date);
        store.execute(&mut *self.0).await?;
        Ok(())
    }

    async fn store_show_facts(&mut self, title: &Title, show: &ShowFacts) -> Result<()> {
        let store = "UPDATE titles SET total_episodes = coalesce($2, total_episodes),
                total_seasons = coalesce($3, total_seasons), show_status = $4,
                next_episode_air_date = $5, next_episode_season = $6, next_episode_number = $7,
                next_episode_name = $8
            WHERE id = $1";
        let store = sqlx::query(store)
            .bind(title.id)
            .bind(show.total_episodes)
            .bind(show.total_seasons)
            .bind(&show.status)
            .bind(show.next.air_date)
            .bind(show.next.season)
            .bind(show.next.number)
            .bind(&show.next.name);
        store.execute(&mut *self.0).await?;
        if show.status == title.show_status {
            return Ok(());
        }
        self.settle_entries(title.id).await
    }

    /// The number at `TheTVDB` is one title's only. When another has it, this one goes without.
    async fn store_tvdb_number(&mut self, title: i32, number: i32) -> Result<()> {
        let mut point = self.0.begin().await?;
        let store = sqlx::query("UPDATE titles SET tvdb_id = $2 WHERE id = $1");
        let stored = store.bind(title).bind(number).execute(&mut *point).await;
        match stored.map_err(Failure::from) {
            Ok(_) => Ok(point.commit().await?),
            Err(failure) if failure.is_duplicate_of(TVDB_INDEX) => {
                tracing::info!("title {title} goes without TheTVDB's number {number}, another's");
                Ok(point.rollback().await?)
            }
            Err(failure) => Err(failure),
        }
    }

    async fn set_countries(&mut self, title: i32, codes: &[String]) -> Result<()> {
        let clear = sqlx::query("DELETE FROM title_countries WHERE title_id = $1").bind(title);
        clear.execute(&mut *self.0).await?;
        let add = "INSERT INTO title_countries (title_id, country_code)
            SELECT $1, unnest($2::text[]) ON CONFLICT DO NOTHING";
        let add = sqlx::query(add).bind(title).bind(codes);
        add.execute(&mut *self.0).await?;
        Ok(())
    }

    async fn set_organisations(
        &mut self,
        title: i32,
        (kind, list): (Organisations, &[(i32, String)]),
    ) -> Result<()> {
        let Organisations {
            table,
            link,
            column,
        } = kind;
        let (ids, names): (Vec<i32>, Vec<&str>) =
            list.iter().map(|(id, name)| (*id, name.as_str())).unzip();
        // By number, so two titles of the same ones wait for each other instead of blocking each other.
        // Those that are there as they are take no lock and no number.
        let see = format!(
            "WITH given AS (SELECT DISTINCT ON (key) key, name
                FROM unnest($1::int[], $2::text[]) AS given (key, name) ORDER BY key),
            known AS (SELECT key, id FROM given JOIN {table} AS kept ON tmdb_id = key
                WHERE kept.name = given.name),
            written AS (INSERT INTO {table} (tmdb_id, name)
                SELECT key, name FROM given WHERE key NOT IN (SELECT key FROM known) ORDER BY key
                ON CONFLICT (tmdb_id) DO UPDATE SET name = excluded.name RETURNING id)
            SELECT id FROM known UNION ALL SELECT id FROM written"
        );
        let see = sqlx::query_scalar(AssertSqlSafe(see)).bind(ids).bind(names);
        let rows: Vec<i32> = see.fetch_all(&mut *self.0).await?;
        let clear = format!("DELETE FROM {link} WHERE title_id = $1");
        let clear = sqlx::query(AssertSqlSafe(clear)).bind(title);
        clear.execute(&mut *self.0).await?;
        let add = format!(
            "INSERT INTO {link} (title_id, {column}) SELECT $1, unnest($2::int[])
            ON CONFLICT DO NOTHING"
        );
        let add = sqlx::query(AssertSqlSafe(add)).bind(title).bind(rows);
        add.execute(&mut *self.0).await?;
        Ok(())
    }
}
