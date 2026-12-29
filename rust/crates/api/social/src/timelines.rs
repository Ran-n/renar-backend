/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.911364
+ Revised: 	2026/12/29 18:33:54.632963
*/

//! What others have in their libraries: one account's, and the feed of those one follows.

use std::collections::HashMap;

use axum::http::StatusCode;
use chrono::{DateTime, NaiveDate, Utc};
use renar_api_shared::{Answer, ApiError, App, Call, Fields, Page, json, moment};
use renar_api_titles::{EntryOut, language, translated};
use renar_model_library::EpisodeCounts;
use renar_model_titles::title_url;
use renar_platform_database::library::Eyes;
use renar_platform_database::social::{Author, FeedRow};
use renar_platform_database::{Entry, Work};
use serde::Serialize;

use crate::asking::{path_user, slice, visible};
use crate::looks::{Flair, flair};

/// One thing someone followed did. Its owner's name and flair, then the entry's few fields. Their
/// order is part of the contract.
#[derive(Serialize)]
struct FeedEntry {
    user_id: i32,
    username: String,
    #[serde(flatten)]
    flair: Flair,
    item_id: i32,
    media_type: &'static str,
    title: String,
    year: Option<i32>,
    poster_url: Option<String>,
    status: String,
    rating: Option<i32>,
    title_id: i32,
    episodes_watched: i32,
    total_episodes: Option<i32>,
    episodes_aired: Option<i32>,
    episodes_left: Option<i32>,
    pages_read: i32,
    page_count: Option<i32>,
    #[serde(serialize_with = "moment")]
    updated_at: DateTime<Utc>,
}

/// Entries as answers have them, each with its owner, their notes and links with them.
async fn entries(
    (app, work): (&App, &mut Work),
    (entries, eyes): (Vec<Entry>, (Eyes, NaiveDate)),
    language: Option<&str>,
) -> Result<Vec<(EntryOut, Author)>, ApiError> {
    let owners: Vec<i32> = entries.iter().map(|entry| entry.user_id).collect();
    let owners: HashMap<i32, Author> = work.writers(&owners).await?;
    let titles: Vec<i32> = entries.iter().map(|entry| entry.title.id).collect();
    let names = translated(app, work, (&titles, language)).await?;
    let sheets = work.sheets(entries, eyes).await?;
    let out = sheets.into_iter().filter_map(|sheet| {
        let owner = owners.get(&sheet.entry.user_id)?.clone();
        let name = names.get(&sheet.entry.title.id).cloned();
        Some((EntryOut::of(sheet, owner.premium_until).named(name), owner))
    });
    Ok(out.collect())
}

/// `GET /users/{user_id}/media`
pub async fn library(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (user, path) = path_user(&call);
    let mut query = call.query();
    let page = Page::read(&mut query);
    let language = language(&mut query);
    Fields::finish_all([path, query])?;
    visible(&mut work, account.id, user).await?;
    let is_own = user == account.id;
    let eyes = if is_own { Eyes::Owner } else { Eyes::Others };
    let found = work.library_of((user, eyes), slice(page)).await?;
    let eyes = (eyes, call.asked.own_day(Utc::now()));
    let out = entries((&call.app, &mut work), (found, eyes), language.as_deref()).await?;
    let out: Vec<EntryOut> = out
        .into_iter()
        .map(|(entry, _)| if is_own { entry } else { entry.for_others() })
        .collect();
    Ok(page.told(json(StatusCode::OK, &out)?))
}

/// The picture to show: its owner's own while they are premium, else the title's.
fn poster(row: &FeedRow, owner: &Author) -> Option<String> {
    let is_premium = owner.premium_until.is_some_and(|until| until > Utc::now());
    let own = row.own_poster.as_ref().filter(|_| is_premium);
    let shared = || row.has_poster.then(|| title_url(row.title_id, "poster"));
    own.map(|hash| format!("/images/{hash}")).or_else(shared)
}

fn feed_entry(app: &App, (row, owner): (FeedRow, &Author), counts: EpisodeCounts) -> FeedEntry {
    FeedEntry {
        user_id: owner.id,
        username: owner.username.clone(),
        flair: flair(owner, app.site().perks),
        item_id: row.id,
        media_type: row.kind.stored(),
        poster_url: poster(&row, owner),
        title: row.title,
        year: row.year,
        status: row.status,
        rating: row.rating,
        title_id: row.title_id,
        episodes_watched: row.episodes_watched,
        total_episodes: row.total_episodes,
        episodes_aired: counts.aired,
        episodes_left: counts.left,
        pages_read: row.pages_read,
        page_count: row.pages_total,
        updated_at: row.updated_at,
    }
}

/// `GET /feed`
pub async fn feed(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let page = Page::read(&mut query);
    let language = language(&mut query);
    query.finish()?;
    let mut found = work.feed(account.id, slice(page)).await?;
    let owners: Vec<i32> = found.iter().map(|row| row.user_id).collect();
    let owners = work.writers(&owners).await?;
    let ids: Vec<i32> = found.iter().map(|row| row.id).collect();
    let counts = work.episode_counts((&ids, Eyes::Others)).await?;
    let titles: Vec<i32> = found.iter().map(|row| row.title_id).collect();
    let names = translated(&call.app, &mut work, (&titles, language.as_deref())).await?;
    for row in &mut found {
        if let Some(name) = names.get(&row.title_id) {
            row.title.clone_from(name);
        }
    }
    let out = found.into_iter().filter_map(|row| {
        let owner = owners.get(&row.user_id)?;
        let counts = counts.get(&row.id).copied().unwrap_or_default();
        Some(feed_entry(&call.app, (row, owner), counts))
    });
    Ok(page.told(json(StatusCode::OK, &out.collect::<Vec<_>>())?))
}
