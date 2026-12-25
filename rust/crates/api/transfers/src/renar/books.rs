/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.532291
+ Revised: 	2026/12/25 19:45:12.309619
*/

//! What is a book's own in an export: its work, its authors and pages, and how far its reader is.

use renar_api_shared::App;
use renar_api_titles::{Trouble, read_book};
use renar_model_titles::{Author, Kind, WorkPart, is_open_library_id};
use renar_outside_open_library::OpenLibraryError;
use renar_platform_database::TitleSpec;
use renar_platform_database::library::Kept;
use serde_json::Value;

use super::refs::TitleRef;
use super::titles::Prepared;
use crate::refusal::Refusal;
use crate::tally::Tally;
use crate::values::{Row, is_given, title_name, whole, year};

/// More authors than any book has.
const MOST_AUTHORS: usize = 50;
const MOST_PAGES: i32 = 100_000;

fn author(value: &Value) -> Option<Author> {
    let author = value.as_object()?;
    let name = title_name(author.get("name"));
    let id = author.get("ref").and_then(Value::as_str);
    let id = id.filter(|id| is_open_library_id(id, WorkPart::Author));
    (!name.is_empty()).then(|| Author {
        name,
        open_library_id: id.map(str::to_owned),
    })
}

fn authors(value: Option<&Value>) -> Vec<Author> {
    let given = value.and_then(Value::as_array).into_iter().flatten();
    given.take(MOST_AUTHORS).filter_map(author).collect()
}

/// A number of pages, counted as left out when it can't be one.
fn pages(row: &Row, (name, least): (&str, i32), dropped: &mut Tally) -> Option<i32> {
    let value = row.get(name);
    let pages = whole(value, (least, MOST_PAGES));
    if pages.is_none() && is_given(value) {
        dropped.drop_one(&format!("{name} outside {least}-{MOST_PAGES}"));
    }
    pages
}

/// How a row names a book.
pub fn spec((row, named, name): (&Row, &TitleRef, String), dropped: &mut Tally) -> TitleSpec {
    if named.work_id.is_none() && is_given(row.get("ref")) {
        dropped.drop_one("books with a malformed work id");
    }
    TitleSpec {
        kind: Kind::Book,
        work_id: named.work_id.clone(),
        title: name,
        year: year(row.get("year")),
        page_count: pages(row, ("page_count", 1), dropped),
        authors: authors(row.get("authors")),
        ..TitleSpec::default()
    }
}

/// Asks the catalogue about a book. One it no longer has goes by its name; None when it has none.
pub async fn prepare(
    app: &App,
    mut spec: TitleSpec,
    dropped: &mut Tally,
) -> Result<Option<Prepared>, Refusal> {
    match read_book(app, &spec).await {
        Ok(book) => return Ok(Some(Prepared::book(spec, book))),
        Err(Trouble::Books(OpenLibraryError::NotFound)) => {}
        Err(trouble) => return Err(trouble.into()),
    }
    if spec.title.is_empty() {
        return Ok(None);
    }
    dropped.drop_one("books whose work Open Library no longer has");
    (spec.work_id, spec.page_count) = (None, None);
    Ok(Some(Prepared::book(spec, None)))
}

/// How many pages of a new entry were read, and how many its own copy has.
pub fn progress(row: &Row, dropped: &mut Tally) -> (i32, Option<i32>) {
    let read = pages(row, ("pages_read", 0), dropped);
    (read.unwrap_or(0), pages(row, ("edition_pages", 1), dropped))
}

/// An entry that was there keeps the more pages read, and takes the pages of its copy if it has
/// none.
pub fn fill(kept: &mut Kept, row: &Row, dropped: &mut Tally) {
    let read = pages(row, ("pages_read", 0), dropped);
    kept.pages_read = kept.pages_read.max(read.unwrap_or(0));
    if kept.edition_pages.is_none() {
        kept.edition_pages = pages(row, ("edition_pages", 1), dropped);
    }
}
