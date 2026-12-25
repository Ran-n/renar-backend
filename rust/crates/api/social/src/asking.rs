/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.147599
+ Revised: 	2026/12/25 17:08:54.140468
*/

//! What several routes read of a request.

use axum::http::StatusCode;
use renar_api_shared::{ApiError, Call, Fields, Page, Whole};
use renar_platform_database::social::{Slice, Standing};
use renar_platform_database::{Failure, Work};

/// The answer for what isn't there, or isn't there for this reader.
pub const NOT_FOUND: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "Not found");
/// The same for an account.
pub const NO_USER: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "User not found");
/// Every suspended account answers this, with nothing about it.
const SUSPENDED: ApiError = ApiError::Refused(StatusCode::GONE, "This account is suspended");
const LARGEST_ID: i64 = i32::MAX as i64;

/// A number in the path that Python doesn't limit: one too large for its column is refused by
/// the database.
pub fn path_number(call: &Call, name: &'static str) -> (i64, Fields) {
    let mut path = call.path();
    let number = path.required(name, &Whole::any());
    (number, path)
}

/// The same, when the path is all the request says.
pub fn only_number(call: &Call, name: &'static str) -> Result<i64, ApiError> {
    let (number, path) = path_number(call, name);
    path.finish()?;
    Ok(number)
}

/// The `user_id` of a profile's path, which must fit its column.
pub fn path_user(call: &Call) -> (i32, Fields) {
    let mut path = call.path();
    let id = path.required("user_id", &Whole::between(1, LARGEST_ID));
    (i32::try_from(id).unwrap_or_default(), path)
}

/// The same, when the path is all the request says.
pub fn only_user(call: &Call) -> Result<i32, ApiError> {
    let (id, path) = path_user(call);
    path.finish()?;
    Ok(id)
}

/// The part of a list a page stands for.
pub const fn slice(page: Page) -> Slice {
    Slice {
        limit: page.limit,
        offset: page.offset,
    }
}

/// Goes on only if `user` is there for `reader`.
pub async fn visible(work: &mut Work, reader: i32, user: i32) -> Result<(), ApiError> {
    match work.standing(reader, user).await? {
        Standing::Shown => Ok(()),
        Standing::Missing => Err(NO_USER),
        Standing::Suspended => Err(SUSPENDED),
    }
}

/// A write that names something deleted since it was looked at is answered like one that names
/// nothing.
pub fn or_gone(gone: ApiError) -> impl FnOnce(Failure) -> ApiError {
    move |failure| {
        if failure.is_conflict() {
            gone
        } else {
            failure.into()
        }
    }
}
