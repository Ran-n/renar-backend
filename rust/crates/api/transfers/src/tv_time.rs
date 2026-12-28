/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.403962
+ Revised: 	2026/12/28 10:24:17.000276
*/

//! Importing an export of TV Time's, a ZIP of tables: the series and films someone followed,
//! every episode they watched, their lists and their comments.
//!
//! It names series by their numbers at `TheTVDB` and films only by name, so nearly every row is
//! looked up at a catalogue. What none of them knows is kept by its name. What an account has
//! already is filled where it is empty, never overwritten.

mod answers;
mod catalogue;
mod comments;
mod entries;
mod episodes;
mod export;
mod films;
mod known;
mod likeness;
mod lists;
mod names;
mod rewatches;
mod series;
mod specials;
mod summary;
mod tables;

use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, Utc};
use renar_api_shared::App;
use renar_platform_database::Work;
use renar_platform_database::library::Origin;
use renar_platform_database::transfers::RestoredWatch;
use serde_json::Value;

use crate::archives::patience::{Patience, in_turn};
use crate::archives::zipped::Zipped;
use crate::importing::{Deadline, Upload, begin, begin_giving_way, restamp};
use crate::jobs::{Imports, Reporter};
use crate::refusal::Refusal;
use crate::renar;
use crate::silence::Silence;
use catalogue::Catalogue;
use export::Export;
use known::Known;
use summary::Summary;

/// How many rows are looked up at once.
const AT_ONCE: usize = 8;

/// One import while it runs.
struct Import<'a> {
    app: &'a App,
    reporter: &'a Reporter,
    user: i32,
    summary: Summary,
    /// What the account had before.
    known: Known,
    /// The entry of each series of the export, by its number at `TheTVDB`.
    series: HashMap<i32, i32>,
    /// The entry of each film, by the key of its name.
    films: HashMap<String, i32>,
    /// The series that no catalogue knows, by the name they are told as.
    unmatched: HashMap<String, i32>,
    deadline: Deadline,
    /// Of the film catalogue.
    films_silence: &'a Silence,
}

/// The date of a watch, or the import's own when the export doesn't say.
fn dated(at: Option<DateTime<Utc>>) -> (DateTime<Utc>, Origin) {
    at.map_or_else(
        || (Utc::now(), Origin::Assumed),
        |at| (at, Origin::Imported),
    )
}

/// A watch as an export has it: a date and nothing more.
fn watch(episode: (i32, i32), at: Option<DateTime<Utc>>) -> RestoredWatch {
    let (at, origin) = dated(at);
    RestoredWatch {
        episode: Some(episode),
        at,
        rating: None,
        is_first: false,
        utc_offset: None,
        origin: Some(origin),
        screen: None,
        provider_id: None,
    }
}

impl<'a> Import<'a> {
    async fn begin(&self) -> Result<Work, Refusal> {
        begin((self.app, self.user), self.deadline).await
    }

    async fn begin_giving_way(&self) -> Result<Work, Refusal> {
        begin_giving_way((self.app, self.user), self.deadline).await
    }

    const fn catalogue(&self) -> Catalogue<'a> {
        Catalogue {
            app: self.app,
            silence: self.films_silence,
        }
    }

    /// Notes that something of the export couldn't be written. The import goes on without it, unless
    /// the account is gone or banned, or its time is up.
    fn fail(&mut self, doing: &str, refusal: Refusal) -> Result<(), Refusal> {
        if refusal.is_final() {
            return Err(refusal);
        }
        let user = self.user;
        tracing::error!("TV Time import for user_id={user}: {doing} failed: {refusal:?}");
        self.summary.errors += 1;
        Ok(())
    }
}

/// Whether a file is an export of TV Time's.
///
/// # Errors
///
/// When it is an archive that can't be read.
pub fn recognise(path: &Path, patience: &Patience) -> Result<bool, Refusal> {
    let Some(archive) = Zipped::open(path, patience)? else {
        return Ok(false);
    };
    let names = archive.names()?;
    Ok(names
        .iter()
        .any(|name| name.ends_with(export::SERIES_TABLE)))
}

async fn read(app: &App, upload: &Upload) -> Result<Export, Refusal> {
    let imports = app.memory::<Imports>();
    let (path, place) = (upload.path.clone(), upload.scratch.file("table"));
    in_turn(&imports.readers, move |patience| {
        Export::read(&path, place, patience)
    })
    .await
}

async fn import_parts(import: &mut Import<'_>, export: Export) -> Result<(), Refusal> {
    let entries = import.begin().await?.library_index(import.user).await?;
    import.known = Known::of(&entries);
    let outcomes = series::import(import, &export).await?;
    episodes::import(import, (&export.episodes, &outcomes)).await?;
    films::import(import, &export.films).await?;
    specials::import(import, &export).await?;
    lists::import(import, &export.lists).await?;
    comments::import(import, export.comments).await?;
    rewatches::import(import, &export.rewatches).await
}

async fn import_file(import: &mut Import<'_>, upload: &Upload) -> Result<(), Refusal> {
    let export = read(import.app, upload).await?;
    export.check_counts()?;
    let ended = import_parts(import, export).await;
    restamp((import.app, import.user), import.deadline, ended).await
}

/// Imports a file, whatever comes of it.
pub async fn run(app: &App, reporter: &Reporter, upload: Upload) {
    let films_silence = Silence::default();
    let mut import = Import {
        app,
        reporter,
        user: reporter.user,
        summary: Summary::default(),
        known: Known::default(),
        series: HashMap::new(),
        films: HashMap::new(),
        unmatched: HashMap::new(),
        deadline: Deadline::from_now(),
        films_silence: &films_silence,
    };
    let ended = import_file(&mut import, &upload).await;
    import.summary.unmatched.truncate(summary::MOST_TOLD);
    let summary = serde_json::to_value(&import.summary).unwrap_or(Value::Null);
    if ended.is_ok() {
        import.summary.log(import.user);
    }
    renar::clear(upload.scratch).await;
    reporter.end(ended, summary).await;
}
