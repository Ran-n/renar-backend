/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.100565
+ Revised: 	2026/12/27 05:44:20.300199
*/

//! The catalogues' pictures, given from this server: a title's poster and backdrop, the still of
//! an episode, a person's photo, the cover of an edition.
//!
//! Anyone may ask, since the app shows pictures without saying who is signed in. So only known
//! sizes are given, a picture is fetched once and kept, one that isn't there is remembered for an
//! hour, and an address may only cause so many new fetches in an hour. While there is no room for
//! more, new ones are passed on and not kept.

pub use memory::Fetches;

mod memory;
mod room;
mod sources;

use std::convert::Infallible;
use std::io;
use std::sync::Arc;

use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_LENGTH};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::Response;
use futures_util::stream;
use renar_api_shared::{Answer, ApiError, App, Call, Fields, Route, Text, file_answer, plain};
use renar_api_titles::Picture;
use renar_model_titles::{BACKDROP_SIZE, PERSON_SIZE, POSTER_SIZE, STILL_SIZE};
use renar_outside_http::{Bytes, NoPicture};
use tokio::fs::File;

use crate::asking::{NOT_FOUND, number};
use memory::Memory;
use sources::{Episode, Side};

/// The name of a chosen picture is that of its file, which never changes.
const FOR_GOOD: HeaderValue = HeaderValue::from_static("public, max-age=31536000, immutable");
/// What a title shows can change.
const FOR_AN_HOUR: HeaderValue = HeaderValue::from_static("public, max-age=3600");
const LONGEST_ARTWORK_ID: usize = 300;
/// What a caller who fetched too much is told to wait, in seconds.
const COME_BACK: i64 = 600;
/// How much of a picture that isn't kept is sent at a time.
const PIECE: usize = 64 * 1024;
const UNAVAILABLE: ApiError =
    ApiError::Refused(StatusCode::BAD_GATEWAY, "The image catalog is unavailable");

/// See the module.
pub fn routes() -> Vec<Route> {
    vec![
        Route::new(Method::GET, "/images/titles/{title_id}/poster", poster),
        Route::new(Method::GET, "/images/titles/{title_id}/backdrop", backdrop),
        Route::new(
            Method::GET,
            "/images/titles/{title_id}/seasons/{season}/episodes/{episode}/still",
            still,
        ),
        Route::new(Method::GET, "/images/people/{person_id}", person),
        Route::new(Method::GET, "/images/artwork/{artwork_id}", artwork),
        Route::new(Method::GET, "/images/covers/{cover_id}", cover),
        Route::new(Method::GET, "/images/editions/{edition_id}", edition),
    ]
}

/// The type of a picture by its name at the catalogue.
fn kind_of(key: &str) -> &'static str {
    let name = key.rsplit('/').next().unwrap_or_default();
    match name.rsplit_once('.') {
        Some((_, "png")) => "image/png",
        Some((_, "webp")) => "image/webp",
        _ => "image/jpeg",
    }
}

/// Counts a new fetch against the caller's address.
///
/// # Errors
///
/// When it had its share.
fn spend_a_fetch(call: &Call) -> Result<(), ApiError> {
    let address = call.app.client_ip(&call.asked);
    let is_exempt = call.app.site().exempt_ips.contains(&address);
    if is_exempt || call.app.memory::<Memory>().fetches.take(&address) {
        return Ok(());
    }
    tracing::warn!("{address} fetched as many new pictures as it may");
    Err(ApiError::Throttled("Too many new images", COME_BACK))
}

/// The answer with a picture that is kept.
async fn kept(app: &App, place: (&str, &str)) -> Result<Option<Response>, ApiError> {
    let hash = app.database.begin().await?.external_picture(place).await?;
    let Some(hash) = hash else {
        return Ok(None);
    };
    let given = async {
        let file = File::open(app.pictures.path(&hash)).await?;
        file_answer(file, kind_of(place.1)).await
    };
    match given.await {
        Ok(response) => Ok(Some(response)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            tracing::warn!("the file of the picture {place:?} is gone; it is fetched again");
            Ok(None)
        }
        Err(error) => Err(ApiError::Crash(format!("{place:?} can't be read: {error}"))),
    }
}

/// The answer with a picture that is in memory only, until its reader has it.
fn passed_on(memory: &Memory, (bytes, kind): (Bytes, &'static str)) -> Answer {
    // What takes long to read is counted: too many would fill the memory.
    let room = Arc::clone(&memory.in_hand).try_acquire_owned();
    let room = room.map_err(|_| UNAVAILABLE)?;
    let length = bytes.len();
    let pieces = stream::unfold((bytes, room), |(mut rest, room)| async move {
        let piece = rest.split_to(rest.len().min(PIECE));
        (!piece.is_empty()).then_some((Ok::<_, Infallible>(piece), (rest, room)))
    });
    let mut response = plain(StatusCode::OK, kind, Body::from_stream(pieces));
    let headers = response.headers_mut();
    headers.insert(CONTENT_LENGTH, HeaderValue::from(length));
    Ok(response)
}

/// Fetches a picture, keeps it while there is room, and gives it.
async fn fetch(call: &Call, (picture, place): (&Picture, (&str, &str))) -> Answer {
    let app = &call.app;
    let memory = app.memory::<Memory>();
    // Until it is kept: no more than so many are in memory.
    let _turn = memory.turns.acquire().await;
    let fetched = picture.fetch(app).await;
    let bytes = fetched.map_err(|why| match why {
        NoPicture::Missing | NoPicture::TooLarge => {
            tracing::info!("there is no picture {place:?}: nobody is asked for an hour");
            memory.missing.put(place.1.to_owned(), ());
            NOT_FOUND
        }
        NoPicture::Refused => NOT_FOUND,
        NoPicture::NotReached => UNAVAILABLE,
    })?;
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if !room::is_there(call, size).await? {
        return passed_on(&memory, (bytes, kind_of(place.1)));
    }
    let mut work = app.database.begin().await?;
    let row = app.keep_picture(&mut work, (bytes.to_vec(), None)).await?;
    work.set_external_picture(place, row).await?;
    work.commit().await?;
    room::take(app, size);
    let vanished = || ApiError::Crash(format!("{place:?} was kept and isn't there"));
    kept(app, place).await?.ok_or_else(vanished)
}

async fn give(call: &Call, (picture, keep): (Picture, HeaderValue)) -> Answer {
    let (source, key) = picture.place();
    let place = (source, key.as_str());
    let app = &call.app;
    let mut response = if let Some(response) = kept(app, place).await? {
        response
    } else {
        if app.memory::<Memory>().missing.get(key.as_str()).is_some() {
            return Err(NOT_FOUND);
        }
        spend_a_fetch(call)?;
        fetch(call, (&picture, place)).await?
    };
    response.headers_mut().insert(CACHE_CONTROL, keep);
    Ok(response)
}

fn size(query: &mut Fields, usual: &str) -> String {
    query.or("size", &Text::any(), usual.to_owned())
}

/// The number in the path and the size.
fn numbered(call: &Call, (name, usual): (&'static str, &str)) -> Result<(i32, String), ApiError> {
    let (mut path, mut query) = (call.path(), call.query());
    let asked = (number(&mut path, name, 1), size(&mut query, usual));
    Fields::finish_all([path, query])?;
    Ok(asked)
}

async fn poster(call: Call) -> Answer {
    let (id, size) = numbered(&call, ("title_id", POSTER_SIZE))?;
    let picture = sources::of_title(&call.app, (id, Side::Poster), &size).await?;
    give(&call, (picture, FOR_AN_HOUR)).await
}

async fn backdrop(call: Call) -> Answer {
    let (id, size) = numbered(&call, ("title_id", BACKDROP_SIZE))?;
    let picture = sources::of_title(&call.app, (id, Side::Backdrop), &size).await?;
    give(&call, (picture, FOR_AN_HOUR)).await
}

async fn still(call: Call) -> Answer {
    let (mut path, mut query) = (call.path(), call.query());
    let episode = Episode {
        title: number(&mut path, "title_id", 1),
        season: number(&mut path, "season", 0),
        number: number(&mut path, "episode", 1),
    };
    let size = size(&mut query, STILL_SIZE);
    Fields::finish_all([path, query])?;
    let spend = || spend_a_fetch(&call);
    let picture = sources::of_episode(&call.app, (episode, &size), spend).await?;
    give(&call, (picture, FOR_AN_HOUR)).await
}

async fn person(call: Call) -> Answer {
    let (id, size) = numbered(&call, ("person_id", PERSON_SIZE))?;
    let photo = call.app.database.begin().await?.photo(id).await?;
    let photo = photo.filter(|photo| !photo.is_empty()).ok_or(NOT_FOUND)?;
    let picture = Picture::film(&size, &photo).ok_or(NOT_FOUND)?;
    give(&call, (picture, FOR_AN_HOUR)).await
}

async fn artwork(call: Call) -> Answer {
    let (mut path, mut query) = (call.path(), call.query());
    let id = path.required("artwork_id", &Text::any().at_most(LONGEST_ARTWORK_ID));
    let size = size(&mut query, POSTER_SIZE);
    Fields::finish_all([path, query])?;
    let file = renar_model_titles::artwork_path(&id).ok_or(NOT_FOUND)?;
    let picture = Picture::film(&size, &file).ok_or(NOT_FOUND)?;
    give(&call, (picture, FOR_GOOD)).await
}

async fn cover(call: Call) -> Answer {
    let (id, size) = numbered(&call, ("cover_id", POSTER_SIZE))?;
    let picture = Picture::cover(&size, id).ok_or(NOT_FOUND)?;
    give(&call, (picture, FOR_AN_HOUR)).await
}

async fn edition(call: Call) -> Answer {
    let (id, size) = numbered(&call, ("edition_id", POSTER_SIZE))?;
    let edition = call.app.database.begin().await?.edition(id).await?;
    let cover = edition.and_then(|edition| edition.cover_id);
    let picture = Picture::cover(&size, cover.ok_or(NOT_FOUND)?).ok_or(NOT_FOUND)?;
    give(&call, (picture, FOR_AN_HOUR)).await
}

#[cfg(test)]
mod tests {
    use super::kind_of;

    #[test]
    fn a_picture_is_what_its_name_says() {
        let kinds = [
            "w500/a.png",
            "w500/a.webp",
            "w500/a.jpeg",
            "9101-L",
            "https://a.b/c",
        ];
        assert_eq!(
            kinds.map(kind_of),
            [
                "image/png",
                "image/webp",
                "image/jpeg",
                "image/jpeg",
                "image/jpeg"
            ]
        );
    }
}
