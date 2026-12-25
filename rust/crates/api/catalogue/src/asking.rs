/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:56.643721
+ Revised: 	2026/12/25 16:38:28.784632
*/

//! What the routes of a title are asked, and the title it names.

use axum::http::StatusCode;
use renar_api_shared::{ApiError, App, Call, Choice, Fields, Whole};
use renar_model_titles::{Kind, LANGUAGES};
use renar_platform_database::{Account, Title};

/// The answer when there is no such thing.
pub const NOT_FOUND: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "Not found");
/// The largest number a title, a person or an edition can have.
const LARGEST: i64 = i32::MAX as i64;
/// How a problem names the languages.
const LANGUAGE_PATTERN: &str = "^(en|gl|pt|es|eo)$";

/// The kind a list is asked for.
pub const KIND: Choice<Kind> = Choice::of(&Kind::NAMED);

/// A request that is of no use for this title.
pub const fn unusable(reason: &'static str) -> ApiError {
    ApiError::Refused(StatusCode::UNPROCESSABLE_ENTITY, reason)
}

/// Who asks. The connection it took is free again.
pub async fn asker(call: &Call) -> Result<Account, ApiError> {
    let (_, account) = call.app.signed_in(&call.asked).await?;
    Ok(account)
}

/// The language an answer is wanted in.
pub fn language(query: &mut Fields) -> String {
    let rule =
        renar_api_shared::Text::any().like(LANGUAGE_PATTERN, |text| LANGUAGES.contains(&text));
    query.or("language", &rule, "en".to_owned())
}

/// A number in the path that this server gave, or a count from `least`.
pub fn number(path: &mut Fields, name: &'static str, least: i64) -> i32 {
    let number = path.required(name, &Whole::between(least, LARGEST));
    i32::try_from(number).unwrap_or_default()
}

/// The title a number stands for.
pub async fn title(app: &App, id: i32) -> Result<Title, ApiError> {
    let found = app.database.begin().await?.resolve_title(id).await?;
    found.ok_or(NOT_FOUND)
}

/// A film or series and its number at the film catalogue. `what` is the refusal of a book.
pub async fn screen(app: &App, (id, what): (i32, &'static str)) -> Result<(Title, i32), ApiError> {
    let title = title(app, id).await?;
    if title.kind == Kind::Book {
        return Err(unusable(what));
    }
    let number = title.tmdb_id.ok_or(NOT_FOUND)?;
    Ok((title, number))
}
