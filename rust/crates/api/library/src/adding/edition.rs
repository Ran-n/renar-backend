/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.885752
+ Revised: 	2026/12/25 16:38:30.928266
*/

//! The edition of a book that someone has.

use axum::http::StatusCode;
use renar_api_shared::{ApiError, App};
use renar_api_titles::Trouble;
use renar_model_titles::{Edition, guessed_edition};
use renar_outside_open_library::OpenLibraryError;
use renar_platform_database::Title;

use super::wanted::Wanted;
use crate::owned::NOT_FOUND;

const NO_BOOK: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "No book with that ISBN");
const OTHER_BOOK: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "That edition belongs to another book",
);

/// An edition and how it was chosen. None of them when a guess found none, which is kept too, so
/// nobody guesses again.
pub type Chosen = (Option<Edition>, &'static str);

/// The edition with a number here, or an ISBN, as the book catalogue has it now.
async fn read(app: &App, (id, isbn): (Option<i32>, Option<&str>)) -> Result<Edition, ApiError> {
    let library = &app.catalogues.open_library;
    let (read, missing) = if let Some(isbn) = isbn {
        (library.edition_by_isbn(isbn).await, NO_BOOK)
    } else {
        let stored = match id {
            Some(id) => app.database.begin().await?.edition(id).await?,
            None => None,
        };
        let stored = stored.ok_or(NOT_FOUND)?;
        (library.edition(&stored.edition_id).await, NOT_FOUND)
    };
    read.map_err(|error| match error {
        OpenLibraryError::NotFound => missing,
        OpenLibraryError::Unavailable => Trouble::from(error).into(),
    })
}

/// The edition a request names, which must be one of the book it adds. None when it names none.
///
/// # Errors
///
/// When there is no such edition, or it is of another book.
pub async fn named_edition(
    app: &App,
    wanted: &Wanted,
    named: Option<&Title>,
) -> Result<Option<Chosen>, ApiError> {
    let isbn = wanted.isbn.as_deref();
    if wanted.edition_id.is_none() && isbn.is_none() {
        return Ok(None);
    }
    let edition = read(app, (wanted.edition_id, isbn)).await?;
    let work_id = named.and_then(|title| title.work_id.as_ref());
    if work_id.is_none() || edition.work_id.as_ref() != work_id {
        return Err(OTHER_BOOK);
    }
    let source = if isbn.is_some() { "isbn" } else { "picked" };
    Ok(Some((Some(edition), source)))
}

/// The edition a reader of a language most likely has. None for what isn't a book of the
/// catalogue, and while that doesn't answer: the daily task guesses then.
///
/// # Errors
///
/// Never for the catalogue's sake.
pub async fn usual_edition(
    app: &App,
    title: &Title,
    language: &str,
) -> Result<Option<Chosen>, ApiError> {
    let Some(work_id) = &title.work_id else {
        return Ok(None);
    };
    match app.catalogues.open_library.editions(work_id).await {
        Ok(editions) => {
            let guess = guessed_edition(&editions, Some(language));
            Ok(Some((guess.cloned(), "guess")))
        }
        Err(OpenLibraryError::NotFound) => Ok(Some((None, "guess"))),
        Err(OpenLibraryError::Unavailable) => {
            tracing::warn!("no edition of work {work_id} is guessed until Open Library answers");
            Ok(None)
        }
    }
}
