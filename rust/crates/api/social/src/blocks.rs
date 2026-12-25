/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.373299
+ Revised: 	2026/12/25 17:08:54.172230
*/

//! Blocking: undone only by whoever made it, felt by both.

use axum::http::{Method, StatusCode};
use renar_api_shared::{Answer, ApiError, Call, Page, Route, empty, json};

use crate::asking::{NO_USER, only_number, or_gone, slice};
use crate::users::profiles;

const ONESELF: ApiError = ApiError::Refused(StatusCode::BAD_REQUEST, "You can't block yourself");

async fn list(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let page = Page::read(&mut query);
    query.finish()?;
    let ids = work.blocked_list(account.id, slice(page)).await?;
    let found = profiles(&call.app, &mut work, (account.id, &ids)).await?;
    Ok(page.told(json(StatusCode::OK, &found)?))
}

async fn block(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let user = only_number(&call, "user_id")?;
    if user == i64::from(account.id) {
        return Err(ONESELF);
    }
    // Plain existence: someone who was blocked must still be able to block back.
    if !work.account_exists(user).await? {
        return Err(NO_USER);
    }
    let user = i32::try_from(user).map_err(|_| NO_USER)?;
    work.lock_pair(account.id, user).await?;
    let is_new = work.block(account.id, user).await;
    let is_new = is_new.map_err(or_gone(NO_USER))?;
    work.commit().await?;
    if is_new {
        tracing::info!("user {} blocked user {user}", account.id);
    }
    Ok(empty())
}

async fn unblock(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let user = only_number(&call, "user_id")?;
    let was_blocked = work.unblock(account.id, user).await?;
    work.commit().await?;
    if was_blocked {
        tracing::info!("user {} unblocked user {user}", account.id);
    }
    Ok(empty())
}

/// The routes of blocking.
pub fn routes() -> Vec<Route> {
    let one = "/users/{user_id}/block";
    vec![
        Route::new(Method::GET, "/users/blocked", list),
        Route::new(Method::POST, one, block),
        Route::new(Method::DELETE, one, unblock),
    ]
}
