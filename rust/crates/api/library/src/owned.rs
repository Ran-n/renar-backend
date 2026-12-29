/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:58.336073
+ Revised: 	2026/12/29 18:33:54.213246
*/

//! An entry of whoever is signed in.

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{Answer, ApiError, Asked, Call, Whole, json};
use renar_api_titles::EntryOut;
use renar_platform_database::library::Eyes;
use renar_platform_database::{Account, Entry, Work};

/// The answer when there is no such entry, or it is someone else's: who asks isn't told which.
pub const NOT_FOUND: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "Not found");

/// A number that its rule kept within what fits.
pub fn number(read: i64) -> i32 {
    i32::try_from(read).unwrap_or(i32::MAX)
}

/// The same entry, held until the transaction ends.
pub async fn held(work: &mut Work, account: &Account, id: i32) -> Result<Entry, ApiError> {
    let entry = work.lock_entry(id).await?;
    entry
        .filter(|entry| entry.user_id == account.id)
        .ok_or(NOT_FOUND)
}

/// An entry of an account.
pub async fn owned(work: &mut Work, account: &Account, id: i64) -> Result<Entry, ApiError> {
    let entry = work.entry(id).await?;
    entry
        .filter(|entry| entry.user_id == account.id)
        .ok_or(NOT_FOUND)
}

/// The answer with one entry.
pub async fn told(
    (work, asked): (&mut Work, &Asked),
    account: &Account,
    (entry, status): (Entry, StatusCode),
) -> Answer {
    let today = asked.own_day(Utc::now());
    let sheets = work.sheets(vec![entry], (Eyes::Owner, today)).await?;
    let out = sheets
        .into_iter()
        .map(|sheet| EntryOut::of(sheet, account.premium_until));
    let out: Vec<EntryOut> = out.collect();
    json(status, out.first().ok_or(NOT_FOUND)?)
}

/// `GET /media/{item_id}`
pub async fn show(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    path.finish()?;
    let entry = owned(&mut work, &account, id).await?;
    told((&mut work, &call.asked), &account, (entry, StatusCode::OK)).await
}
