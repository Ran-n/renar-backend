/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.893069
+ Revised: 	2026/12/28 08:29:09.670690
*/

//! The pictures of the catalogues: where one is kept here, and how it is fetched.

use axum::http::StatusCode;
use renar_api_shared::{ApiError, App};
use renar_model_titles::{
    IMAGE_BASE, StoredPicture, artwork_path, is_catalogue_file, stored_picture,
};
use renar_outside_http::{Bytes, NoPicture};
use renar_outside_open_library::CoverSize;

/// The sizes a picture is given in: the film catalogue's names for them.
pub const SIZES: [&str; 9] = [
    "w92", "w154", "w185", "w300", "w342", "w500", "w780", "w1280", "original",
];
/// Covers come about 180 or up to 500 pixels wide. One is never given narrower than asked for.
const MEDIUM: [&str; 3] = ["w92", "w154", "w185"];
/// The refusal while the catalogue of a picture doesn't answer.
const UNAVAILABLE: ApiError =
    ApiError::Refused(StatusCode::BAD_GATEWAY, "The image catalog is unavailable");

/// A picture of a catalogue at one size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picture {
    /// A file of the film catalogue: its size and its path.
    Film(String, String),
    /// A cover of the book catalogue.
    Cover(i32, CoverSize),
    /// An address of `TheTVDB`.
    Series(String),
}

impl Picture {
    /// A file of the film catalogue. None when the size or the name isn't one.
    #[must_use]
    pub fn film(size: &str, path: &str) -> Option<Self> {
        let is_one = SIZES.contains(&size) && is_catalogue_file(path);
        is_one.then(|| Self::Film(size.to_owned(), path.to_owned()))
    }

    /// A cover. None when the size isn't one.
    #[must_use]
    pub fn cover(size: &str, number: i32) -> Option<Self> {
        let letter = if MEDIUM.contains(&size) {
            CoverSize::Medium
        } else {
            CoverSize::Large
        };
        SIZES.contains(&size).then_some(Self::Cover(number, letter))
    }

    /// What a title has as its poster or backdrop. None when it can't be shown.
    #[must_use]
    pub fn stored(size: &str, stored: &str) -> Option<Self> {
        match stored_picture(stored)? {
            StoredPicture::Catalogue(path) => Self::film(size, path),
            StoredPicture::Cover(number) => Self::cover(size, number),
            StoredPicture::Tvdb(address) => Some(Self::Series(address.to_owned())),
        }
    }

    /// Where it is kept: the catalogue and its name there.
    #[must_use]
    pub fn place(&self) -> (&'static str, String) {
        match self {
            Self::Film(size, path) => ("tmdb", format!("{size}{path}")),
            Self::Cover(number, size) => ("openlibrary", format!("{number}-{}", size.letter())),
            Self::Series(address) => ("tvdb", address.clone()),
        }
    }

    /// Fetches it.
    ///
    /// # Errors
    ///
    /// When there is none to be had.
    pub async fn fetch(&self, app: &App) -> Result<Bytes, NoPicture> {
        let catalogues = &app.catalogues;
        match self {
            Self::Film(size, path) => catalogues.tmdb.picture(size, path).await,
            Self::Cover(number, size) => catalogues.open_library.cover(*number, *size).await,
            Self::Series(address) => catalogues.tvdb.picture(address).await,
        }
    }
}

/// The bytes of a picture someone chose from the film catalogue's, named by its artwork id, and
/// the address it is noted under.
///
/// # Errors
///
/// When the id names no picture, or the catalogue doesn't give it.
pub async fn download_artwork(
    app: &App,
    (id, size): (&str, &str),
) -> Result<(Bytes, String), ApiError> {
    let missing = ApiError::Refused(StatusCode::NOT_FOUND, "Not found");
    let unusable = |reason| ApiError::Refused(StatusCode::UNPROCESSABLE_ENTITY, reason);
    if !SIZES.contains(&size) {
        return Err(missing);
    }
    let path = artwork_path(id).ok_or_else(|| unusable("Not a catalog picture"))?;
    let bytes = app.catalogues.tmdb.picture(size, &path).await;
    let bytes = bytes.map_err(|why| match why {
        NoPicture::TooLarge => unusable("That image is too large"),
        NoPicture::Missing | NoPicture::Refused => missing,
        NoPicture::NotReached => UNAVAILABLE,
    })?;
    Ok((bytes, noted_under(size, &path)))
}

fn noted_under(size: &str, path: &str) -> String {
    format!("{IMAGE_BASE}/{size}{path}")
}

/// The same for an import, which can wait and has to know why there is none.
///
/// # Errors
///
/// When there is none to be had.
pub async fn insist_on_artwork(
    app: &App,
    (id, size): (&str, &str),
) -> Result<(Bytes, String), NoPicture> {
    let path = artwork_path(id).ok_or(NoPicture::Missing)?;
    let bytes = app.catalogues.tmdb.picture_insisting(size, &path).await?;
    Ok((bytes, noted_under(size, &path)))
}
