/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.444117
+ Revised: 	2026/12/29 18:33:54.146289
*/

//! Looking through a library.

use axum::http::{HeaderName, HeaderValue, StatusCode};
use chrono::{DateTime, Utc};
use renar_api_shared::{
    Answer, ApiError, Call, Choice, Fields, Flag, Text, Whole, json, some_moment,
};
use renar_api_titles::{EntryOut, language, translated};
use renar_model_library::{EpisodeCounts, Status};
use renar_model_titles::Kind;
use renar_platform_database::library::{Eyes, LibraryKey, Listed};
use renar_platform_database::{Account, Entry, Work};
use serde::Serialize;

use crate::owned::{NOT_FOUND, owned, told};

const PAGE_SIZE: HeaderName = HeaderName::from_static("x-page-size");
const USUAL: i64 = 60;
const LARGEST: i64 = 500;
/// The most entries one answer holds, by plan. The app asks for no more than the larger; a
/// script could make a small server build very large answers.
const FREE_CAP: i64 = 60;
const PREMIUM_CAP: i64 = 240;
/// The order of the home page: what to watch next.
const WATCH_NEXT: &str = "last_watched";

/// The query of `GET /media`.
struct Wishes {
    listed: Listed,
    language: Option<String>,
    is_watch_next: bool,
    page: (i64, i64),
}

impl Wishes {
    fn read(query: &mut Fields, account: &Account) -> Self {
        let kind = query.optional("media_type", &Choice::of(&Kind::STORED));
        let status = query.optional("status_filter", &Choice::of(&Status::NAMED));
        let search = query.optional("search", &Text::any());
        let language = language(query);
        let favorites_only = query.or("favorites_only", &Flag, false);
        let order = query.optional("order_by", &Text::any());
        let limit = query.or("limit", &Whole::between(1, LARGEST), USUAL);
        let offset = query.or("offset", &Whole::from(0), 0);
        let cap = if account.is_premium(Utc::now()) {
            PREMIUM_CAP
        } else {
            FREE_CAP
        };
        Self {
            listed: Listed {
                user: account.id,
                kind,
                status: status.map(Status::name),
                favorites_only,
                search,
            },
            language,
            is_watch_next: order.as_deref() == Some(WATCH_NEXT),
            page: (limit.min(cap), offset),
        }
    }

    async fn entries(&self, work: &mut Work) -> Result<Vec<Entry>, ApiError> {
        if self.is_watch_next {
            let ids = work.watch_next(&self.listed, self.page).await?;
            return Ok(work.entries(self.listed.user, &ids).await?);
        }
        Ok(work.listed_entries(&self.listed, self.page).await?)
    }
}

/// `GET /media`
pub async fn list(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let wishes = Wishes::read(&mut query, &account);
    query.finish()?;
    let sheets = {
        let entries = wishes.entries(&mut work).await?;
        let today = call.asked.own_day(Utc::now());
        work.sheets(entries, (Eyes::Owner, today)).await?
    };
    let titles: Vec<i32> = sheets.iter().map(|sheet| sheet.entry.title.id).collect();
    let language = wishes.language.as_deref();
    let names = translated(&call.app, &mut work, (&titles, language)).await?;
    let out: Vec<EntryOut> = sheets
        .into_iter()
        .map(|sheet| {
            let name = names.get(&sheet.entry.title.id).cloned();
            EntryOut::of(sheet, account.premium_until).named(name)
        })
        .collect();
    let mut response = json(StatusCode::OK, &out)?;
    let size = HeaderValue::from(wishes.page.0);
    response.headers_mut().insert(PAGE_SIZE, size);
    Ok(response)
}

/// What tells whether a title is in the library, and how far its reader is.
#[derive(Serialize)]
struct Key {
    media_type: &'static str,
    title_id: i32,
    title: String,
    url: Option<String>,
    entry_id: i32,
    status: &'static str,
    episodes_aired: Option<i32>,
    episodes_left: Option<i32>,
    pages_read: Option<i32>,
    pages_total: Option<i32>,
}

impl Key {
    fn of(key: LibraryKey, counts: EpisodeCounts, name: Option<String>) -> Self {
        let is_book = key.kind == Kind::Book;
        Self {
            media_type: key.kind.stored(),
            title_id: key.title_id,
            title: name.unwrap_or(key.title),
            url: key.url,
            entry_id: key.entry_id,
            status: key.status.name(),
            episodes_aired: counts.aired,
            episodes_left: counts.left,
            pages_read: is_book.then_some(key.pages_read),
            pages_total: key.pages_total.filter(|_| is_book),
        }
    }
}

/// `GET /media/keys`
pub async fn keys(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let language = language(&mut query);
    query.finish()?;
    let keys = work.library_keys(account.id).await?;
    let titles: Vec<i32> = keys.iter().map(|key| key.title_id).collect();
    let names = translated(&call.app, &mut work, (&titles, language.as_deref())).await?;
    let ids: Vec<i32> = keys.iter().map(|key| key.entry_id).collect();
    let counts = work.episode_counts((&ids, Eyes::Owner)).await?;
    let out: Vec<Key> = keys
        .into_iter()
        .map(|key| {
            let counts = counts.get(&key.entry_id).copied().unwrap_or_default();
            let name = names.get(&key.title_id).cloned();
            Key::of(key, counts, name)
        })
        .collect();
    json(StatusCode::OK, &out)
}

/// `GET /media/by-title/{title_id}`
pub async fn by_title(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut path = call.path();
    let id = path.required("title_id", &Whole::between(1, i32::MAX.into()));
    path.finish()?;
    let id = i32::try_from(id).map_err(|_| NOT_FOUND)?;
    let title = work.resolve_title(id).await?.ok_or(NOT_FOUND)?;
    let entry = work
        .entry_of(account.id, title.id)
        .await?
        .ok_or(NOT_FOUND)?;
    let entry = work.entry(entry.into()).await?.ok_or(NOT_FOUND)?;
    told((&mut work, &call.asked), &account, (entry, StatusCode::OK)).await
}

/// One status an entry has had.
#[derive(Serialize)]
struct StatusChange {
    status: String,
    #[serde(serialize_with = "some_moment")]
    changed_at: Option<DateTime<Utc>>,
}

/// `GET /media/{item_id}/status-history`
pub async fn history(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let limit = query.or("limit", &Whole::between(1, 200), 200);
    let offset = query.or("offset", &Whole::from(0), 0);
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    Fields::finish_all([query, path])?;
    let entry = owned(&mut work, &account, id).await?;
    let rows = work.status_history(entry.id, (limit, offset)).await?;
    let out: Vec<StatusChange> = rows
        .into_iter()
        .map(|(status, changed_at)| StatusChange { status, changed_at })
        .collect();
    json(StatusCode::OK, &out)
}
