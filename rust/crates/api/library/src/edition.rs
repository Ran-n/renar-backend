/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.885752
+ Revised: 	2026/12/25 18:28:59.558650
*/

//! The edition of a book that someone has.

use axum::http::StatusCode;
use renar_api_shared::{ApiError, App};
pub use renar_api_titles::Chosen;
use renar_api_titles::Trouble;
use renar_model_titles::Edition;
use renar_outside_open_library::OpenLibraryError;
use renar_platform_database::Title;

use crate::owned::NOT_FOUND;

const NO_BOOK: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "No book with that ISBN");
pub const OTHER_BOOK: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "That edition belongs to another book",
);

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

/// The edition a request names by its number here or by an ISBN, which must be one of the work
/// of its book. None when it names neither.
///
/// # Errors
///
/// When there is no such edition, or it is of another book.
pub async fn named_edition(
    app: &App,
    (id, isbn): (Option<i32>, Option<&str>),
    work_id: Option<&String>,
) -> Result<Option<Chosen>, ApiError> {
    if id.is_none() && isbn.is_none() {
        return Ok(None);
    }
    let edition = read(app, (id, isbn)).await?;
    if work_id.is_none() || edition.work_id.as_ref() != work_id {
        return Err(OTHER_BOOK);
    }
    let source = if isbn.is_some() { "isbn" } else { "picked" };
    Ok(Some((Some(edition), source)))
}

/// The edition a reader of a language most likely has. None for what isn't a book of the
/// catalogue, and while that doesn't answer.
pub async fn usual_edition(app: &App, title: &Title, language: &str) -> Option<Chosen> {
    let work_id = title.work_id.as_deref()?;
    renar_api_titles::usual_edition(app, work_id, language).await
}
