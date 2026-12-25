/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:56.566088
+ Revised: 	2026/12/25 16:38:28.716821
*/

//! The pictures of the film catalogue that someone may choose from for a title or an episode.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, Choice, Fields, json};
use renar_api_titles::Trouble;
use renar_model_titles::{Kind, STILL_SIZE, artwork_id, artwork_url};
use serde::Serialize;

use crate::asking::{asker, number, screen, unusable};
use crate::read;

const MOST: usize = 40;
/// Pictures with English on them or no words at all.
const LANGUAGES: [(&str, &str); 1] = [("include_image_language", "en,null")];

/// A list of the catalogue's, and the sizes its pictures are shown and chosen in.
#[derive(Debug, Clone, Copy)]
struct Listing {
    name: &'static str,
    preview: &'static str,
    full: &'static str,
}

impl Default for Listing {
    fn default() -> Self {
        POSTERS
    }
}

const POSTERS: Listing = Listing {
    name: "posters",
    preview: "w185",
    full: "w500",
};
const BACKDROPS: Listing = Listing {
    name: "backdrops",
    preview: "w300",
    full: "w780",
};
const STILLS: Listing = Listing {
    name: "stills",
    preview: STILL_SIZE,
    full: "original",
};
const KINDS: [(&str, Listing); 2] = [("poster", POSTERS), ("backdrop", BACKDROPS)];

/// A picture to choose. The order of the fields is part of the contract.
#[derive(Debug, Serialize)]
struct ArtworkOut {
    artwork_id: String,
    preview_url: String,
    url: String,
}

/// The pictures of a list; one whose file has an odd name is left out.
async fn pictures(
    app: &App,
    (path, listing): (&str, Listing),
) -> Result<Vec<ArtworkOut>, ApiError> {
    let told = app.catalogues.tmdb.get(path, &LANGUAGES).await;
    let told = told.map_err(Trouble::from)?;
    let mut pictures = Vec::new();
    for entry in read::entries(&told, (listing.name, MOST))? {
        let file = read::text(entry, "file_path")?;
        pictures.extend(file.and_then(artwork_id).map(|id| ArtworkOut {
            preview_url: artwork_url(&id, listing.preview),
            url: artwork_url(&id, listing.full),
            artwork_id: id,
        }));
    }
    Ok(pictures)
}

/// `GET /catalog/{title_id}/artwork`
pub async fn artwork(call: Call) -> Answer {
    asker(&call).await?;
    let (mut path, mut query) = (call.path(), call.query());
    let id = number(&mut path, "title_id", 1);
    let listing = query.or("kind", &Choice::literal(&KINDS), POSTERS);
    Fields::finish_all([path, query])?;
    let (title, number) = screen(&call.app, (id, "A book has no artwork")).await?;
    let at = title.kind.at_tmdb().unwrap_or_default();
    let path = format!("/{at}/{number}/images");
    json(
        StatusCode::OK,
        &pictures(&call.app, (&path, listing)).await?,
    )
}

/// `GET /catalog/{title_id}/seasons/{season}/episodes/{episode}/stills`
pub async fn stills(call: Call) -> Answer {
    asker(&call).await?;
    let mut path = call.path();
    let id = number(&mut path, "title_id", 1);
    let season = number(&mut path, "season", 0);
    let episode = number(&mut path, "episode", 1);
    path.finish()?;
    let (title, number) = screen(&call.app, (id, "A book has no stills")).await?;
    if title.kind != Kind::Series {
        return Err(unusable("Only a series has stills"));
    }
    let path = format!("/tv/{number}/season/{season}/episode/{episode}/images");
    json(StatusCode::OK, &pictures(&call.app, (&path, STILLS)).await?)
}
