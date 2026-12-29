/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.569120
+ Revised: 	2026/12/29 18:33:53.869148
*/

//! The episodes of a season.

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, Call, Fields, json, some_moment};
use renar_api_titles::{Fetch, Wanted, answer};
use renar_model_titles::{Kind, still_url};
use serde::Serialize;

use crate::asking::{asker, language, number, screen, unusable};
use crate::credits::{CastOut, People};
use crate::read::{self, Entry, Malformed, Read};

const MOST_GUESTS: usize = 12;

/// An episode. The order of the fields is part of the contract.
#[derive(Debug, Serialize)]
struct EpisodeOut {
    season: i32,
    episode: i64,
    name: String,
    air_date: Option<String>,
    /// When it got out, while it is still to air. Only for accounts that show leaks.
    #[serde(serialize_with = "some_moment")]
    leaked_at: Option<DateTime<Utc>>,
    runtime: Option<i64>,
    overview: String,
    still_url: Option<String>,
    vote_average: Option<i64>,
    vote_count: i64,
    guest_stars: Vec<CastOut>,
}

fn guests(entry: &Entry) -> Read<Vec<&Entry>> {
    read::entries(entry, ("guest_stars", MOST_GUESTS))
}

fn grade(entry: &Entry) -> Read<Option<i64>> {
    let Some(average) = read::filled(entry, "vote_average") else {
        return Ok(None);
    };
    let average = average.as_f64();
    average
        .map(read::grade)
        .ok_or_else(|| Malformed::at("vote_average"))
}

/// What isn't told by the catalogue: the people, and the episodes that got out early.
struct Ours {
    people: People,
    leaked: Vec<(i32, DateTime<Utc>)>,
}

impl Ours {
    fn leaked_at(&self, number: i64) -> Option<DateTime<Utc>> {
        let mut leaked = self.leaked.iter();
        let found = leaked.find(|(leaked, _)| i64::from(*leaked) == number);
        found.map(|(_, at)| *at)
    }
}

fn episode(entry: &Entry, (title, season): (i32, i32), ours: &Ours) -> Read<EpisodeOut> {
    let number = read::whole(entry, "episode_number")?;
    let number = number.ok_or_else(|| Malformed::at("episode_number"))?;
    let name = read::text(entry, "name")?;
    let still = read::text(entry, "still_path")?;
    Ok(EpisodeOut {
        season,
        episode: number,
        name: name.map_or_else(|| format!("Episode {number}"), str::to_owned),
        air_date: read::verbatim(entry, "air_date")?,
        leaked_at: ours.leaked_at(number),
        runtime: read::whole(entry, "runtime")?,
        overview: read::text(entry, "overview")?
            .unwrap_or_default()
            .to_owned(),
        still_url: still.map(|_| still_url(title, (season, number))),
        vote_average: grade(entry)?,
        vote_count: read::whole(entry, "vote_count")?.unwrap_or(0),
        guest_stars: ours.people.cast(&guests(entry)?)?,
    })
}

/// `GET /catalog/{title_id}/seasons/{season}`
pub async fn season(call: Call) -> Answer {
    let account = asker(&call).await?;
    let (mut path, mut query) = (call.path(), call.query());
    let id = number(&mut path, "title_id", 1);
    let season = number(&mut path, "season", 0);
    let language = language(&mut query);
    Fields::finish_all([path, query])?;
    let app = &call.app;
    let (title, number) = screen(app, (id, "A book has no seasons")).await?;
    if title.kind != Kind::Series {
        return Err(unusable("Only a series has seasons"));
    }
    let fetch = Fetch {
        language: &language,
        ..Fetch::english(Wanted::Season(season))
    };
    let told = answer(app, (title.kind, number), &fetch).await?;
    let entries = read::entries(&told, ("episodes", usize::MAX))?;
    let guests: Read<Vec<Vec<&Entry>>> = entries.iter().map(|entry| guests(entry)).collect();
    let mut work = app.database.begin().await?;
    let people = People::see(&mut work, guests?.into_iter().flatten()).await?;
    let today = call.asked.own_day(Utc::now());
    let leaked = work.leaks_of_season((title.id, season), (account.id, today));
    let leaked = leaked.await?;
    let ours = Ours { people, leaked };
    let read = |entry: &&Entry| episode(entry, (title.id, season), &ours);
    let episodes: Read<Vec<EpisodeOut>> = entries.iter().map(read).collect();
    let episodes = episodes?;
    work.commit().await?;
    json(StatusCode::OK, &episodes)
}
