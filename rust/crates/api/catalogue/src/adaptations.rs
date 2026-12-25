/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:56.375451
+ Revised: 	2026/12/25 16:38:28.547704
*/

//! The films and series based on a book, or the books a film or series is based on.
//!
//! The first look at a title asks Wikidata and waits. After that the stored links are given, and
//! when they are a month old they are asked for again once the answer is out.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, json};
use renar_api_titles::{NEW_AT_ONCE, are_stale, refresh_links};
use renar_model_titles::title_url;
use renar_platform_database::{Linked, Title};
use serde::Serialize;

use crate::asking::{NOT_FOUND, asker, number, title};

/// How many titles may wait to be asked about. One past that waits for a later look, so a crowd
/// can't pile up work.
const MOST_WAITING: usize = 64;
/// A place is given back when its work is done. If that never ran, after this long.
const LONGEST_WAIT: Duration = Duration::from_mins(15);

/// The titles that wait to be asked about, and since when.
#[derive(Default)]
struct Waiting(Mutex<HashMap<i32, Instant>>);

impl Waiting {
    /// Takes a place for a title; false when it has one or there is none left.
    fn enter(&self, title: i32) -> bool {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.retain(|_, since| since.elapsed() < LONGEST_WAIT);
        if waiting.contains_key(&title) {
            return false;
        }
        if waiting.len() >= MOST_WAITING {
            tracing::info!("title {title} is asked about on a later look: too many wait");
            return false;
        }
        waiting.insert(title, Instant::now());
        true
    }

    fn leave(&self, title: i32) {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.remove(&title);
    }
}

/// A linked title. The order of the fields is part of the contract.
#[derive(Debug, Serialize)]
struct LinkedOut {
    id: i32,
    #[serde(rename = "type")]
    kind: &'static str,
    title: String,
    year: Option<i32>,
    poster_url: Option<String>,
    #[serde(rename = "match")]
    closeness: String,
    in_library: bool,
}

impl From<Linked> for LinkedOut {
    fn from(linked: Linked) -> Self {
        Self {
            id: linked.id,
            kind: linked.kind.name(),
            title: linked.title,
            year: linked.year,
            poster_url: linked.has_poster.then(|| title_url(linked.id, "poster")),
            closeness: linked.closeness,
            in_library: linked.in_library,
        }
    }
}

/// Asks about a title that may have been asked about, or deleted, while it waited.
async fn refresh(app: &App, id: i32) -> Result<(), ApiError> {
    let title = app.database.begin().await?.title(id).await?;
    let Some(title) = title.filter(are_stale) else {
        return Ok(());
    };
    match refresh_links(app, &title, usize::MAX).await {
        Ok(_) => Ok(()),
        Err(trouble) => trouble.pass_over(&format!("the links of title {id}")),
    }
}

fn refresh_later(app: &App, id: i32) {
    let waiting: Arc<Waiting> = app.memory();
    if !waiting.enter(id) {
        return;
    }
    let later = app.clone();
    app.later(async move {
        if let Err(error) = refresh(&later, id).await {
            tracing::error!("the links of title {id} can't be kept: {error:?}");
        }
        waiting.leave(id);
    });
}

/// Makes sure that a title was asked about at least once.
async fn look(app: &App, title: &Title) -> Result<(), ApiError> {
    let is_known = title.adaptations_checked_at.is_some();
    let is_whole = is_known || refresh_links(app, title, NEW_AT_ONCE).await?;
    if !is_whole || (is_known && are_stale(title)) {
        refresh_later(app, title.id);
    }
    Ok(())
}

/// `GET /catalog/{title_id}/adaptations`
pub async fn adaptations(call: Call) -> Answer {
    let account = asker(&call).await?;
    let mut path = call.path();
    let id = number(&mut path, "title_id", 1);
    path.finish()?;
    let title = title(&call.app, id).await?;
    if title.tmdb_id.is_none() && title.work_id.is_none() {
        return Err(NOT_FOUND);
    }
    look(&call.app, &title).await?;
    let mut work = call.app.database.begin().await?;
    let linked = work.linked_titles(&title, account.id).await?;
    let linked: Vec<LinkedOut> = linked.into_iter().map(LinkedOut::from).collect();
    json(StatusCode::OK, &linked)
}

#[cfg(test)]
mod tests {
    use super::{MOST_WAITING, Waiting};

    #[test]
    fn a_title_waits_once_and_only_so_many_do() {
        let waiting = Waiting::default();
        assert!(waiting.enter(0));
        assert!(!waiting.enter(0));
        let entered = (1..).take(MOST_WAITING).filter(|id| waiting.enter(*id));
        assert_eq!(entered.count(), MOST_WAITING - 1);
        waiting.leave(0);
        assert!(waiting.enter(0));
    }
}
