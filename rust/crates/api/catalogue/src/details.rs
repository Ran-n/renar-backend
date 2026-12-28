/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:56.788954
+ Revised: 	2026/12/28 02:00:23.668960
*/

//! A title's page.

mod show;

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, join_ahead, json, patiently};
use renar_api_titles::{Fetch, Trouble, Wanted, answer};
use renar_model_titles::fields::cut;
use renar_model_titles::{BACKDROP_BASE, Book, Kind, POSTER_BASE, title_url};
use renar_platform_database::{Account, Failure, Title};
use serde::Serialize;

use crate::answers::{ResultOut, own_posters, result_out};
use crate::asking::{NOT_FOUND, asker, language, number, title};
use crate::entry::{Key, Listed, picture, see};
use crate::read::{self, Entry, Read};
use show::{Season, show};

const LONGEST_OVERVIEW: usize = 1000;
const LONGEST_TAGLINE: usize = 500;
const LONGEST_TITLE: usize = 300;

/// What a page has beside what a list has. A film and a book have no episodes, and a book little
/// else either. The order of the fields is part of the contract.
#[derive(Debug, Default, Serialize)]
pub struct Extra {
    original_title: Option<String>,
    runtime_minutes: Option<i64>,
    total_episodes: Option<i64>,
    total_seasons: Option<i64>,
    genres: Vec<String>,
    backdrop_url: Option<String>,
    tagline: Option<String>,
    show_status: Option<String>,
    last_air_year: Option<i32>,
    seasons: Option<Vec<Season>>,
    release_date: Option<String>,
}

/// A title's page.
#[derive(Debug, Serialize)]
pub struct DetailsOut {
    #[serde(flatten)]
    title: ResultOut,
    #[serde(flatten)]
    extra: Extra,
}

fn cut_text(entry: &Entry, (name, most): (&str, usize)) -> Read<Option<String>> {
    Ok(read::text(entry, name)?.map(|text| cut(text, most)))
}

fn genres(entry: &Entry) -> Read<Vec<String>> {
    let genres = read::entries(entry, ("genres", usize::MAX))?;
    let name = |genre: &Entry| read::required_text(genre, "name");
    genres.into_iter().map(name).collect()
}

/// A film's or series' page as the catalogue has it. `usual` is its stored name, for an answer
/// without one.
fn screen(entry: &Entry, (kind, id, usual): (Kind, i32, &str)) -> Read<(Listed, Extra)> {
    let title = read::either(entry, ["title", "name"])?;
    let original = read::either(entry, ["original_title", "original_name"])?;
    let date = read::either(entry, ["release_date", "first_air_date"])?;
    let listed = Listed {
        key: Key::Screen(id),
        title: title.map_or_else(|| usual.to_owned(), |title| cut(title, LONGEST_TITLE)),
        year: date.and_then(read::year),
        poster_url: picture(entry, (POSTER_BASE, "poster_path"))?,
        overview: cut_text(entry, ("overview", LONGEST_OVERVIEW))?,
        authors: Vec::new(),
        page_count: None,
        votes: read::votes(entry),
    };
    let extra = Extra {
        original_title: original.map(|title| cut(title, LONGEST_TITLE)),
        genres: genres(entry)?,
        backdrop_url: picture(entry, (BACKDROP_BASE, "backdrop_path"))?,
        tagline: cut_text(entry, ("tagline", LONGEST_TAGLINE))?,
        release_date: date.map(str::to_owned),
        ..if kind == Kind::Film {
            Extra {
                runtime_minutes: read::whole(entry, "runtime")?.filter(|minutes| *minutes != 0),
                ..Extra::default()
            }
        } else {
            show(entry)?
        }
    };
    Ok((listed, extra))
}

fn book_page(book: Book) -> (Listed, Extra) {
    let extra = Extra {
        genres: book.genres.clone(),
        ..Extra::default()
    };
    (book.into(), extra)
}

/// The page of a title. It counts as seen again. A book that the catalogue joined to another
/// answers as that one, and its title here is joined to that one's too.
async fn page(
    app: &App,
    account: &Account,
    (title, (mut listed, mut extra)): (&Title, (Listed, Extra)),
) -> Result<DetailsOut, ApiError> {
    let mut work = app.database.begin().await?;
    let seen = see(&mut work, (title.kind, std::slice::from_ref(&listed))).await?;
    let id = seen.get(&listed.key).copied().unwrap_or(title.id);
    let numbers: Vec<i32> = listed.number().into_iter().collect();
    let own = own_posters(&mut work, account, (title.kind, &numbers)).await?;
    // A film or series takes its name with its facts. Whoever brought a book in while its catalogue
    // was silent named it.
    if let Key::Book(work_id) = &listed.key {
        work.name_title(id, &cut(&listed.title, LONGEST_TITLE))
            .await?;
        // The id stands in for a name the catalogue lacks: the stored one says more.
        if listed.title == *work_id {
            listed.title.clone_from(&title.title);
        }
    }
    work.commit().await?;
    if title.kind == Kind::Book && id != title.id {
        join(app, (title.id, id)).await?;
    }
    extra.backdrop_url = extra.backdrop_url.map(|_| title_url(id, "backdrop"));
    Ok(DetailsOut {
        title: result_out(listed, (id, title.kind), &own),
        extra,
    })
}

/// Joins a book to the one its work was joined to. When the rows of the two don't allow it they
/// stay apart: the page is answered all the same. Nor does it wait when many have the book or
/// somebody is at it: the two are joined after the answer then.
async fn join(app: &App, pair: (i32, i32)) -> Result<(), ApiError> {
    if app.database.fits_one_step(pair.0).await? {
        match join_rest(app, pair).await {
            Err(failure) if failure.gave_way() => {}
            done => return Ok(done?),
        }
    }
    let app = app.clone();
    app.clone().later(async move {
        if let Err(failure) = join_in_steps(&app, pair).await {
            app.database.heal(&failure);
            // The next page of it goes on.
            let (gone, kept) = pair;
            tracing::error!("title {gone} can't be joined to title {kept} now: {failure}");
        }
    });
    Ok(())
}

async fn join_in_steps(app: &App, pair: (i32, i32)) -> Result<(), Failure> {
    join_ahead(app, pair).await?;
    patiently(|| join_rest(app, pair)).await
}

/// Joins the two once few entries are left on the one that goes.
async fn join_rest(app: &App, (gone, kept): (i32, i32)) -> Result<(), Failure> {
    let mut work = app.database.begin_giving_way().await?;
    match work.merge_titles(gone, kept).await {
        Ok(pictures) => {
            work.commit().await?;
            app.drop_pictures(pictures).await;
        }
        Err(failure) if failure.is_conflict() => {
            tracing::warn!("title {gone} stays apart from title {kept}: {failure}");
        }
        Err(failure) => return Err(failure),
    }
    Ok(())
}

/// The page of a book whose record was just read.
pub async fn page_of_book(
    app: &App,
    account: &Account,
    (title, book): (&Title, Book),
) -> Result<DetailsOut, ApiError> {
    page(app, account, (title, book_page(book))).await
}

/// What the catalogue says of a title in a language.
pub async fn facts(app: &App, title: &Title, language: &str) -> Result<(Listed, Extra), ApiError> {
    if title.kind == Kind::Book {
        let work_id = title.work_id.as_deref().ok_or(NOT_FOUND)?;
        let book = app.catalogues.open_library.work(work_id, language).await;
        return Ok(book_page(book.map_err(Trouble::from)?));
    }
    let number = title.tmdb_id.ok_or(NOT_FOUND)?;
    let fetch = Fetch {
        language,
        ..Fetch::english(Wanted::Details)
    };
    let told = answer(app, (title.kind, number), &fetch).await?;
    Ok(screen(&told, (title.kind, number, &title.title))?)
}

/// `GET /catalog/{title_id}`
pub async fn details(call: Call) -> Answer {
    let account = asker(&call).await?;
    let (mut path, mut query) = (call.path(), call.query());
    let id = number(&mut path, "title_id", 1);
    let language = language(&mut query);
    renar_api_shared::Fields::finish_all([path, query])?;
    let app = &call.app;
    let title = title(app, id).await?;
    let known = facts(app, &title, &language).await?;
    json(StatusCode::OK, &page(app, &account, (&title, known)).await?)
}
