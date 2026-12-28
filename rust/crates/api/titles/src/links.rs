/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.729800
+ Revised: 	2026/12/28 13:19:16.461386
*/

//! Asking Wikidata which films and series are based on which books, and keeping the answer.
//!
//! The titles at the other end are made as needed: a film or series from the film catalogue, a
//! book from the book catalogue. One that its catalogue doesn't know is left out.

use chrono::{TimeDelta, Utc};
use renar_api_shared::App;
use renar_model_titles::fields::{fitting, text, text_cut};
use renar_model_titles::{Book, Closeness, Kind, POSTER_BASE};
use renar_outside_open_library::OpenLibraryError;
use renar_outside_tmdb::{Payload, TmdbError};
use renar_outside_wikidata::is_item;
use renar_platform_database::{Failure, Identity, Link, Title, TitleSpec, Work};

use crate::Trouble;
use crate::books::title_of_book;

const AGAIN_AFTER: TimeDelta = TimeDelta::days(30);
/// How many titles a request may make: a new book costs two questions and a new film one, so a
/// first look at a book with two hundred films would take minutes.
pub const NEW_AT_ONCE: usize = 5;
const LONGEST_TITLE: usize = 300;
const LONGEST_POSTER: usize = 500;
/// The first years a date can have with four digits.
const YEAR_DIGITS: usize = 4;

/// Whether the links of a title were never asked for or are a month old.
#[must_use]
pub fn are_stale(title: &Title) -> bool {
    let checked = title.adaptations_checked_at;
    checked.is_none_or(|checked| checked < Utc::now() - AGAIN_AFTER)
}

/// The key of the title at the other end.
#[derive(Clone)]
enum Key {
    Screen(Kind, i32),
    Book(String),
}

/// What it takes to have that title.
enum End {
    Stored(i32),
    Screen(TitleSpec),
    Book(Book),
}

/// What Wikidata says of a title.
struct Told {
    links: Vec<(Key, Closeness)>,
    /// There are more than an answer holds: a stored link that isn't named may still be there.
    is_cut: bool,
    /// What it calls the title, if that is news.
    item: Option<String>,
}

fn year(date: &str) -> Option<i32> {
    let start = date.get(..YEAR_DIGITS)?;
    let is_year = start.bytes().all(|byte| byte.is_ascii_digit());
    start.parse().ok().filter(|_| is_year)
}

fn spec_of_screen((kind, number): (Kind, i32), details: &Payload) -> Option<TitleSpec> {
    let name = |field| text_cut(details.get(field), LONGEST_TITLE);
    let title = name("title").or_else(|| name("name"))?;
    let date = text(details.get("release_date")).or_else(|| text(details.get("first_air_date")));
    let poster = text(details.get("poster_path")).map(|path| format!("{POSTER_BASE}{path}"));
    Some(TitleSpec {
        kind,
        tmdb_id: Some(number),
        title,
        year: date.and_then(year),
        poster_url: poster.and_then(|poster| fitting(poster, LONGEST_POSTER)),
        ..TitleSpec::default()
    })
}

/// An answer about a film or series; none when the catalogue doesn't know it.
async fn details(
    app: &App,
    (kind, number): (Kind, i32),
    part: &str,
) -> Result<Option<Payload>, TmdbError> {
    let Some(at) = kind.at_tmdb() else {
        return Ok(None);
    };
    let path = format!("/{at}/{number}{part}");
    match app.catalogues.tmdb.get(&path, &[]).await {
        Ok(details) => Ok(Some(details)),
        Err(TmdbError::NotFound) => {
            tracing::info!("the film catalogue has no {at} {number}, which Wikidata names");
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

async fn make(app: &App, key: &Key) -> Result<Option<End>, Trouble> {
    Ok(match key {
        Key::Screen(kind, number) => {
            let details = details(app, (*kind, *number), "").await?;
            details
                .and_then(|details| spec_of_screen((*kind, *number), &details))
                .map(End::Screen)
        }
        Key::Book(id) => match app.catalogues.open_library.work(id, "en").await {
            Ok(book) => Some(End::Book(book)),
            Err(OpenLibraryError::NotFound) => {
                tracing::info!("Open Library has no work {id}, which Wikidata names");
                None
            }
            Err(error) => return Err(error.into()),
        },
    })
}

async fn stored(work: &mut Work, key: &Key) -> Result<Option<i32>, Failure> {
    let found = match key {
        Key::Screen(kind, number) => work.find_title(*kind, Identity::Tmdb(*number)).await?,
        Key::Book(id) => work.find_title(Kind::Book, Identity::Work(id)).await?,
    };
    Ok(found.map(|title| title.id))
}

/// What the catalogue calls a film or series at Wikidata: as stored, or asked now.
async fn item_of(app: &App, screen: &Title) -> Result<Option<(String, bool)>, Trouble> {
    if let Some(item) = screen.wikidata_id.clone().filter(|item| is_item(item)) {
        return Ok(Some((item, false)));
    }
    let Some(number) = screen.tmdb_id else {
        return Ok(None);
    };
    let ids = details(app, (screen.kind, number), "/external_ids").await?;
    let item = ids
        .as_ref()
        .and_then(|ids| ids.get("wikidata_id")?.as_str());
    Ok(item
        .filter(|item| is_item(item))
        .map(|item| (item.to_owned(), true)))
}

async fn ask(app: &App, title: &Title) -> Result<Told, Trouble> {
    let wikidata = &app.catalogues.wikidata;
    if title.kind == Kind::Book {
        let id = title.work_id.as_deref().unwrap_or_default();
        let links = wikidata.screens_of_book(id).await?;
        let key = |((kind, number), link)| (Key::Screen(kind, number), link);
        return Ok(Told {
            links: links.found.into_iter().map(key).collect(),
            is_cut: links.is_cut,
            item: None,
        });
    }
    let Some((item, is_new)) = item_of(app, title).await? else {
        return Ok(Told {
            links: Vec::new(),
            is_cut: false,
            item: None,
        });
    };
    let links = wikidata.books_of_screen(&item).await?;
    let key = |(id, link)| (Key::Book(id), link);
    Ok(Told {
        links: links.found.into_iter().map(key).collect(),
        is_cut: links.is_cut,
        item: is_new.then_some(item),
    })
}

/// The titles at the other ends, those that are stored first, and whether `most_new` left some of
/// the others out.
async fn ends(
    app: &App,
    (links, most_new): (Vec<(Key, Closeness)>, usize),
) -> Result<(Vec<(End, Closeness)>, bool), Trouble> {
    let (mut found, mut unknown) = (Vec::new(), Vec::new());
    let mut work = app.database.begin().await?;
    for (key, link) in links {
        match stored(&mut work, &key).await? {
            Some(id) => found.push((End::Stored(id), link)),
            None => unknown.push((key, link)),
        }
    }
    drop(work);
    let is_all = unknown.len() <= most_new;
    for (key, link) in unknown.into_iter().take(most_new) {
        found.extend(make(app, &key).await?.map(|end| (end, link)));
    }
    Ok((found, is_all))
}

/// The title at the other end, made if nobody has it. In a transaction of its own: it comes with its number
/// only here, and whoever holds several titles takes them by number.
async fn title_at(app: &App, end: End) -> Result<i32, Failure> {
    if let End::Stored(id) = end {
        return Ok(id);
    }
    let mut work = app.database.begin().await?;
    let id = match end {
        End::Stored(id) => id,
        End::Screen(spec) => work.find_or_create_title(&spec).await?.id,
        End::Book(book) => title_of_book(&mut work, &book).await?.id,
    };
    work.commit().await?;
    Ok(id)
}

/// Asks Wikidata about a title and keeps the answer, making at most `most_new` titles. Whether
/// that was all of it; else the title still counts as not asked about.
///
/// # Errors
///
/// When a catalogue gives no answer, which changes nothing, or the title is deleted meanwhile. The titles
/// that were made for it stay then, until the clean-up of those that nobody has.
pub async fn refresh_links(app: &App, title: &Title, most_new: usize) -> Result<bool, Trouble> {
    let told = ask(app, title).await?;
    let (ends, is_all) = ends(app, (told.links, most_new)).await?;
    let mut links: Vec<Link> = Vec::with_capacity(ends.len());
    for (end, link) in ends {
        links.push((title_at(app, end).await?, link));
    }
    let mut work = app.database.begin().await?;
    let is_stored = work.store_links(title, (&links, !told.is_cut)).await?;
    let is_whole = is_stored.ok_or(Trouble::Gone)? && is_all;
    if let Some(item) = &told.item {
        work.set_item(title.id, item).await?;
    }
    if is_whole {
        work.mark_checked(title.id, Utc::now()).await?;
    }
    work.commit().await?;
    Ok(is_whole)
}
