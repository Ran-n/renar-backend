/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:13.560455
+ Revised: 	2026/12/25 18:17:13.560455
*/

//! What a request of the panel is about: the number in its path, and what else it brings.

use axum::http::StatusCode;
use renar_api_shared::{ApiError, Fields, Whole};
use renar_platform_database::Work;
use renar_platform_database::panel::Person;

use crate::route::Visit;
use crate::stop::Stop;

/// A refusal in JSON.
pub fn refused(status: StatusCode, detail: &'static str) -> Stop {
    ApiError::Refused(status, detail).into()
}

pub fn not_there(detail: &'static str) -> Stop {
    refused(StatusCode::NOT_FOUND, detail)
}

/// The number that the path has under this name, and what `read` takes from the form. Whatever is
/// wrong with either is told together.
pub fn numbered<T>(
    visit: &mut Visit,
    name: &'static str,
    read: impl FnOnce(&mut Fields) -> T,
) -> Result<(i64, T), Stop> {
    let mut path = visit.call.path();
    let id = path.required(name, &Whole::any());
    let brought = read(&mut visit.form);
    let form = std::mem::replace(&mut visit.form, Fields::none());
    Fields::finish_all([path, form])?;
    Ok((id, brought))
}

/// Just the number.
pub fn number(visit: &mut Visit, name: &'static str) -> Result<i64, Stop> {
    numbered(visit, name, |_| ()).map(|(id, ())| id)
}

/// The account with this number.
pub async fn person(work: &mut Work, id: i64) -> Result<Person, Stop> {
    let found = work.person(id).await?;
    found.ok_or_else(|| not_there("User not found"))
}
