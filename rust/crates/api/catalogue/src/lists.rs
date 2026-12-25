/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.415417
+ Revised: 	2026/12/25 16:38:30.340719
*/

//! Searching, and the lists of what is popular.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, Fields, Text, json};
use renar_api_titles::{Trouble, locale};
use renar_model_auth::strip;
use renar_model_titles::{Book, Kind};
use renar_outside_open_library::Period;
use renar_outside_tmdb::TmdbError;
use renar_platform_database::Account;

use crate::answers::{ResultOut, listed, stored};
use crate::asking::{KIND, asker, language};
use crate::entry::{Listed, screens};

const MOST_FOUND: usize = 10;
const MOST_LISTED: usize = 20;
const LONGEST_SEARCH: usize = 200;
/// How a problem names the rule of a search: more than spaces.
const SEARCH_PATTERN: &str = r"^\s*\S[\s\S]*$";

/// Which list, for films and series.
#[derive(Clone, Copy)]
enum List {
    Trending,
    Popular,
}

fn has_more_than_spaces(text: &str) -> bool {
    text.chars().any(|char| !char.is_whitespace())
}

/// Books as an answer has them.
async fn books(app: &App, account: &Account, books: Vec<Book>) -> Answer {
    let books = books.into_iter().map(Listed::from).collect();
    let books = listed(app, account, (Kind::Book, books)).await?;
    json(StatusCode::OK, &books)
}

/// The film catalogue's answer; none when it is down, which is then logged. A catalogue that
/// answers that there is no such list isn't down.
async fn screens_at(
    app: &App,
    (path, query): (&str, &[(&str, &str)]),
    most: usize,
) -> Result<Option<Vec<Listed>>, ApiError> {
    match app.catalogues.tmdb.get(path, query).await {
        Ok(answer) => Ok(Some(screens(&answer, most)?)),
        Err(TmdbError::NotFound) => Err(Trouble::from(TmdbError::NotFound).into()),
        Err(error) => {
            tracing::warn!("{error}: {path} is answered from the stored titles");
            Ok(None)
        }
    }
}

/// `GET /catalog/search`
pub async fn search(call: Call) -> Answer {
    let account = asker(&call).await?;
    let mut query = call.query();
    let rule = Text::any()
        .long(1, LONGEST_SEARCH)
        .like(SEARCH_PATTERN, has_more_than_spaces);
    let text = query.required("q", &rule);
    let kind = query.required("type", &KIND);
    let language = language(&mut query);
    query.finish()?;
    let app = &call.app;
    let Some(at) = kind.at_tmdb() else {
        let found = app.catalogues.open_library.search(strip(&text), &language);
        return books(app, &account, found.await.map_err(Trouble::from)?).await;
    };
    let mut asked = vec![("query", text.as_str()), ("include_adult", "false")];
    asked.extend(locale(&language).map(|locale| ("language", locale)));
    let path = format!("/search/{at}");
    let found: Vec<ResultOut> =
        if let Some(found) = screens_at(app, (&path, &asked), MOST_FOUND).await? {
            listed(app, &account, (kind, found)).await?
        } else {
            let mut work = app.database.begin().await?;
            let most = i64::try_from(MOST_FOUND).unwrap_or(i64::MAX);
            let titles = work.search_titles(kind, (&text, most)).await?;
            stored(work, &account, (kind, titles)).await?
        };
    json(StatusCode::OK, &found)
}

fn list_query(mut query: Fields) -> Result<(Kind, String), ApiError> {
    let kind = query.required("type", &KIND);
    let language = language(&mut query);
    query.finish()?;
    Ok((kind, language))
}

async fn list(call: Call, list: List) -> Answer {
    let account = asker(&call).await?;
    let (kind, language) = list_query(call.query())?;
    let app = &call.app;
    let Some(at) = kind.at_tmdb() else {
        let period = match list {
            List::Trending => Period::Day,
            List::Popular => Period::Year,
        };
        let found = app.catalogues.open_library.trending(period).await;
        return books(app, &account, found.map_err(Trouble::from)?).await;
    };
    let path = match list {
        List::Trending => format!("/trending/{at}/week"),
        List::Popular => format!("/{at}/popular"),
    };
    let locale: Vec<(&str, &str)> = locale(&language)
        .map(|name| ("language", name))
        .into_iter()
        .collect();
    let found = if let Some(found) = screens_at(app, (&path, &locale), MOST_LISTED).await? {
        listed(app, &account, (kind, found)).await?
    } else {
        let mut work = app.database.begin().await?;
        let most = i64::try_from(MOST_LISTED).unwrap_or(i64::MAX);
        let titles = work.popular_titles(kind, most).await?;
        stored(work, &account, (kind, titles)).await?
    };
    json(StatusCode::OK, &found)
}

/// `GET /catalog/trending`
pub async fn trending(call: Call) -> Answer {
    list(call, List::Trending).await
}

/// `GET /catalog/popular`: the book catalogue has no such list, so what was read most in a year
/// stands for it.
pub async fn popular(call: Call) -> Answer {
    list(call, List::Popular).await
}
