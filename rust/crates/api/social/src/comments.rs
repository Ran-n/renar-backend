/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.607620
+ Revised: 	2026/12/25 17:08:54.223616
*/

//! Comments on titles, one set for everyone, with replies nested under them.

mod reading;
mod tree;
mod writing;

use axum::http::Method;
use renar_api_shared::{ApiError, Route};
use renar_platform_database::Work;
use renar_platform_database::social::Reactable;

use crate::asking::NOT_FOUND;
use crate::{reactions, reports};

/// What the writer's other apps are told when a comment or a reaction to one changed.
pub const CHANGED: &str = "comment_changed";
/// How many comments may stand above a reply.
const DEEPEST: usize = 8;

/// Who wrote a comment the reader may react to or report. One hidden by a block, or a
/// placeholder, which is nobody's any more, answers like a missing one.
pub async fn reachable(work: &mut Work, reader: i32, id: i64) -> Result<i32, ApiError> {
    let found = work.comment_author(id).await?;
    let author = found.and_then(|(author, _)| author).ok_or(NOT_FOUND)?;
    if work.is_hidden(reader, author).await? {
        return Err(NOT_FOUND);
    }
    Ok(author)
}

/// The routes under `/comments`.
pub fn routes() -> Vec<Route> {
    let report = "/comments/{comment_id}/report";
    let mut routes = vec![
        Route::new(Method::GET, "/comments", reading::list),
        Route::new(Method::POST, "/comments", writing::create),
        Route::new(Method::DELETE, "/comments/{comment_id}", writing::remove),
    ];
    let reacting = (
        "/comments/{comment_id}/like",
        "/comments/{comment_id}/dislike",
    );
    routes.extend(reactions::routes(Reactable::Comment, reacting));
    routes.push(Route::new(Method::POST, report, reports::comment));
    routes.push(Route::new(
        Method::DELETE,
        report,
        reports::take_back_comment,
    ));
    routes
}
