/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.911364
+ Revised: 	2026/12/26 19:24:45.194140
*/

//! What others have in their libraries: one account's, and the feed of those one follows.

use std::collections::HashMap;

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, Fields, Page, json};
use renar_api_titles::EntryOut;
use renar_platform_database::social::Author;
use renar_platform_database::{Entry, Work};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::asking::{path_user, slice, visible};
use crate::looks::{Flair, flair};

/// One thing someone followed did. Its owner's name and flair, then the entry's few fields.
#[derive(Serialize)]
struct FeedEntry {
    user_id: i32,
    username: String,
    #[serde(flatten)]
    flair: Flair,
    #[serde(flatten)]
    entry: Map<String, Value>,
}

/// Each field of the feed and its name in an entry.
const FEED_FIELDS: [(&str, &str); 15] = [
    ("item_id", "id"),
    ("media_type", "media_type"),
    ("title", "title"),
    ("year", "year"),
    ("poster_url", "poster_url"),
    ("status", "status"),
    ("rating", "rating"),
    ("title_id", "title_id"),
    ("episodes_watched", "episodes_watched"),
    ("total_episodes", "total_episodes"),
    ("episodes_aired", "episodes_aired"),
    ("episodes_left", "episodes_left"),
    ("pages_read", "pages_read"),
    ("page_count", "pages_total"),
    ("updated_at", "updated_at"),
];

/// Entries as answers have them, each with its owner, their notes and links with them.
async fn entries(
    work: &mut Work,
    entries: Vec<Entry>,
) -> Result<Vec<(EntryOut, Author)>, ApiError> {
    let owners: Vec<i32> = entries.iter().map(|entry| entry.user_id).collect();
    let owners: HashMap<i32, Author> = work.writers(&owners).await?;
    let sheets = work.sheets(entries).await?;
    let out = sheets.into_iter().filter_map(|sheet| {
        let owner = owners.get(&sheet.entry.user_id)?.clone();
        Some((EntryOut::of(sheet, owner.premium_until), owner))
    });
    Ok(out.collect())
}

/// `GET /users/{user_id}/media`
pub async fn library(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (user, path) = path_user(&call);
    let mut query = call.query();
    let page = Page::read(&mut query);
    Fields::finish_all([path, query])?;
    visible(&mut work, account.id, user).await?;
    let found = work.library_of(user, slice(page)).await?;
    let is_own = user == account.id;
    let out = entries(&mut work, found).await?.into_iter();
    let out: Vec<EntryOut> = out
        .map(|(entry, _)| if is_own { entry } else { entry.for_others() })
        .collect();
    Ok(page.told(json(StatusCode::OK, &out)?))
}

fn feed_entry(app: &App, (entry, owner): (EntryOut, Author)) -> Result<FeedEntry, ApiError> {
    let whole = serde_json::to_value(entry).map_err(|error| ApiError::Crash(error.to_string()))?;
    let picked = FEED_FIELDS.iter().map(|(name, from)| {
        let value = whole.get(from).cloned().unwrap_or_default();
        ((*name).to_owned(), value)
    });
    Ok(FeedEntry {
        user_id: owner.id,
        flair: flair(&owner, app.site().perks),
        username: owner.username,
        entry: picked.collect(),
    })
}

/// `GET /feed`
pub async fn feed(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let page = Page::read(&mut query);
    query.finish()?;
    let found = work.feed(account.id, slice(page)).await?;
    let out = entries(&mut work, found).await?.into_iter();
    let out: Result<Vec<FeedEntry>, ApiError> = out.map(|one| feed_entry(&call.app, one)).collect();
    Ok(page.told(json(StatusCode::OK, &out?)?))
}
