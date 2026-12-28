/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.499284
+ Revised: 	2026/12/28 10:24:16.972140
*/

//! Importing an export of Renar's own, a 7z of JSON files: the other half of the right to take
//! one's data along.
//!
//! What comes back is what its owner made: the settings of their profile, their library with
//! every watch, their lists, reviews and comments, whom they follow and block, and their pictures.
//! What doesn't is what others did, what the server noted down, and what the account it goes into
//! has of its own: its name, its address, its premium. Badges don't either: anyone could write
//! themselves one.
//!
//! Nothing that is there is overwritten. What an account lacks is added, so the same file twice
//! changes nothing.

mod books;
mod comments;
mod editions;
mod index;
mod library;
mod lists;
mod members;
mod pictures;
mod profile;
mod refs;
mod reviews;
mod social;
mod summary;
mod titles;
mod watches;

pub use refs::{FORMAT, VERSION, source_of};

use std::collections::{HashMap, HashSet};
use std::path::Path;

use renar_api_shared::App;
use renar_model_titles::Kind;
use renar_platform_database::Work;
use serde_json::Value;

use crate::archives::patience::Patience;
use crate::archives::seven::Seven;
use crate::importing::{Deadline, Upload, begin, restamp};
use crate::jobs::Reporter;
use crate::limits::{MOST_READ, MOST_REWATCHES, MOST_TITLES};
use crate::refusal::Refusal;
use crate::scratch::Scratch;
use crate::silence::Silence;
use members::{MANIFEST, Members, PROFILE};
use pictures::Slots;
use summary::Summary;
use watches::Services;

/// One import while it runs.
struct Import<'a> {
    app: &'a App,
    reporter: &'a Reporter,
    user: i32,
    summary: Summary,
    /// How many more rewatches it adds.
    rewatches_left: usize,
    /// The films and series whose details were asked for: once each.
    asked: HashSet<(Kind, i32)>,
    services: Services,
    deadline: Deadline,
    /// Of the film catalogue, and of the book catalogue.
    films: Silence,
    books: Silence,
    /// How many more titles its lists may name.
    listed_left: usize,
}

impl Import<'_> {
    async fn begin(&self) -> Result<Work, Refusal> {
        begin((self.app, self.user), self.deadline).await
    }
}

/// Whether a file is an export of Renar's, and if it is, why it isn't read if it isn't.
///
/// # Errors
///
/// When it is a 7z archive that can't be read.
pub fn recognise(path: &Path, patience: &Patience) -> Result<Option<Result<(), Refusal>>, Refusal> {
    let Some(mut archive) = Seven::open(path, patience)? else {
        return Ok(None);
    };
    if !archive.holds(PROFILE) {
        return Ok(None);
    }
    let place = path.with_extension("manifest");
    let wanted = HashMap::from([(MANIFEST.to_owned(), place.clone())]);
    let read = archive.unpack((&wanted, MOST_READ), &mut HashSet::new());
    Ok(Some(read.and_then(|()| refs::check_manifest(&place))))
}

/// Everything but the pictures. Gives those the files name.
async fn import_parts(import: &mut Import<'_>, members: &mut Members) -> Result<Slots, Refusal> {
    import.reporter.stage("Restoring profile settings", 0);
    profile::restore(import, &members.profile).await?;
    let mut slots = Slots::of_profile(&members.profile);
    let library = library::restore(import, (&mut members.library, &mut slots)).await;
    restamp((import.app, import.user), import.deadline, library).await?;
    lists::restore(import, &mut members.lists).await?;
    reviews::restore(import, &mut members.reviews).await?;
    comments::restore(import, &mut members.comments).await?;
    social::restore(import, &members.social).await?;
    Ok(slots)
}

async fn import_file(import: &mut Import<'_>, upload: &Upload) -> Result<(), Refusal> {
    let mut members = members::read(import, upload).await?;
    members.check_counts()?;
    let slots = import_parts(import, &mut members).await?;
    // Let go before the pictures, which take the most room.
    drop(members);
    pictures::restore(import, (slots, upload)).await
}

/// Imports a file, whatever comes of it.
pub async fn run(app: &App, reporter: &Reporter, upload: Upload) {
    let mut import = Import {
        app,
        reporter,
        user: reporter.user,
        summary: Summary::default(),
        rewatches_left: MOST_REWATCHES,
        asked: HashSet::new(),
        services: Services::default(),
        deadline: Deadline::from_now(),
        films: Silence::default(),
        books: Silence::default(),
        listed_left: MOST_TITLES,
    };
    let ended = import_file(&mut import, &upload).await;
    let summary = serde_json::to_value(&import.summary).unwrap_or(Value::Null);
    if ended.is_ok() {
        import.summary.log(import.user);
    }
    clear(upload.scratch).await;
    reporter.end(ended, summary).await;
}

/// Deletes the folder of an import, off the threads that answer requests.
pub async fn clear(scratch: std::sync::Arc<Scratch>) {
    if renar_api_shared::aside(move || drop(scratch))
        .await
        .is_err()
    {
        tracing::error!("the folder of an import may be left behind");
    }
}
