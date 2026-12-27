/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.970086
+ Revised: 	2026/12/27 23:59:15.973411
*/

//! The title that is added.

use std::time::Instant;

use renar_api_shared::{ApiError, App};
use renar_api_titles::{NamedTitle, book_title, details_in_time, read_book, store_details};
use renar_model_titles::{Author, Kind};
use renar_platform_database::{Account, Title, TitleSpec};

use super::HAS_IT;
use super::wanted::Wanted;

/// The title whose number the request gives. None when it gives only a name.
pub async fn named(app: &App, wanted: &Wanted) -> Result<Option<Title>, ApiError> {
    let by_number = NamedTitle {
        id: wanted.title_id,
        kind: Some(wanted.kind),
        name: None,
    };
    match wanted.title_id {
        Some(_) => by_number.find(app).await,
        None => Ok(None),
    }
}

fn spec(wanted: &Wanted, named: Option<&Title>) -> TitleSpec {
    let author = |name: &String| Author {
        name: name.clone(),
        open_library_id: None,
    };
    let name = wanted.title.clone();
    let is_book = wanted.kind == Kind::Book;
    TitleSpec {
        kind: wanted.kind,
        work_id: named.and_then(|title| title.work_id.clone()),
        title: name
            .or_else(|| Some(named?.title.clone()))
            .unwrap_or_default(),
        year: wanted.year,
        poster_url: wanted.poster_url.clone(),
        runtime_minutes: wanted.runtime_minutes.filter(|_| !is_book),
        total_episodes: wanted.total_episodes.filter(|_| !is_book),
        page_count: wanted.page_count.filter(|_| is_book),
        genres: wanted.genres.clone(),
        authors: wanted.authors.iter().map(author).collect(),
        ..TitleSpec::default()
    }
}

/// The title, made or given what it lacks. A book takes that from its catalogue; a film or series
/// takes what the app sends, and then its catalogue's details if there are any to be had until then.
///
/// # Errors
///
/// When the book catalogue has no such book, the title is gone, or the account has it already.
/// Nothing is written then.
pub async fn title_to_add(
    (app, until): (&App, Instant),
    account: &Account,
    (wanted, named): (&Wanted, Option<Title>),
) -> Result<Title, ApiError> {
    let spec = spec(wanted, named.as_ref());
    let is_book = wanted.kind == Kind::Book;
    let book = if is_book {
        read_book(app, &spec).await?
    } else {
        None
    };
    let number = named.as_ref().and_then(|title| title.tmdb_id);
    let details = match number.filter(|_| !is_book) {
        Some(number) => details_in_time(app, (wanted.kind, number), until).await,
        None => None,
    };
    let mut work = app.database.begin().await?;
    let title = match named {
        _ if is_book => book_title(&mut work, (&spec, book.as_ref())).await?,
        Some(named) => {
            let held = renar_api_titles::hold_title(&mut work, named.id).await?;
            work.fill_title(&held, &spec).await?;
            held
        }
        None => work.find_or_create_title(&spec).await?,
    };
    if let Some(details) = &details {
        store_details(&mut work, &title, details).await?;
    }
    if work.entry_of(account.id, title.id).await?.is_some() {
        return Err(HAS_IT);
    }
    work.mark_seen(title.id).await?;
    let title = work.title(title.id).await?.unwrap_or(title);
    work.commit().await?;
    Ok(title)
}
