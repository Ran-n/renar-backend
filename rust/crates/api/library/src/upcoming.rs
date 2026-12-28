/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.884784
+ Revised: 	2026/12/28 04:21:21.521371
*/

//! What is still to come of the titles someone follows: the next episode of a series, a film's
//! release.

mod history;

use std::collections::HashMap;

use axum::http::StatusCode;
use chrono::{DateTime, NaiveDate, Utc};
use renar_api_shared::{Answer, ApiError, App, Call, Choice, Fields, Page, json};
use renar_api_titles::{language, translated};
use renar_model_library::Status;
use renar_model_titles::{Kind, title_url};
use renar_platform_database::library::{Coming, Followed};
use renar_platform_database::{Account, Entry, Work};
use serde::Serialize;

pub use history::history;

/// A release, as both lists have it.
#[derive(Debug, Clone, Serialize)]
struct Release {
    item_id: i32,
    title_id: i32,
    media_type: &'static str,
    title: String,
    poster_url: Option<String>,
    date: NaiveDate,
    days_until: i64,
    season: Option<i32>,
    episode: Option<i32>,
    episode_name: Option<String>,
}

/// The poster an entry shows: its owner's own while they are premium, else the title's.
pub fn poster_of(entry: &Entry, premium_until: Option<DateTime<Utc>>) -> Option<String> {
    let is_premium = premium_until.is_some_and(|until| until > Utc::now());
    let own = entry.poster_hash.as_ref().filter(|_| is_premium);
    let has_shared = entry
        .title
        .poster_url
        .as_deref()
        .is_some_and(|url| !url.is_empty());
    own.map(|hash| format!("/images/{hash}"))
        .or_else(|| has_shared.then(|| title_url(entry.title.id, "poster")))
}

/// What an entry releases on a day; an episode's season, number and name.
fn release(
    (entry, account): (&Entry, &Account),
    (date, today): (NaiveDate, NaiveDate),
    (season, episode, episode_name): (Option<i32>, Option<i32>, Option<String>),
) -> Release {
    Release {
        item_id: entry.id,
        title_id: entry.title.id,
        media_type: entry.title.kind.stored(),
        title: entry.title.title.clone(),
        poster_url: poster_of(entry, account.premium_until),
        date,
        days_until: (date - today).num_days(),
        season,
        episode,
        episode_name,
    }
}

/// Gives releases the names their titles have in the reader's language.
async fn name_in(
    (app, work): (&App, &mut Work),
    releases: &mut [Release],
    language: Option<&str>,
) -> Result<(), ApiError> {
    let mut titles: Vec<i32> = Vec::new();
    for release in &*releases {
        if !titles.contains(&release.title_id) {
            titles.push(release.title_id);
        }
    }
    let names = translated(app, work, (&titles, language)).await?;
    for release in releases {
        if let Some(name) = names.get(&release.title_id) {
            release.title.clone_from(name);
        }
    }
    Ok(())
}

/// The filters both lists take.
fn followed(query: &mut Fields, account: &Account) -> Followed {
    let status = query.optional("status_filter", &Choice::of(&Status::NAMED));
    Followed {
        user: account.id,
        status: status.map(Status::name),
        kind: query.optional("media_type", &Choice::of(&Kind::STORED)),
    }
}

/// `GET /upcoming`: what airs or opens today or later, the soonest first. A plain read of what is
/// stored: no catalogue is asked.
pub async fn list(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let followed = followed(&mut query, &account);
    let page = Page::read(&mut query);
    let language = language(&mut query);
    query.finish()?;
    let today = Utc::now().date_naive();
    let coming = work
        .coming((followed, today), (page.limit, page.offset))
        .await?;
    let ids: Vec<i32> = coming.iter().map(|one| one.entry_id).collect();
    let entries = work.entries(account.id, &ids).await?;
    let entries: HashMap<i32, Entry> = entries.into_iter().map(|one| (one.id, one)).collect();
    let mut out: Vec<Release> = coming
        .into_iter()
        .filter_map(|one: Coming| {
            let entry = entries.get(&one.entry_id)?;
            let part = (one.season, one.episode, one.name);
            Some(release((entry, &account), (one.day, today), part))
        })
        .collect();
    name_in((&call.app, &mut work), &mut out, language.as_deref()).await?;
    Ok(page.told(json(StatusCode::OK, &out)?))
}
