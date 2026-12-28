/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.030424
+ Revised: 	2026/12/28 08:29:10.861015
*/

//! How an export names a title, and what says that a file is an export that is read today.

use std::path::Path;

use renar_model_titles::{Kind, WorkPart, is_open_library_id};
use serde_json::Value;

use crate::refusal::Refusal;
use crate::rows::object;
use crate::values::Row;

/// The form of an export: its name and its version.
pub const FORMAT: &str = "renar-export";
/// See [`FORMAT`].
pub const VERSION: i64 = 3;
/// What an export calls each kind of title. It says what the title is, never who told of it.
const KINDS: [(&str, Kind); 3] = [
    ("films", Kind::Film),
    ("series", Kind::Series),
    ("books", Kind::Book),
];

/// What an export calls this kind of title.
#[must_use]
pub fn source_of(kind: Kind) -> &'static str {
    let named = KINDS.into_iter().find(|(_, known)| *known == kind);
    named.map_or("films", |(name, _)| name)
}

/// The title a row names, by its number at a catalogue or, without a usable one, by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleRef {
    /// What it is.
    pub kind: Kind,
    /// A film's or series's number.
    pub tmdb_id: Option<i32>,
    /// A series' number at `TheTVDB`. Files from before 0.35.0 don't have it.
    pub tvdb_id: Option<i32>,
    /// A book's id.
    pub work_id: Option<String>,
}

fn number(text: &str) -> Option<i32> {
    let is_number = (1..=10).contains(&text.len())
        && !text.starts_with('0')
        && text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|_| is_number)
}

impl TitleRef {
    /// What a row names. None when it is of no known kind.
    #[must_use]
    pub fn of(row: &Row) -> Option<Self> {
        let source = row.get("source")?.as_str()?;
        let (_, kind) = KINDS.into_iter().find(|(name, _)| *name == source)?;
        let id = row.get("ref").and_then(Value::as_str);
        let work = id.filter(|id| is_open_library_id(id, WorkPart::Work));
        let other = row.get("other_ref").and_then(Value::as_str);
        let is_book = kind == Kind::Book;
        Some(Self {
            kind,
            tmdb_id: id.filter(|_| !is_book).and_then(number),
            tvdb_id: other.filter(|_| kind == Kind::Series).and_then(number),
            work_id: work.filter(|_| is_book).map(str::to_owned),
        })
    }

    /// Whether the catalogue of its kind knows it.
    #[must_use]
    pub const fn has_id(&self) -> bool {
        self.tmdb_id.is_some() || self.work_id.is_some()
    }
}

/// Refuses an export whose manifest is missing, unreadable or of another version, before any of
/// the rest is read.
///
/// # Errors
///
/// When it is.
pub fn check_manifest(path: &Path) -> Result<(), Refusal> {
    let manifest = if path.is_file() {
        match object(path) {
            Err(Refusal::Damaged | Refusal::TooLarge) => None,
            read => read?,
        }
    } else {
        None
    };
    let is_current = manifest.is_some_and(|manifest| {
        manifest.get("format").and_then(Value::as_str) == Some(FORMAT)
            && manifest.get("version").and_then(Value::as_i64) == Some(VERSION)
    });
    if is_current {
        Ok(())
    } else {
        Err(Refusal::OldForm)
    }
}

#[cfg(test)]
mod tests {
    use renar_model_titles::Kind;
    use serde_json::{Value, json};

    use super::TitleRef;

    fn of(row: &Value) -> Option<TitleRef> {
        TitleRef::of(row.as_object().expect("an object"))
    }

    #[test]
    fn a_row_names_a_title_by_what_it_is() {
        let film = of(&json!({"source": "films", "ref": "550"})).expect("a film");
        assert_eq!((film.kind, film.tmdb_id), (Kind::Film, Some(550)));
        let book = of(&json!({"source": "books", "ref": "OL45883W"})).expect("a book");
        assert_eq!(book.work_id.as_deref(), Some("OL45883W"));
        for source in [json!("tmdb"), json!(null), json!(["films"]), json!(1)] {
            assert_eq!(of(&json!({"source": source, "ref": "550"})), None);
        }
    }

    #[test]
    fn only_a_series_has_another_number() {
        let of = |source| of(&json!({"source": source, "ref": null, "other_ref": "200"}));
        let numbers = ["series", "films", "books"].map(|source| of(source).expect("one").tvdb_id);
        assert_eq!(numbers, [Some(200), None, None]);
    }

    #[test]
    fn an_id_that_is_none_leaves_the_name() {
        for id in [
            json!(550),
            json!("0550"),
            json!("-5"),
            json!("5a"),
            json!("99999999999"),
            json!("4294967296"),
            json!("../../550"),
            json!("OL45883W"),
            json!(null),
        ] {
            let film = of(&json!({"source": "films", "ref": id})).expect("a film");
            assert!(!film.has_id(), "{id}");
        }
        let book = of(&json!({"source": "books", "ref": "OL45883M/../x"})).expect("a book");
        assert!(!book.has_id());
    }
}
