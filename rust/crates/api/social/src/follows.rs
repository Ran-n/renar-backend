/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.316692
+ Revised: 	2026/12/25 17:08:54.404935
*/

//! Following an account.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, Call, empty};

use crate::asking::{NO_USER, only_user, or_gone, visible};

const ONESELF: ApiError = ApiError::Refused(StatusCode::BAD_REQUEST, "You cannot follow yourself");

/// `POST /users/{user_id}/follow`
pub async fn follow(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let user = only_user(&call)?;
    if user == account.id {
        return Err(ONESELF);
    }
    // A block being made between the two finishes first, and is then seen.
    work.lock_pair(account.id, user).await?;
    visible(&mut work, account.id, user).await?;
    work.follow(account.id, user)
        .await
        .map_err(or_gone(NO_USER))?;
    work.commit().await?;
    Ok(empty())
}

/// `DELETE /users/{user_id}/follow`
pub async fn unfollow(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let user = only_user(&call)?;
    work.unfollow(account.id, user).await?;
    work.commit().await?;
    Ok(empty())
}
