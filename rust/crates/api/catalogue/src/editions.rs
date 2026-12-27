/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:56.942488
+ Revised: 	2026/12/27 18:12:52.832668
*/

//! The editions of books, and the book an ISBN names.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, Fields, Text, Whole, json};
use renar_api_titles::{EditionOut, Trouble};
use renar_model_titles::{Book, Edition, Kind, in_order, normal_isbn};
use renar_outside_open_library::{MOST_EDITIONS, OpenLibraryError};
use renar_platform_database::Title;
use serde::Serialize;

use crate::asking::{NOT_FOUND, asker, language, number, title, unusable};
use crate::details::{DetailsOut, page_of_book};
use crate::entry::{Listed, see};

const PAGE: usize = 50;
const LONGEST_ISBN: usize = 20;
const NO_BOOK: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "No book with that ISBN");

/// `GET /catalog/{title_id}/editions`: a page of them. Each is stored, so it has a number here.
pub async fn editions(call: Call) -> Answer {
    asker(&call).await?;
    let (mut path, mut query) = (call.path(), call.query());
    let id = number(&mut path, "title_id", 1);
    let language = language(&mut query);
    let offset = query.or("offset", &Whole::between(0, MOST_EDITIONS), 0);
    Fields::finish_all([path, query])?;
    let app = &call.app;
    let title = title(app, id).await?;
    if title.kind != Kind::Book {
        return Err(unusable("Only a book has editions"));
    }
    let work_id = title.work_id.as_deref().ok_or(NOT_FOUND)?;
    let editions = app.catalogues.open_library.editions(work_id).await;
    let editions = editions.map_err(Trouble::from)?;
    let page: Vec<Edition> = in_order(editions.to_vec(), &language)
        .into_iter()
        .skip(usize::try_from(offset).unwrap_or(usize::MAX))
        .take(PAGE)
        .collect();
    let mut work = app.database.begin().await?;
    let stored = work.store_editions(title.id, &page).await?;
    work.commit().await?;
    let page: Vec<EditionOut> = stored.into_iter().map(EditionOut::from).collect();
    json(StatusCode::OK, &page)
}

/// The book of an ISBN and the edition it names. The order of the fields is part of the contract.
#[derive(Debug, Serialize)]
struct IsbnOut {
    title: DetailsOut,
    edition: EditionOut,
}

/// The edition with an ISBN and the book it is of. None when there is no such edition, or nobody
/// says of which book it is.
async fn look_up(
    app: &App,
    (isbn, language): (&str, &str),
) -> Result<Option<(Edition, Book)>, OpenLibraryError> {
    let edition = app.catalogues.open_library.edition_by_isbn(isbn).await?;
    let Some(work_id) = edition.work_id.clone() else {
        return Ok(None);
    };
    let book = app.catalogues.open_library.work(&work_id, language).await?;
    Ok(Some((edition, book)))
}

/// Stores the book and the edition.
async fn keep(
    app: &App,
    (edition, book): (&Edition, &Book),
) -> Result<(Title, EditionOut), ApiError> {
    let listed = Listed::from(book.clone());
    let mut work = app.database.begin().await?;
    let seen = see(&mut work, (Kind::Book, std::slice::from_ref(&listed))).await?;
    let title = match seen.get(&listed.key) {
        // Held, for the edition that will point at it.
        Some(id) => work.lock_title(*id).await?,
        None => None,
    };
    let title = title.ok_or(NOT_FOUND)?;
    let edition = work.store_edition(title.id, edition).await?;
    work.commit().await?;
    Ok((title, edition.into()))
}

/// `GET /catalog/isbn/{isbn}`
pub async fn isbn(call: Call) -> Answer {
    let account = asker(&call).await?;
    let (mut path, mut query) = (call.path(), call.query());
    let typed = path.required("isbn", &Text::any().at_most(LONGEST_ISBN));
    let language = language(&mut query);
    Fields::finish_all([path, query])?;
    let app = &call.app;
    let isbn = normal_isbn(&typed).ok_or_else(|| unusable("Not a valid ISBN"))?;
    let found = match look_up(app, (&isbn, &language)).await {
        Ok(found) => found.ok_or(NO_BOOK)?,
        Err(OpenLibraryError::NotFound) => return Err(NO_BOOK),
        Err(error) => return Err(Trouble::from(error).into()),
    };
    let (edition, book) = found;
    let (title, edition) = keep(app, (&edition, &book)).await?;
    let title = page_of_book(app, &account, (&title, book)).await?;
    json(StatusCode::OK, &IsbnOut { title, edition })
}
