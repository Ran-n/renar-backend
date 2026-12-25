/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:28:59.362693
+ Revised: 	2026/12/25 18:28:59.362693
*/

//! Which edition of a book somebody has, as far as the book catalogue can tell.

use renar_api_shared::App;
use renar_model_titles::{Edition, guessed_edition};
use renar_outside_open_library::OpenLibraryError;

/// An edition and how it was chosen. None of them when a guess found none, which is kept too, so
/// nobody guesses again.
pub type Chosen = (Option<Edition>, &'static str);

/// The edition of a work that a reader of a language most likely has. None while the book
/// catalogue doesn't answer: the daily task guesses then.
pub async fn usual_edition(app: &App, work_id: &str, language: &str) -> Option<Chosen> {
    match app.catalogues.open_library.editions(work_id).await {
        Ok(editions) => {
            let guess = guessed_edition(&editions, Some(language));
            Some((guess.cloned(), "guess"))
        }
        Err(OpenLibraryError::NotFound) => Some((None, "guess")),
        Err(OpenLibraryError::Unavailable) => {
            tracing::warn!("no edition of work {work_id} is guessed until Open Library answers");
            None
        }
    }
}

/// The edition with an id, which an import names. None when there is no such edition, or it is of
/// another work.
///
/// # Errors
///
/// While the book catalogue doesn't answer.
pub async fn edition_of_work(
    app: &App,
    id: &str,
    work_id: &str,
) -> Result<Option<Edition>, OpenLibraryError> {
    let found = match app.catalogues.open_library.edition(id).await {
        Ok(found) => Some(found),
        Err(OpenLibraryError::NotFound) => None,
        Err(error) => return Err(error),
    };
    let found = found.filter(|found| found.work_id.as_deref() == Some(work_id));
    if found.is_none() {
        tracing::info!("edition {id} isn't one of work {work_id}: one is guessed instead");
    }
    Ok(found)
}
