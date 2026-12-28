/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.339755
+ Revised: 	2026/12/28 04:21:21.813669
*/

//! The title that stands for a book.

use renar_api_shared::App;
use renar_model_titles::{Book, Kind, cover_url};
use renar_outside_open_library::OpenLibraryError;
use renar_platform_database::{Failure, Identity, Title, TitleSpec, Work};

use crate::Trouble;

/// The title a book's record makes.
#[must_use]
pub fn spec_of_book(book: &Book) -> TitleSpec {
    TitleSpec {
        kind: Kind::Book,
        work_id: Some(book.work_id.clone()),
        title: book.title.clone(),
        year: book.year,
        poster_url: book.cover_id.map(cover_url),
        page_count: book.page_count,
        genres: book.genres.clone(),
        authors: book.authors.clone(),
        ..TitleSpec::default()
    }
}

/// The title of a book's record, made when nobody has it yet and given what it lacks.
pub(crate) async fn title_of_book(work: &mut Work, book: &Book) -> Result<Title, Failure> {
    let spec = spec_of_book(book);
    let title = work.find_or_create_title(&spec).await?;
    work.fill_book(title.id, book, spec.poster_url.as_deref())
        .await?;
    Ok(title)
}

/// Whether a stored book has more than a name, so nobody needs to be asked about it.
async fn is_known(app: &App, spec: &TitleSpec) -> Result<bool, Failure> {
    let Some(work_id) = &spec.work_id else {
        return Ok(true);
    };
    let mut work = app.database.begin().await?;
    let found = work.find_title(Kind::Book, Identity::Work(work_id)).await?;
    let Some(found) = found else {
        return Ok(false);
    };
    Ok(
        found.page_count.is_some_and(|pages| pages > 0)
            || !work.authors(found.id).await?.is_empty(),
    )
}

/// What the book catalogue says of the book that a request names, to be stored with
/// [`book_title`]. None when it needn't be asked, or can't be: the book then goes by its name
/// until it answers.
///
/// # Errors
///
/// When it has no such work: nothing would tell the book apart.
pub async fn read_book(app: &App, spec: &TitleSpec) -> Result<Option<Book>, Trouble> {
    match ask_book(app, spec).await {
        Err(Trouble::Books(OpenLibraryError::Unavailable)) => Ok(None),
        told => told,
    }
}

/// The same for a caller with many books, who has to know when the catalogue gives no answer.
///
/// # Errors
///
/// Then too.
pub async fn ask_book(app: &App, spec: &TitleSpec) -> Result<Option<Book>, Trouble> {
    let Some(work_id) = &spec.work_id else {
        return Ok(None);
    };
    if is_known(app, spec).await? {
        return Ok(None);
    }
    let told = app.catalogues.open_library.work(work_id, "en").await;
    let told = told.inspect_err(|error| {
        if *error == OpenLibraryError::Unavailable {
            tracing::warn!("work {work_id} is added by its name only until Open Library answers");
        }
    });
    Ok(Some(told?))
}

/// The title of the book a request names, locked. What everyone sees of a book comes from its
/// catalogue, never from the request: of that only the name and the id count, and only while the
/// catalogue is silent.
///
/// # Errors
///
/// When the database fails.
pub async fn book_title(
    work: &mut Work,
    (spec, book): (&TitleSpec, Option<&Book>),
) -> Result<Title, Failure> {
    match (book, &spec.work_id) {
        (Some(book), _) => title_of_book(work, book).await,
        (None, None) => work.find_or_create_title(spec).await,
        (None, Some(work_id)) => {
            let stub = TitleSpec {
                kind: Kind::Book,
                work_id: Some(work_id.clone()),
                title: spec.title.clone(),
                ..TitleSpec::default()
            };
            work.find_or_create_title(&stub).await
        }
    }
}
