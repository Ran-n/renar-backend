/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 18:13:07.258597
+ Revised: 	2026/12/29 18:33:56.362013
*/

//! Where entries are among the episodes of their series, and what comes next. The episodes stay in
//! the database: a list of sixty series has thousands of them, to name two of each.

use std::collections::HashMap;

use chrono::{NaiveDate, Utc};
use sqlx::FromRow;

use super::Entry;
use super::out::{Eyes, has_leaked, is_out, shows_leaks};
use crate::{Result, Work};

/// Where an entry is in its series. All of it is unknown for a film, a book and a series whose
/// episodes aren't known.
#[derive(Debug, Clone, Default, PartialEq, Eq, FromRow)]
pub struct Position {
    /// The name of the episode its owner saw last, if that one is known.
    pub current_name: Option<String>,
    /// How many episodes of its season were shown, and never fewer than there are up to it: it may
    /// have been seen before its day.
    pub current_total: Option<i64>,
    /// The season of the next one to see, never a special. Whoever is nowhere has the first one next;
    /// whoever is at an episode that isn't listed, or not any more, the first after it.
    pub next_season: Option<i32>,
    /// Its number there.
    pub next_episode: Option<i32>,
    /// Its name.
    pub next_name: Option<String>,
    /// The same total for its season: the next one may be still to come.
    pub next_total: Option<i64>,
    /// The day it airs, if that is known.
    pub next_air_date: Option<NaiveDate>,
    /// Whether it got out before that day, which hasn't come. Always no for whoever isn't to know.
    pub next_leaked: bool,
}

#[derive(FromRow)]
struct Row {
    entry: i32,
    #[sqlx(flatten)]
    position: Position,
}

/// How many episodes of a season of `title` are out by `$5` for `chooser`, or are up to a number of it.
/// None for a season without any.
macro_rules! season_total {
    ($season:literal, $number:literal) => {
        concat!(
            "(SELECT nullif(greatest(count(*) FILTER (WHERE ",
            is_out!("episodes", "$5", "chooser"),
            "),
                    count(*) FILTER (WHERE episode_number <= ",
            $number,
            ")), 0) FROM episodes WHERE title_id = title AND season = ",
            $season,
            ")"
        )
    };
}

/// Seasons begin at one, as specials are no episode to go on with, so nought stands for being nowhere.
const POSITIONS: &str = concat!(
    "SELECT entry, seen.name AS current_name, ",
    season_total!("at_season", "at_number"),
    " AS current_total, next.season AS next_season, next.episode_number AS next_episode,
        next.name AS next_name, ",
    season_total!("next.season", "next.episode_number"),
    " AS next_total, next.air_date AS next_air_date,
        next.season IS NOT NULL AND (next.air_date <= $7) IS NOT TRUE AND ",
    shows_leaks!("chooser"),
    " AND ",
    has_leaked!("next", "now()"),
    " AS next_leaked
    FROM unnest($1::int[], $2::int[], $3::int[], $4::int[], $6::int[])
        AS given (entry, title, at_season, at_number, chooser)
    LEFT JOIN episodes AS seen ON seen.title_id = title AND seen.season = at_season
        AND seen.episode_number = at_number
    LEFT JOIN LATERAL (SELECT title_id, season, episode_number, name, air_date FROM episodes
        WHERE title_id = title AND season > 0 AND (season, episode_number)
            > (CASE WHEN at_number IS NULL THEN 0 ELSE coalesce(at_season, 0) END,
                coalesce(at_number, 0))
        ORDER BY season, episode_number LIMIT 1) AS next ON true"
);

impl Work {
    /// The positions of these entries, by their number, by the day it is for whoever asks.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub(super) async fn positions(
        &mut self,
        (entries, eyes): (&[Entry], Eyes),
        today: NaiveDate,
    ) -> Result<HashMap<i32, Position>> {
        let ids: Vec<i32> = entries.iter().map(|entry| entry.id).collect();
        let titles: Vec<i32> = entries.iter().map(|entry| entry.title.id).collect();
        let seasons: Vec<Option<i32>> = entries.iter().map(|entry| entry.current_season).collect();
        let numbers: Vec<Option<i32>> = entries.iter().map(|entry| entry.current_episode).collect();
        let choosers: Vec<Option<i32>> = entries
            .iter()
            .map(|entry| eyes.chooser(entry.user_id))
            .collect();
        let list = sqlx::query_as(POSITIONS)
            .bind(ids)
            .bind(titles)
            .bind(seasons)
            .bind(numbers)
            .bind(Utc::now().date_naive())
            .bind(choosers)
            .bind(today);
        let rows: Vec<Row> = list.fetch_all(&mut *self.0).await?;
        Ok(rows
            .into_iter()
            .map(|row| (row.entry, row.position))
            .collect())
    }
}
