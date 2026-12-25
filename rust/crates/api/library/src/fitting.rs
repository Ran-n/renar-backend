/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:58.169506
+ Revised: 	2026/12/25 16:38:31.205539
*/

//! Which fields of an entry fit which kind of title.

use axum::http::StatusCode;
use renar_api_shared::ApiError;
use renar_model_library::Status;
use renar_model_titles::Kind;

const OF_SERIES: [&str; 3] = ["current_episode", "current_season", "episodes_watched"];
const OF_BOOKS: [&str; 6] = [
    "authors",
    "edition_id",
    "edition_pages",
    "isbn",
    "page_count",
    "pages_read",
];

/// Refuses the episodes of what isn't a series and the pages of what isn't a book.
///
/// # Errors
///
/// When there are any; it names them all.
pub fn refuse_other_kinds(kind: Kind, present: &[&str]) -> Result<(), ApiError> {
    let is_wrong = |name: &&&str| {
        (OF_SERIES.contains(*name) && kind != Kind::Series)
            || (OF_BOOKS.contains(*name) && kind != Kind::Book)
    };
    let mut wrong: Vec<&str> = present.iter().filter(is_wrong).copied().collect();
    if wrong.is_empty() {
        return Ok(());
    }
    wrong.sort_unstable();
    let kind = match kind {
        Kind::Film => "film",
        Kind::Series => "TV show",
        Kind::Book => "book",
    };
    let reason = format!("{} not applicable to a {kind}", wrong.join(", "));
    Err(ApiError::Explained(
        StatusCode::UNPROCESSABLE_ENTITY,
        reason,
    ))
}

/// The status of a book after some of it was read: one that was only planned is begun.
pub fn status_after_reading(status: Status) -> Status {
    if status == Status::WantToWatch {
        Status::Watching
    } else {
        status
    }
}
