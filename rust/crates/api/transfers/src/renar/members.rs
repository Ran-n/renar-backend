/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.766067
+ Revised: 	2026/12/28 04:21:23.060786
*/

//! The JSON files of an export, taken out of its archive.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use super::Import;
use super::refs::check_manifest;
use crate::archives::patience::{Patience, in_turn};
use crate::archives::seven::Seven;
use crate::importing::Upload;
use crate::jobs::Imports;
use crate::limits::{MOST_COMMENTS, MOST_READ, MOST_TITLES};
use crate::refusal::Refusal;
use crate::rows::{Listed, Rows, object, split};
use crate::scratch::Scratch;
use crate::tally::Tally;
use crate::values::Row;

/// What says that it is one.
pub const MANIFEST: &str = "manifest.json";
/// The file no other archive has.
pub const PROFILE: &str = "profile.json";
const SOCIAL: &str = "social.json";
const LISTS: [&str; 4] = [
    "library.json",
    "lists.json",
    "reviews.json",
    "comments.json",
];

/// The files an import reads. Of the rest of an export it reads nothing but pictures.
pub struct Members {
    pub profile: Row,
    pub library: Rows,
    pub lists: Rows,
    pub reviews: Rows,
    pub comments: Rows,
    pub social: Row,
}

impl Members {
    /// Refuses more than any library has, before anything is written.
    pub fn check_counts(&self) -> Result<(), Refusal> {
        if self.library.count() > MOST_TITLES {
            return Err(Refusal::TooManyTitles);
        }
        if self.comments.count() > MOST_COMMENTS {
            return Err(Refusal::TooManyComments);
        }
        Ok(())
    }
}

/// Where the files were put, and which there were.
struct Unpacked {
    scratch: Arc<Scratch>,
    found: HashSet<String>,
    dropped: Tally,
}

impl Unpacked {
    fn wrong_type(&mut self, name: &str) {
        tracing::info!("{name} holds JSON of another type: left out");
        self.dropped.drop_one(&format!("{name} of the wrong type"));
    }

    /// A file that has to be an object; empty when it isn't, or isn't there.
    fn object(&mut self, name: &str) -> Result<Row, Refusal> {
        if !self.found.contains(name) {
            return Ok(Row::new());
        }
        if let Some(members) = object(&self.scratch.file(name))? {
            return Ok(members);
        }
        self.wrong_type(name);
        Ok(Row::new())
    }

    /// A file that has to be a list; empty when it isn't, or isn't there.
    fn rows(&mut self, name: &str) -> Result<Rows, Refusal> {
        if !self.found.contains(name) {
            return Ok(Rows::none());
        }
        let rows = self.scratch.file(&format!("{name}.rows"));
        match split(&self.scratch.file(name), &rows)? {
            Listed::Rows(count) => Rows::of(&rows, count),
            Listed::Other => {
                self.wrong_type(name);
                Ok(Rows::none())
            }
        }
    }
}

fn unpack(
    (path, scratch): (&PathBuf, Arc<Scratch>),
    patience: &Patience,
) -> Result<Unpacked, Refusal> {
    let every = [MANIFEST, PROFILE, SOCIAL].into_iter().chain(LISTS);
    let wanted: HashMap<String, PathBuf> = every
        .map(|name| (name.to_owned(), scratch.file(name)))
        .collect();
    let mut archive = Seven::open(path, patience)?.ok_or(Refusal::Damaged)?;
    let mut found = HashSet::new();
    archive.unpack((&wanted, MOST_READ), &mut found)?;
    check_manifest(&scratch.file(MANIFEST))?;
    Ok(Unpacked {
        scratch,
        found,
        dropped: Tally::default(),
    })
}

fn members((user, mut unpacked): (i32, Unpacked)) -> Result<Members, Refusal> {
    let [library, lists, reviews, comments] = LISTS;
    let members = Members {
        profile: unpacked.object(PROFILE)?,
        library: unpacked.rows(library)?,
        lists: unpacked.rows(lists)?,
        reviews: unpacked.rows(reviews)?,
        comments: unpacked.rows(comments)?,
        social: unpacked.object(SOCIAL)?,
    };
    unpacked.dropped.log(user, "export");
    Ok(members)
}

/// Unpacks the files and reads what is short of them.
pub async fn read(import: &Import<'_>, upload: &Upload) -> Result<Members, Refusal> {
    let imports = import.app.memory::<Imports>();
    let (path, scratch, user) = (
        upload.path.clone(),
        Arc::clone(&upload.scratch),
        import.user,
    );
    in_turn(&imports.readers, move |patience| {
        members((user, unpack((&path, scratch), patience)?))
    })
    .await
}
