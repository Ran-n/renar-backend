/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.118187
+ Revised: 	2026/12/28 08:29:09.856152
*/

//! The film catalogue's answers about a title, kept in the database.
//!
//! A copy that is young enough is given without asking. An older one is asked for again, and still
//! given when the catalogue is down. Only what is about a title that is stored is kept.

use std::sync::Arc;

use chrono::{DateTime, TimeDelta, Utc};
use renar_api_shared::App;
use renar_model_titles::Kind;
use renar_outside_tmdb::{DETAILS_EXTRAS, Payload, TmdbError};
use renar_platform_database::{CacheSlot, Identity, NO_SEASON, Stored};
use serde_json::Value;

use crate::Trouble;
use crate::details::store_details_in;

/// What is asked about a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// Its details.
    Details,
    /// Who made it and plays in it.
    Credits,
    /// A season's episodes.
    Season(i32),
}

/// An answer that is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fetch<'a> {
    /// What is asked.
    pub wanted: Wanted,
    /// In which of the app's languages.
    pub language: &'a str,
    /// A copy from before this moment won't do: whoever asks knows that things changed since.
    pub newer_than: Option<DateTime<Utc>>,
}

impl Fetch<'static> {
    /// In English, however old a copy may be.
    #[must_use]
    pub const fn english(wanted: Wanted) -> Self {
        Self {
            wanted,
            language: "en",
            newer_than: None,
        }
    }
}

/// The catalogue's name of a language, where it has it. Others get its usual one.
#[must_use]
pub fn locale(language: &str) -> Option<&'static str> {
    match language {
        "gl" => Some("gl-ES"),
        "pt" => Some("pt-PT"),
        "es" => Some("es-ES"),
        _ => None,
    }
}

impl<'a> Fetch<'a> {
    pub(crate) const fn slot(&self) -> CacheSlot<'a> {
        let (kind, season) = match self.wanted {
            Wanted::Details => ("details", NO_SEASON),
            Wanted::Credits => ("credits", NO_SEASON),
            Wanted::Season(season) => ("season", season),
        };
        CacheSlot {
            kind,
            season,
            language: self.language,
        }
    }

    fn path(&self, (kind, number): (Kind, i32)) -> Result<String, TmdbError> {
        // The film catalogue has no books.
        let kind = kind.at_tmdb().ok_or(TmdbError::NotFound)?;
        Ok(match self.wanted {
            Wanted::Details => format!("/{kind}/{number}"),
            Wanted::Credits => format!("/{kind}/{number}/credits"),
            Wanted::Season(season) => format!("/{kind}/{number}/season/{season}"),
        })
    }

    pub(crate) async fn ask(&self, app: &App, title: (Kind, i32)) -> Result<Payload, TmdbError> {
        let path = self.path(title)?;
        let mut query = Vec::new();
        query.extend(locale(self.language).map(|locale| ("language", locale)));
        if self.wanted == Wanted::Details {
            query.push(("append_to_response", DETAILS_EXTRAS));
        }
        let tmdb = &app.catalogues.tmdb;
        match self.newer_than {
            Some(_) => tmdb.get_anew(&path, &query).await,
            None => tmdb.get(&path, &query).await,
        }
    }

    fn is_served_by(&self, app: &App, copy: &Stored) -> bool {
        let hours = i64::from(app.site().tmdb_db_cache_hours);
        let is_fresh = Utc::now() - copy.fetched_at < TimeDelta::hours(hours);
        is_fresh && self.newer_than.is_none_or(|since| copy.fetched_at >= since)
    }
}

/// The stored title and its copy of an answer.
async fn copy_of(
    app: &App,
    (kind, number): (Kind, i32),
    fetch: &Fetch<'_>,
) -> Result<(Option<i32>, Option<Stored>), Trouble> {
    let mut work = app.database.begin().await?;
    let title = work.find_title(kind, Identity::Tmdb(number)).await?;
    let Some(title) = title else {
        return Ok((None, None));
    };
    Ok((
        Some(title.id),
        work.stored_answer(title.id, fetch.slot()).await?,
    ))
}

/// Whether [`answer`] would ask nobody.
///
/// # Errors
///
/// When the database fails.
pub async fn is_kept(app: &App, title: (Kind, i32), fetch: &Fetch<'_>) -> Result<bool, Trouble> {
    let (_, copy) = copy_of(app, title, fetch).await?;
    Ok(copy.is_some_and(|copy| fetch.is_served_by(app, &copy)))
}

/// An answer of the catalogue's.
pub(crate) struct Told {
    /// It.
    pub payload: Payload,
    /// Whether it is a copy that is given only because the catalogue is silent: what it lacks may be
    /// there by now.
    pub is_old: bool,
}

impl Told {
    const fn now(payload: Payload) -> Self {
        Self {
            payload,
            is_old: false,
        }
    }
}

/// The catalogue's answer about a film or series, named by its number there. Details come without
/// their credits, which are kept as an answer of their own.
///
/// # Errors
///
/// When the catalogue has no answer and none is kept, or the title is deleted meanwhile.
pub async fn answer(app: &App, title: (Kind, i32), fetch: &Fetch<'_>) -> Result<Payload, Trouble> {
    Ok(told(app, title, fetch).await?.payload)
}

/// The same, for whoever has to know whether it is what the catalogue says today.
pub(crate) async fn told(
    app: &App,
    title: (Kind, i32),
    fetch: &Fetch<'_>,
) -> Result<Told, Trouble> {
    let (id, copy) = copy_of(app, title, fetch).await?;
    let copy = match copy {
        Some(copy) if fetch.is_served_by(app, &copy) => {
            return Ok(Told::now(Arc::new(copy.payload)));
        }
        copy => copy,
    };
    let told = match (fetch.ask(app, title).await, copy) {
        (Ok(told), _) => told,
        (Err(error), Some(copy)) => {
            tracing::warn!("{error}: the stored copy of {:?} is given", fetch.wanted);
            return Ok(Told {
                payload: Arc::new(copy.payload),
                is_old: true,
            });
        }
        (Err(error), None) => return Err(error.into()),
    };
    if let Some(id) = id {
        keep(app, (id, title.1), (fetch, &told)).await?;
    }
    Ok(Told::now(if fetch.wanted == Wanted::Details {
        without_credits(&told).0
    } else {
        told
    }))
}

/// Keeps an answer about a number at the catalogue, if the title still has it: it may have got another
/// one while the catalogue was asked.
async fn keep(
    app: &App,
    (id, number): (i32, i32),
    (fetch, told): (&Fetch<'_>, &Payload),
) -> Result<(), Trouble> {
    let mut work = app.database.begin().await?;
    let title = work.lock_title(id).await?.ok_or(Trouble::Gone)?;
    if title.tmdb_id != Some(number) {
        tracing::info!(
            "title {id} got another number meanwhile: what was told of {number} isn't kept"
        );
        return Ok(());
    }
    if fetch.wanted == Wanted::Details {
        store_details_in(&mut work, &title, (told, fetch.language)).await?;
    } else {
        work.store_answer(id, fetch.slot(), told).await?;
    }
    Ok(work.commit().await?)
}

/// Details without the credits that came with them, and those.
pub(crate) fn without_credits(details: &Payload) -> (Payload, Option<Payload>) {
    let mut rest = details.as_ref().clone();
    let credits = match rest.shift_remove("credits") {
        Some(Value::Object(credits)) => Some(Arc::new(credits)),
        _ => None,
    };
    (Arc::new(rest), credits)
}
