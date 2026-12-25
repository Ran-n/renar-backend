/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.260600
+ Revised: 	2026/12/25 17:08:54.621186
*/

//! Finding people, their profiles and who follows them.

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, ApiError, App, Call, Page, Route, Text, json, moment};
use renar_platform_database::Work;
use renar_platform_database::social::{Profile, Side};
use serde::Serialize;

use crate::asking::{NO_USER, only_user, path_user, slice, visible};
use crate::looks::{Look, look};
use crate::{follows, reports, timelines};

const LONGEST_SEARCH: usize = 50;

/// An account as another sees it.
#[derive(Serialize)]
struct PublicUser {
    id: i32,
    #[serde(flatten)]
    look: Look,
    #[serde(serialize_with = "moment")]
    created_at: DateTime<Utc>,
    followers: i64,
    following: i64,
    items: i64,
    total_watch_minutes: i64,
    is_following: bool,
    is_me: bool,
    reported_by_me: bool,
}

fn public(app: &App, reader: i32, profile: &Profile) -> PublicUser {
    let id = profile.author.id;
    PublicUser {
        id,
        look: look(Some(&profile.author), app.site().perks),
        created_at: profile.created_at,
        followers: profile.followers,
        following: profile.following,
        items: profile.items,
        total_watch_minutes: profile.total_watch_minutes,
        is_following: profile.is_following,
        is_me: id == reader,
        reported_by_me: profile.reported_by_me,
    }
}

/// The profiles of a list of accounts, in its order.
pub async fn profiles(
    app: &App,
    work: &mut Work,
    (reader, ids): (i32, &[i32]),
) -> Result<Vec<impl Serialize + use<>>, ApiError> {
    let found = work.profiles(reader, ids).await?;
    Ok(found
        .iter()
        .map(|profile| public(app, reader, profile))
        .collect())
}

async fn search(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let text = query.required("q", &Text::any().long(1, LONGEST_SEARCH));
    query.finish()?;
    let ids = work.search_accounts(account.id, &text).await?;
    let found = profiles(&call.app, &mut work, (account.id, &ids)).await?;
    json(StatusCode::OK, &found)
}

async fn profile(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let user = only_user(&call)?;
    visible(&mut work, account.id, user).await?;
    let found = profiles(&call.app, &mut work, (account.id, &[user])).await?;
    json(StatusCode::OK, found.first().ok_or(NO_USER)?)
}

async fn follow_list(call: Call, side: Side) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (user, path) = path_user(&call);
    let mut query = call.query();
    let page = Page::read(&mut query);
    renar_api_shared::Fields::finish_all([path, query])?;
    visible(&mut work, account.id, user).await?;
    let ids = work
        .follow_list(account.id, (user, side), slice(page))
        .await?;
    let found = profiles(&call.app, &mut work, (account.id, &ids)).await?;
    Ok(page.told(json(StatusCode::OK, &found)?))
}

/// The routes under `/users/{user_id}`, the search and the feed.
pub fn routes() -> Vec<Route> {
    let user = "/users/{user_id}";
    let follow = "/users/{user_id}/follow";
    let report = "/users/{user_id}/report";
    vec![
        Route::new(Method::GET, "/users/search", search),
        Route::new(Method::GET, user, profile),
        Route::new(Method::POST, follow, follows::follow),
        Route::new(Method::DELETE, follow, follows::unfollow),
        Route::new(Method::POST, report, reports::account),
        Route::new(Method::DELETE, report, reports::take_back_account),
        Route::new(Method::GET, "/users/{user_id}/following", |call| {
            follow_list(call, Side::Following)
        }),
        Route::new(Method::GET, "/users/{user_id}/followers", |call| {
            follow_list(call, Side::Followers)
        }),
        Route::new(Method::GET, "/users/{user_id}/media", timelines::library),
        Route::new(Method::GET, "/feed", timelines::feed),
    ]
}
