/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.605779
+ Revised: 	2026/12/25 17:09:57.605779
*/

//! What everyone together thinks of a title or an episode. The sums are kept by triggers of the
//! database, so nothing is added up when someone asks.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, Call, Choice, Fields, List, Text, Whole, json};
use renar_api_titles::NamedTitle;
use renar_model_titles::Kind;
use renar_platform_database::library::Grades;
use renar_platform_database::{Title, Work};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::owned::{NOT_FOUND, number};

const LARGEST_ID: i64 = i32::MAX as i64;
const MOST_AT_ONCE: usize = 100;

/// The average of the grades and how many there are.
#[derive(Serialize)]
struct Average {
    average: Option<i64>,
    count: i32,
}

/// The mean, a half going to the even number as in Python.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "sums of grades are far below the limits"
)]
pub fn mean(sum: i64, count: i64) -> i64 {
    (sum as f64 / count as f64).round_ties_even() as i64
}

impl From<Option<Grades>> for Average {
    fn from(grades: Option<Grades>) -> Self {
        let grades = grades.filter(|grades| grades.count != 0);
        Self {
            average: grades.map(|grades| mean(grades.sum, grades.count.into())),
            count: grades.map_or(0, |grades| grades.count),
        }
    }
}

fn title_number(fields: &mut Fields) -> i32 {
    number(fields.required("title_id", &Whole::between(1, LARGEST_ID)))
}

/// The series a title number names.
async fn series(work: &mut Work, id: i32) -> Result<Title, ApiError> {
    let title = work.resolve_title(id).await?.ok_or(NOT_FOUND)?;
    if title.kind != Kind::Series {
        return Err(ApiError::Refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "That title is of another media type",
        ));
    }
    Ok(title)
}

fn named(query: &mut Fields) -> NamedTitle {
    let id = query.optional("title_id", &Whole::between(1, LARGEST_ID));
    let kind = query.optional("media_type", &Choice::of(&Kind::STORED));
    let name = query.optional("title", &Text::any().long(1, 300));
    NamedTitle {
        id: id.map(number),
        kind,
        name,
    }
}

/// `GET /media/ratings`
pub async fn of_title(call: Call) -> Answer {
    let (mut work, _) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let named = named(&mut query);
    query.finish()?;
    drop(work);
    let title = named.find(&call.app).await?;
    let grades = match title {
        Some(title) => {
            work = call.app.database.begin().await?;
            work.title_grades(&[title.id]).await?.pop()
        }
        None => None,
    };
    json(StatusCode::OK, &Average::from(grades))
}

/// `POST /media/ratings/batch`
pub async fn of_titles(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, _) = call.app.signed_in(&call.asked).await?;
    let mut fields = sent.fields();
    let ids = List::counted(Whole::between(1, LARGEST_ID), (1, MOST_AT_ONCE));
    let ids = fields.required("title_ids", &ids);
    fields.finish()?;
    let ids: Vec<i32> = ids.into_iter().map(number).collect();
    let mut out = Map::new();
    let survivors = work.surviving_titles(&ids).await?;
    let now: Vec<i32> = survivors.iter().map(|(_, now)| *now).collect();
    let grades = work.title_grades(&now).await?;
    for (asked, now) in survivors {
        let found = grades.iter().find(|grades| grades.title_id == now);
        if let Some(found) = found.filter(|found| found.count > 0) {
            let average = Average::from(Some(*found));
            let value = serde_json::to_value(average);
            let value = value.map_err(|error| ApiError::Crash(error.to_string()))?;
            out.insert(asked.to_string(), value);
        }
    }
    json(StatusCode::OK, &Value::Object(out))
}

/// `GET /media/episode-ratings`
pub async fn of_episode(call: Call) -> Answer {
    let (mut work, _) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let id = title_number(&mut query);
    let part = Whole::between(0, LARGEST_ID);
    let season = number(query.required("season", &part));
    let episode = number(query.required("episode", &part));
    query.finish()?;
    let title = series(&mut work, id).await?;
    let grades = work.episode_grades(title.id).await?;
    let found = grades
        .into_iter()
        .find(|one| (one.season, one.episode) == (season, episode));
    json(StatusCode::OK, &Average::from(found.map(|one| one.grades)))
}

/// `GET /media/episode-ratings/show`
pub async fn of_series(call: Call) -> Answer {
    #[derive(Serialize)]
    struct Graded {
        season: i32,
        episode: i32,
        average: Option<i64>,
        count: i32,
    }
    let (mut work, _) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let id = title_number(&mut query);
    query.finish()?;
    let title = series(&mut work, id).await?;
    let grades = work.episode_grades(title.id).await?;
    let out: Vec<Graded> = grades
        .into_iter()
        .filter(|one| one.grades.count > 0)
        .map(|one| {
            let average = Average::from(Some(one.grades));
            Graded {
                season: one.season,
                episode: one.episode,
                average: average.average,
                count: average.count,
            }
        })
        .collect();
    json(StatusCode::OK, &out)
}
