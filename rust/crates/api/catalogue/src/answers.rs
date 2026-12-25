/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:56.471738
+ Revised: 	2026/12/25 16:38:28.625060
*/

//! Titles in an answer.

use std::collections::HashMap;

use renar_api_shared::{ApiError, App};
use renar_model_titles::fields::cut;
use renar_model_titles::{Author, Kind, title_url};
use renar_platform_database::{Account, Title, Work};
use serde::Serialize;

use crate::entry::{Key, Listed, see};

const LONGEST_OVERVIEW: usize = 300;

/// An author.
#[derive(Debug, Serialize)]
pub struct AuthorOut {
    name: String,
}

/// A title of a list. The order of its fields is part of the contract.
#[derive(Debug, Serialize)]
pub struct ResultOut {
    pub id: i32,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub title: String,
    pub year: Option<i32>,
    pub poster_url: Option<String>,
    pub overview: Option<String>,
    pub authors: Vec<AuthorOut>,
    pub page_count: Option<i32>,
    pub vote_average: Option<i64>,
    pub vote_count: i64,
}

fn authors(authors: Vec<Author>) -> Vec<AuthorOut> {
    let author = |Author { name, .. }| AuthorOut { name };
    authors.into_iter().map(author).collect()
}

/// A premium member's own pictures of these films or series. They show in that member's answers
/// only.
pub async fn own_posters(
    work: &mut Work,
    account: &Account,
    (kind, numbers): (Kind, &[i32]),
) -> Result<HashMap<i32, String>, ApiError> {
    let is_premium = account.is_premium(chrono::Utc::now());
    if !is_premium || numbers.is_empty() || kind == Kind::Book {
        return Ok(HashMap::new());
    }
    let own = work.own_posters(account.id, (kind, numbers)).await?;
    let address = |(number, hash)| (number, format!("/images/{hash}"));
    Ok(own.into_iter().map(address).collect())
}

/// A listed title as an answer has it.
pub fn result_out(
    listed: Listed,
    (id, kind): (i32, Kind),
    own: &HashMap<i32, String>,
) -> ResultOut {
    let own = match &listed.key {
        Key::Screen(number) => own.get(number).cloned(),
        Key::Book(_) => None,
    };
    let shared = || listed.poster_url.as_ref().map(|_| title_url(id, "poster"));
    ResultOut {
        id,
        kind: kind.name(),
        poster_url: own.or_else(shared),
        title: listed.title,
        year: listed.year,
        overview: listed.overview,
        authors: authors(listed.authors),
        page_count: listed.page_count,
        vote_average: listed.votes.0,
        vote_count: listed.votes.1,
    }
}

/// What a catalogue listed. Each gets a number here; one without a usable name is left out.
pub async fn listed(
    app: &App,
    account: &Account,
    (kind, listed): (Kind, Vec<Listed>),
) -> Result<Vec<ResultOut>, ApiError> {
    let mut work = app.database.begin().await?;
    let ids = see(&mut work, (kind, &listed)).await?;
    let numbers: Vec<i32> = listed.iter().filter_map(Listed::number).collect();
    let own = own_posters(&mut work, account, (kind, &numbers)).await?;
    work.commit().await?;
    let out = |one: Listed| {
        let id = *ids.get(&one.key)?;
        Some(result_out(one, (id, kind), &own))
    };
    Ok(listed.into_iter().filter_map(out).collect())
}

/// Titles that are stored, for when the catalogue is down.
pub async fn stored(
    mut work: Work,
    account: &Account,
    (kind, titles): (Kind, Vec<Title>),
) -> Result<Vec<ResultOut>, ApiError> {
    let numbers: Vec<i32> = titles.iter().filter_map(|title| title.tmdb_id).collect();
    let own = own_posters(&mut work, account, (kind, &numbers)).await?;
    let out = |title: Title| {
        let overview = title.overview.unwrap_or_default();
        let poster_url = title.poster_url.filter(|poster| !poster.is_empty());
        let listed = Listed {
            key: Key::Screen(title.tmdb_id.unwrap_or_default()),
            title: title.title,
            year: title.year,
            poster_url,
            overview: Some(cut(&overview, LONGEST_OVERVIEW)),
            authors: Vec::new(),
            page_count: title.page_count,
            votes: (None, 0),
        };
        result_out(listed, (title.id, kind), &own)
    };
    Ok(titles.into_iter().map(out).collect())
}
