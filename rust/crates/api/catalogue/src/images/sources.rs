/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.260672
+ Revised: 	2026/12/25 16:38:30.111631
*/

//! Which picture a title or an episode has.

use renar_api_shared::{ApiError, App};
use renar_api_titles::{Fetch, Picture, SIZES, Wanted, answer, is_kept};
use renar_model_titles::Kind;
use renar_model_titles::fields::objects;

use crate::asking::{NOT_FOUND, title};
use crate::read::Entry;

/// Which of a title's two pictures.
#[derive(Clone, Copy)]
pub enum Side {
    /// The poster, or a book's cover.
    Poster,
    /// The backdrop.
    Backdrop,
}

/// An episode of a title.
#[derive(Clone, Copy)]
pub struct Episode {
    /// The title's number.
    pub title: i32,
    /// The season.
    pub season: i32,
    /// The episode's number there.
    pub number: i32,
}

/// A title's poster or backdrop.
pub async fn of_title(
    app: &App,
    (id, which): (i32, Side),
    size: &str,
) -> Result<Picture, ApiError> {
    let title = title(app, id).await?;
    let stored = match which {
        Side::Poster => title.poster_url,
        Side::Backdrop => title.backdrop_url,
    };
    let picture = stored.and_then(|stored| Picture::stored(size, &stored));
    picture.ok_or(NOT_FOUND)
}

/// The still of an episode. Its season names it: `spend` is asked before the catalogue is, and not
/// when a stored copy will do.
pub async fn of_episode(
    app: &App,
    (episode, size): (Episode, &str),
    spend: impl Fn() -> Result<(), ApiError>,
) -> Result<Picture, ApiError> {
    if !SIZES.contains(&size) {
        return Err(NOT_FOUND);
    }
    let title = title(app, episode.title).await?;
    let number = title.tmdb_id.filter(|_| title.kind == Kind::Series);
    let series = (title.kind, number.ok_or(NOT_FOUND)?);
    let fetch = Fetch::english(Wanted::Season(episode.season));
    if !is_kept(app, series, &fetch).await? {
        spend()?;
    }
    let told = answer(app, series, &fetch).await?;
    let wanted = i64::from(episode.number);
    let is_it = |one: &&Entry| {
        one.get("episode_number")
            .and_then(serde_json::Value::as_i64)
            == Some(wanted)
    };
    let still = objects(told.get("episodes")).find(is_it);
    let still = still.and_then(|one| one.get("still_path")?.as_str());
    Picture::film(size, still.ok_or(NOT_FOUND)?).ok_or(NOT_FOUND)
}
