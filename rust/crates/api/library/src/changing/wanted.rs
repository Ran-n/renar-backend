/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.122745
+ Revised: 	2026/12/25 17:09:57.122745
*/

//! The body of a request that changes an entry: only what it names is changed.

use renar_api_shared::{ApiError, Choice, Fields, Flag, Given, Problem, Rule, Text, Whole};
use renar_model_library::Status;
use renar_model_titles::normal_isbn;
use serde_json::{Value, json};

use crate::owned::number;

/// A field that may be left out, but not be null.
struct NotNull<R>(R, &'static str);

impl<R: Rule> Rule for NotNull<R> {
    type Out = Option<R::Out>;

    fn read(&self, given: &Value) -> Result<Self::Out, Vec<Problem>> {
        if given.is_null() {
            let reason = format!("{} must not be explicitly null", self.1);
            return Err(vec![Problem::refused(&reason, json!(null))]);
        }
        self.0.read(given).map(Some)
    }
}

/// See the module.
#[derive(Debug, Clone)]
pub struct Changes {
    pub title_id: Option<i32>,
    pub url: Given<String>,
    pub status: Option<Status>,
    pub rating: Given<i32>,
    pub notes: Given<String>,
    pub current_season: Given<i32>,
    pub current_episode: Given<i32>,
    pub episodes_watched: Option<i32>,
    pub pages_read: Option<i32>,
    pub edition_pages: Given<i32>,
    pub edition_id: Given<i32>,
    pub isbn: Option<String>,
    pub is_favorite: Option<bool>,
    /// The names of the fields the request has.
    pub present: Vec<&'static str>,
}

fn numbered(fields: &mut Fields, name: &'static str, (least, most): (i64, i64)) -> Given<i32> {
    match fields.given(name, &Whole::between(least, most)) {
        Given::Value(value) => Given::Value(number(value)),
        Given::Null => Given::Null,
        Given::Absent => Given::Absent,
    }
}

fn check_isbn(typed: &str) -> Result<(), String> {
    let isbn = normal_isbn(typed).map(drop);
    isbn.ok_or_else(|| "not a valid ISBN (wrong length or check digit)".to_owned())
}

impl Changes {
    fn read_fields(fields: &mut Fields) -> Self {
        let id = NotNull(Whole::between(1, i32::MAX.into()), "title_id");
        let title_id = fields.or("title_id", &id, None).map(number);
        let link = Text::storable().nullable().at_most(500);
        let url = fields.given("url", &link);
        let status = NotNull(Choice::of(&Status::NAMED), "status");
        let status = fields.or("status", &status, None);
        let rating = numbered(fields, "rating", (1, 100));
        let notes = fields.given("notes", &Text::storable().nullable().at_most(10_000));
        let current_season = numbered(fields, "current_season", (0, 1000));
        let current_episode = numbered(fields, "current_episode", (0, 10_000));
        let count = NotNull(Whole::between(0, 100_000), "episodes_watched");
        let episodes_watched = fields.or("episodes_watched", &count, None).map(number);
        let pages = NotNull(Whole::between(0, 100_000), "pages_read");
        let pages_read = fields.or("pages_read", &pages, None).map(number);
        let edition_pages = numbered(fields, "edition_pages", (1, 100_000));
        let edition_id = numbered(fields, "edition_id", (1, i32::MAX.into()));
        let isbn = Text::any().at_most(20).then(check_isbn);
        let isbn = fields.optional("isbn", &isbn);
        let favorite = NotNull(Flag, "is_favorite");
        Self {
            title_id,
            url,
            status,
            rating,
            notes,
            current_season,
            current_episode,
            episodes_watched,
            pages_read,
            edition_pages,
            edition_id,
            isbn: isbn.and_then(|typed| normal_isbn(&typed)),
            is_favorite: fields.or("is_favorite", &favorite, None),
            present: Vec::new(),
        }
    }

    /// Reads the body, with the problems of the path told first.
    ///
    /// # Errors
    ///
    /// When either can't be used.
    pub fn read(mut fields: Fields, path: Fields) -> Result<Self, ApiError> {
        let mut changes = Self::read_fields(&mut fields);
        changes.present = fields.present().to_vec();
        if fields.is_sound() {
            let has = |name| changes.present.contains(&name);
            if has("edition_id") && has("isbn") {
                fields.refuse("give an edition or an ISBN, not both");
            } else if has("isbn") && changes.isbn.is_none() {
                fields.refuse("isbn must not be explicitly null");
            }
        }
        Fields::finish_all([path, fields])?;
        Ok(changes)
    }

    pub fn names_an_edition(&self) -> bool {
        self.present.contains(&"edition_id") || self.present.contains(&"isbn")
    }
}
