/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.260672
+ Revised: 	2026/12/25 17:09:57.260672
*/

//! The diary: every watched episode, film and finished book, newest first, each with its date
//! and grade. A rewatch never adds a second line.

use std::collections::{BTreeMap, HashMap};

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, ApiError, Call, Choice, Day, Fields, Whole, json, moment};
use renar_platform_database::library::{Days, Logged};
use renar_platform_database::{Account, Entry, Title, Work};
use serde::Serialize;

use crate::owned::number;
use crate::requests::{FURTHEST_OFFSET, unprocessable};
use crate::translations::{language, translated};
use crate::upcoming::poster_of;

const USUAL: i64 = 50;
const LARGEST: i64 = 100;
const KINDS: [(&str, &str); 3] = [("film", "film"), ("episode", "episode"), ("book", "book")];

/// The query of `GET /diary`.
struct Wishes {
    days: Days,
    language: Option<String>,
    page: (i64, i64),
}

impl Wishes {
    fn read(query: &mut Fields, account: &Account) -> Self {
        let page = query.or("page", &Whole::between(1, i32::MAX.into()), 1);
        let size = query.or("page_size", &Whole::between(1, LARGEST), USUAL);
        let since = query.optional("from", &Day);
        let until = query.optional("to", &Day);
        let offset = Whole::between(-FURTHEST_OFFSET, FURTHEST_OFFSET);
        let at_start = number(query.or("utc_offset", &offset, 0));
        let at_end = query.optional("utc_offset_to", &offset).map(number);
        let kind = query.optional("type", &Choice::literal(&KINDS));
        Self {
            days: Days {
                user: account.id,
                kind,
                since,
                until,
                offsets: (at_start, at_end.unwrap_or(at_start)),
            },
            language: language(query),
            page: (size, page.saturating_sub(1).saturating_mul(size)),
        }
    }
}

/// A line of the answer.
#[derive(Serialize)]
struct Line {
    r#type: String,
    item_id: i32,
    title_id: i32,
    media_type: &'static str,
    title: String,
    poster_url: Option<String>,
    #[serde(serialize_with = "moment")]
    watched_at: DateTime<Utc>,
    utc_offset_minutes: Option<i32>,
    date_origin: Option<String>,
    screen: Option<String>,
    provider_id: Option<i32>,
    rating: Option<i32>,
    season: Option<i32>,
    episode: Option<i32>,
    episode_name: Option<String>,
}

type Names = HashMap<(i32, i32, i32), Option<String>>;

fn episode_of(row: &Logged, entry: &Entry) -> Option<(i32, i32, i32)> {
    Some((entry.title.id, row.season?, row.episode?))
}

async fn names_of(
    work: &mut Work,
    rows: &[Logged],
    entries: &HashMap<i32, Entry>,
) -> Result<Names, renar_platform_database::Failure> {
    let wanted: Vec<(i32, i32, i32)> = rows
        .iter()
        .filter_map(|row| episode_of(row, entries.get(&row.item_id)?))
        .collect();
    let names = work.episode_names(&wanted).await?;
    let names = names
        .into_iter()
        .map(|(title, season, episode, name)| ((title, season, episode), name));
    Ok(names.collect())
}

/// What a page's lines say of their entries.
struct Looked {
    entries: HashMap<i32, Entry>,
    names: Names,
    translations: HashMap<i32, String>,
}

/// Reads what the rows of a page need, with one question for each kind of thing.
async fn look_up(
    call: &Call,
    (work, account): (&mut Work, &Account),
    (rows, asked): (&[Logged], Option<&str>),
) -> Result<Looked, ApiError> {
    let ids: Vec<i32> = rows.iter().map(|row| row.item_id).collect();
    let entries = work.entries(account.id, &ids).await?;
    let entries: HashMap<i32, Entry> = entries.into_iter().map(|one| (one.id, one)).collect();
    let names = names_of(work, rows, &entries).await?;
    let titles: BTreeMap<i32, &Title> = entries
        .values()
        .map(|entry| (entry.title.id, &entry.title))
        .collect();
    let titles: Vec<&Title> = titles.into_values().collect();
    let translations = translated(&call.app, work, (&titles, asked)).await?;
    Ok(Looked {
        entries,
        names,
        translations,
    })
}

impl Looked {
    /// The line of a row. None when its entry went between the two reads.
    fn line(&self, row: Logged, account: &Account) -> Option<Line> {
        let entry = self.entries.get(&row.item_id)?;
        let name = episode_of(&row, entry).and_then(|key| self.names.get(&key).cloned());
        let translated = self.translations.get(&entry.title.id);
        Some(Line {
            r#type: row.kind,
            item_id: entry.id,
            title_id: entry.title.id,
            media_type: entry.title.kind.stored(),
            title: translated.unwrap_or(&entry.title.title).clone(),
            poster_url: poster_of(entry, account.premium_until),
            watched_at: row.watched_at,
            utc_offset_minutes: row.utc_offset_minutes,
            date_origin: row.date_origin,
            screen: row.screen,
            provider_id: row.provider_id,
            rating: row.rating,
            season: row.season,
            episode: row.episode,
            episode_name: name.flatten(),
        })
    }
}

/// `GET /diary`
pub async fn list(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let wishes = Wishes::read(&mut query, &account);
    query.finish()?;
    let days = wishes.days;
    if days
        .since
        .zip(days.until)
        .is_some_and(|(since, until)| since > until)
    {
        return Err(unprocessable("`from` must not be after `to`"));
    }
    let rows = work.diary(days, wishes.page).await?;
    let asked = wishes.language.as_deref();
    let looked = look_up(&call, (&mut work, &account), (&rows, asked)).await?;
    let lines: Vec<Line> = rows
        .into_iter()
        .filter_map(|row| looked.line(row, &account))
        .collect();
    json(StatusCode::OK, &lines)
}
