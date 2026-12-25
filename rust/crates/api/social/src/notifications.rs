/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.854835
+ Revised: 	2026/12/25 17:08:54.465928
*/

//! The list of notifications of whoever is signed in.

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, Call, Flag, Page, Route, empty, json, moment};
use renar_platform_database::social::{Listed, NotificationRow};
use serde::Serialize;

use crate::asking::{NOT_FOUND, only_number, slice};

#[derive(Serialize)]
struct NotificationOut {
    id: i32,
    kind: String,
    title: String,
    body: String,
    media_item_id: Option<i32>,
    season: Option<i32>,
    episode: Option<i32>,
    read: bool,
    #[serde(serialize_with = "moment")]
    created_at: DateTime<Utc>,
}

impl From<NotificationRow> for NotificationOut {
    fn from(row: NotificationRow) -> Self {
        Self {
            id: row.id,
            kind: row.kind,
            title: row.title,
            body: row.body,
            media_item_id: row.media_item_id,
            season: row.season,
            episode: row.episode,
            read: row.read,
            created_at: row.created_at,
        }
    }
}

#[derive(Serialize)]
struct Count {
    count: i64,
}

async fn list(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let unread_only = query.or("unread_only", &Flag, false);
    let listed = if unread_only {
        Listed::Unread
    } else {
        Listed::All
    };
    let page = Page::read(&mut query);
    query.finish()?;
    let rows = work
        .notifications((account.id, listed), slice(page))
        .await?;
    let out: Vec<NotificationOut> = rows.into_iter().map(Into::into).collect();
    Ok(page.told(json(StatusCode::OK, &out)?))
}

async fn unread_count(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let count = work.unread_count(account.id).await?;
    json(StatusCode::OK, &Count { count })
}

async fn mark_read(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let id = only_number(&call, "notification_id")?;
    if !work.mark_read(account.id, id).await? {
        return Err(NOT_FOUND);
    }
    work.commit().await?;
    Ok(empty())
}

async fn mark_all_read(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    work.mark_all_read(account.id).await?;
    work.commit().await?;
    Ok(empty())
}

async fn remove(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let id = only_number(&call, "notification_id")?;
    if !work.delete_notification(account.id, id).await? {
        return Err(NOT_FOUND);
    }
    work.commit().await?;
    Ok(empty())
}

async fn remove_all(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    work.delete_notifications(account.id).await?;
    work.commit().await?;
    Ok(empty())
}

/// The routes under `/notifications`.
pub fn routes() -> Vec<Route> {
    let all = "/notifications";
    let one = "/notifications/{notification_id}";
    vec![
        Route::new(Method::GET, all, list),
        Route::new(Method::GET, "/notifications/unread_count", unread_count),
        Route::new(
            Method::POST,
            "/notifications/{notification_id}/read",
            mark_read,
        ),
        Route::new(Method::POST, "/notifications/read_all", mark_all_read),
        Route::new(Method::DELETE, one, remove),
        Route::new(Method::DELETE, all, remove_all),
    ]
}
