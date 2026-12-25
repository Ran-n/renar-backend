/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.432727
+ Revised: 	2026/12/25 17:08:54.527366
*/

//! Reports to the moderators, of comments, reviews and profiles. Repeating one changes nothing.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, Call, Fields, Sent, Text, empty};
use renar_platform_database::Work;
use renar_platform_database::social::Reported;

use crate::asking::{NOT_FOUND, only_number, only_user, or_gone, path_number, path_user, visible};
use crate::{comments, reviews};

const LONGEST_REASON: usize = 500;
const OWN_PROFILE: ApiError =
    ApiError::Refused(StatusCode::BAD_REQUEST, "You can't report yourself");
const OWN_REVIEW: ApiError =
    ApiError::Refused(StatusCode::BAD_REQUEST, "You can't report your own review");
const OWN_COMMENT: ApiError =
    ApiError::Refused(StatusCode::BAD_REQUEST, "You can't report your own comment");

/// The reason of a report, whose body may be left out. Checked with the path.
fn reason_of(path: Fields, sent: Sent) -> Result<String, ApiError> {
    let Some(mut body) = sent.optional_fields() else {
        path.finish()?;
        return Ok(String::new());
    };
    let reason = body.or(
        "reason",
        &Text::storable().at_most(LONGEST_REASON),
        String::new(),
    );
    Fields::finish_all([path, body])?;
    // What Python calls space, which counts four separators Rust doesn't.
    let is_space = |one: char| one.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&one);
    Ok(reason.trim_matches(is_space).to_owned())
}

/// Stores a report and says so, ids only: a reason is never logged.
async fn store(mut work: Work, (what, reporter): (Reported, i32), reason: &str) -> Answer {
    let stored = work.report(what, reporter, reason).await;
    let is_new = stored.map_err(or_gone(NOT_FOUND))?;
    work.commit().await?;
    if is_new {
        tracing::info!("{what:?} reported by user {reporter}");
    }
    Ok(empty())
}

async fn take_back(mut work: Work, what: Reported, reporter: i32) -> Answer {
    let was_there = work.take_report_back(what, reporter).await?;
    work.commit().await?;
    if was_there {
        tracing::info!("report on {what:?} retracted by user {reporter}");
    }
    Ok(empty())
}

/// `POST /users/{user_id}/report`
pub async fn account(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, reader) = call.app.signed_in(&call.asked).await?;
    let (user, path) = path_user(&call);
    let reason = reason_of(path, sent)?;
    if user == reader.id {
        return Err(OWN_PROFILE);
    }
    visible(&mut work, reader.id, user).await?;
    store(work, (Reported::Account(user.into()), reader.id), &reason).await
}

/// `DELETE /users/{user_id}/report`
pub async fn take_back_account(call: Call) -> Answer {
    let (work, reader) = call.app.signed_in(&call.asked).await?;
    let user = only_user(&call)?;
    take_back(work, Reported::Account(user.into()), reader.id).await
}

/// `POST /media/reviews/{review_id}/report`
pub async fn review(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, reader) = call.app.signed_in(&call.asked).await?;
    let (id, path) = path_number(&call, "review_id");
    let reason = reason_of(path, sent)?;
    let author = reviews::reachable(&mut work, reader.id, id).await?;
    if author == reader.id {
        return Err(OWN_REVIEW);
    }
    store(work, (Reported::Review(id), reader.id), &reason).await
}

/// `DELETE /media/reviews/{review_id}/report`
pub async fn take_back_review(call: Call) -> Answer {
    let (work, reader) = call.app.signed_in(&call.asked).await?;
    let id = only_number(&call, "review_id")?;
    take_back(work, Reported::Review(id), reader.id).await
}

/// `POST /comments/{comment_id}/report`
pub async fn comment(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, reader) = call.app.signed_in(&call.asked).await?;
    let (id, path) = path_number(&call, "comment_id");
    let reason = reason_of(path, sent)?;
    let author = comments::reachable(&mut work, reader.id, id).await?;
    if author == reader.id {
        return Err(OWN_COMMENT);
    }
    store(work, (Reported::Comment(id), reader.id), &reason).await
}

/// `DELETE /comments/{comment_id}/report`
pub async fn take_back_comment(call: Call) -> Answer {
    let (work, reader) = call.app.signed_in(&call.asked).await?;
    let id = only_number(&call, "comment_id")?;
    take_back(work, Reported::Comment(id), reader.id).await
}
