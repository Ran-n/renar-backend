/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.549566
+ Revised: 	2026/12/25 17:08:54.559681
*/

//! Reviews: longer write-ups on a title, by a picked list of reviewers. Anyone signed in reads
//! them.

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use renar_api_shared::{
    Answer, ApiError, App, Call, Choice, Fields, Route, Text, Whole, empty, json, moment,
};
use renar_api_titles::NamedTitle;
use renar_model_titles::Kind;
use renar_platform_database::Work;
use renar_platform_database::social::{Reactable, Reactions, ReviewRow, ReviewText};
use serde::Serialize;

use crate::asking::{NOT_FOUND, only_number, path_number};
use crate::looks::{Look, look};
use crate::{reactions, reports};

const LONGEST_TEXT: usize = 10_000;
const LONGEST_NAME: usize = 300;
const NOT_A_REVIEWER: ApiError =
    ApiError::Refused(StatusCode::FORBIDDEN, "Not on the reviewer whitelist");
const WRITTEN: ApiError = ApiError::Refused(
    StatusCode::CONFLICT,
    "You already reviewed this title — edit your existing review instead",
);

/// A review in an answer.
#[derive(Serialize)]
struct ReviewOut {
    id: i32,
    title_id: i32,
    user_id: i32,
    #[serde(flatten)]
    look: Look,
    text: String,
    rating: i32,
    #[serde(serialize_with = "moment")]
    created_at: DateTime<Utc>,
    #[serde(serialize_with = "moment")]
    updated_at: DateTime<Utc>,
    mine: bool,
    #[serde(flatten)]
    reactions: Reactions,
    reported_by_me: bool,
}

async fn told(
    app: &App,
    work: &mut Work,
    (reader, rows): (i32, Vec<ReviewRow>),
) -> Result<Vec<ReviewOut>, ApiError> {
    let writers: Vec<i32> = rows.iter().map(|row| row.user_id).collect();
    let writers = work.writers(&writers).await?;
    let perks = app.site().perks;
    let out = |row: ReviewRow| ReviewOut {
        id: row.id,
        title_id: row.title_id,
        user_id: row.user_id,
        look: look(writers.get(&row.user_id), perks),
        mine: row.user_id == reader,
        reactions: row.reactions,
        reported_by_me: row.reported_by_me,
        rating: row.rating,
        created_at: row.created_at,
        updated_at: row.updated_at,
        text: row.text,
    };
    Ok(rows.into_iter().map(out).collect())
}

/// The answer with one review, read anew after a write: it may be gone again.
async fn one(app: &App, (reader, id): (i32, i32), status: StatusCode) -> Answer {
    let mut work = app.database.begin().await?;
    let row = work.review(reader, id).await?.ok_or(NOT_FOUND)?;
    let out = told(app, &mut work, (reader, vec![row])).await?;
    json(status, out.first().ok_or(NOT_FOUND)?)
}

/// Who wrote a review the reader may react to. One hidden by a block, or a suspended account's,
/// answers like a missing one.
pub async fn reachable(work: &mut Work, reader: i32, id: i64) -> Result<i32, ApiError> {
    let author = work.review_author(id).await?.ok_or(NOT_FOUND)?;
    if work.is_hidden(reader, author).await? {
        return Err(NOT_FOUND);
    }
    Ok(author)
}

/// The query that names a title.
fn named(query: &mut Fields) -> NamedTitle {
    let id = query.optional("title_id", &Whole::between(1, i32::MAX.into()));
    NamedTitle {
        id: id.and_then(|id| i32::try_from(id).ok()),
        kind: query.optional("media_type", &Choice::<Kind>::of(&Kind::STORED)),
        name: query.optional("title", &Text::any().long(1, LONGEST_NAME)),
    }
}

fn written(body: &mut Fields) -> ReviewText {
    let text = body.required("text", &Text::trimmed().long(1, LONGEST_TEXT));
    let rating = body.required("rating", &Whole::between(1, 100));
    ReviewText {
        text,
        rating: i32::try_from(rating).unwrap_or_default(),
    }
}

async fn list(call: Call) -> Answer {
    let (work, account) = call.app.signed_in(&call.asked).await?;
    drop(work);
    let mut query = call.query();
    let title = named(&mut query);
    query.finish()?;
    // Nobody has tracked or reviewed a title that isn't there.
    let Some(title) = title.find(&call.app).await? else {
        return json(StatusCode::OK, &Vec::<ReviewOut>::new());
    };
    let mut work = call.app.database.begin().await?;
    let rows = work.reviews_of(account.id, title.id).await?;
    let out = told(&call.app, &mut work, (account.id, rows)).await?;
    json(StatusCode::OK, &out)
}

async fn create(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let title = named(&mut query);
    let mut body = sent.fields();
    let review = written(&mut body);
    Fields::finish_all([query, body])?;
    if !work.may_review(account.id).await? {
        return Err(NOT_A_REVIEWER);
    }
    let title = title.hold(&mut work).await?;
    let id = work.add_review((account.id, title.id), &review).await?;
    let id = id.ok_or(WRITTEN)?;
    work.commit().await?;
    one(&call.app, (account.id, id), StatusCode::CREATED).await
}

async fn update(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (id, path) = path_number(&call, "review_id");
    let mut body = sent.fields();
    let review = written(&mut body);
    Fields::finish_all([path, body])?;
    if work.review_author(id).await? != Some(account.id) {
        return Err(NOT_FOUND);
    }
    // Editing is writing: one taken off the list may still delete, not rewrite.
    if !work.may_review(account.id).await? {
        return Err(NOT_A_REVIEWER);
    }
    work.edit_review(id, &review).await?;
    work.commit().await?;
    let id = i32::try_from(id).map_err(|_| NOT_FOUND)?;
    one(&call.app, (account.id, id), StatusCode::OK).await
}

async fn remove(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let id = only_number(&call, "review_id")?;
    if work.review_author(id).await? != Some(account.id) {
        return Err(NOT_FOUND);
    }
    work.delete_review(id).await?;
    work.commit().await?;
    Ok(empty())
}

/// The routes under `/media/reviews`.
pub fn routes() -> Vec<Route> {
    let all = "/media/reviews";
    let one = "/media/reviews/{review_id}";
    let report = "/media/reviews/{review_id}/report";
    let mut routes = vec![
        Route::new(Method::GET, all, list),
        Route::new(Method::POST, all, create),
        Route::new(Method::PATCH, one, update),
        Route::new(Method::DELETE, one, remove),
    ];
    let reacting = (
        "/media/reviews/{review_id}/like",
        "/media/reviews/{review_id}/dislike",
    );
    routes.extend(reactions::routes(Reactable::Review, reacting));
    routes.push(Route::new(Method::POST, report, reports::review));
    routes.push(Route::new(
        Method::DELETE,
        report,
        reports::take_back_review,
    ));
    routes
}
