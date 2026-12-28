/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:58.074226
+ Revised: 	2026/12/28 16:13:08.626611
*/

//! The body of a request that adds a title.

use renar_api_shared::{ApiError, Choice, Fields, Flag, List, Nested, Text, Whole};
use renar_model_library::Status;
use renar_model_titles::{
    Kind, LANGUAGES, LONGEST_POSTER, is_shared_poster, normal_isbn, stored_picture,
};

use crate::fitting::{refuse_other_kinds, status_after_reading};

const LARGEST_ID: i64 = i32::MAX as i64;
const OLDEST_BOOK: i64 = -3000;
const FIRST_FILM: i32 = 1880;
const LAST_YEAR: i64 = 2100;
const LONGEST_TITLE: usize = 300;
const LONGEST_SENT_POSTER: usize = 500;
const LONGEST_LINK: usize = 500;
const LONGEST_NOTES: usize = 10_000;
const LONGEST_ISBN: usize = 20;
const MOST_NAMES: usize = 20;
/// The most seasons, and the most of episodes, pages and minutes.
const MOST_SEASONS: i64 = 1000;
const HIGHEST_EPISODE: i64 = 10_000;
const MOST: i64 = 100_000;

/// See the module.
#[derive(Debug, Default)]
pub struct Wanted {
    pub kind: Kind,
    pub title_id: Option<i32>,
    pub title: Option<String>,
    pub year: Option<i32>,
    pub poster_url: Option<String>,
    pub runtime_minutes: Option<i32>,
    pub total_episodes: Option<i32>,
    pub genres: Vec<String>,
    pub page_count: Option<i32>,
    pub authors: Vec<String>,
    pub url: Option<String>,
    pub status: Status,
    pub rating: Option<i32>,
    pub notes: Option<String>,
    pub current_season: Option<i32>,
    pub current_episode: Option<i32>,
    pub episodes_watched: i32,
    pub pages_read: i32,
    pub edition_pages: Option<i32>,
    pub edition_id: Option<i32>,
    pub isbn: Option<String>,
    pub language: Option<String>,
    pub is_favorite: bool,
    /// Whether the request counts the episodes itself.
    has_own_count: bool,
}

fn whole(fields: &mut Fields, name: &'static str, (least, most): (i64, i64)) -> Option<i32> {
    let number = fields.optional(name, &Whole::between(least, most))?;
    i32::try_from(number).ok()
}

fn author(fields: &mut Fields) -> String {
    fields.required("name", &Text::storable().long(1, LONGEST_TITLE))
}

fn check_poster(address: &str) -> Result<(), String> {
    if is_shared_poster(address) && address.chars().count() > LONGEST_POSTER {
        return Err(format!(
            "a poster URL is at most {LONGEST_POSTER} characters"
        ));
    }
    Ok(())
}

/// Whether an address is a catalogue's picture that this server can show. One that only looks like
/// it would leave the title without a poster for everyone.
fn is_shown(address: &str) -> bool {
    is_shared_poster(address) && stored_picture(address).is_some()
}

fn check_isbn(typed: &str) -> Result<(), String> {
    let isbn = normal_isbn(typed).map(drop);
    isbn.ok_or_else(|| "not a valid ISBN (wrong length or check digit)".to_owned())
}

impl Wanted {
    /// What tells the title apart and what the app knows of it.
    fn read_title(&mut self, fields: &mut Fields) {
        let name = Text::trimmed().nullable().long(1, LONGEST_TITLE);
        let poster = Text::any().at_most(LONGEST_SENT_POSTER).then(check_poster);
        self.kind = fields.required("media_type", &Choice::of(&Kind::STORED));
        self.title_id = whole(fields, "title_id", (1, LARGEST_ID));
        self.title = fields.optional("title", &name);
        self.year = whole(fields, "year", (OLDEST_BOOK, LAST_YEAR));
        // Any other picture is left out, not refused: the catalogue has one.
        let poster = fields.optional("poster_url", &poster);
        self.poster_url = poster.filter(|address| is_shown(address));
        self.runtime_minutes = whole(fields, "runtime_minutes", (0, MOST));
        self.total_episodes = whole(fields, "total_episodes", (0, MOST));
        let genres = List::counted(Text::any(), (0, MOST_NAMES));
        self.genres = fields.optional("genres", &genres).unwrap_or_default();
        self.page_count = whole(fields, "page_count", (1, MOST));
        let authors = List::counted(Nested(author), (0, MOST_NAMES));
        self.authors = fields.optional("authors", &authors).unwrap_or_default();
    }

    /// Where its new owner is with it, and what they say of it.
    fn read_place(&mut self, fields: &mut Fields) {
        let link = Text::storable().nullable().at_most(LONGEST_LINK);
        let notes = Text::storable().nullable().at_most(LONGEST_NOTES);
        let statuses = Choice::of(&Status::NAMED);
        let count = Whole::between(0, MOST);
        let small = |number: i64| i32::try_from(number).unwrap_or_default();
        self.url = fields.optional("url", &link);
        self.status = fields.or("status", &statuses, Status::WantToWatch);
        self.rating = whole(fields, "rating", (1, 100));
        self.notes = fields.optional("notes", &notes);
        self.current_season = whole(fields, "current_season", (0, MOST_SEASONS));
        self.current_episode = whole(fields, "current_episode", (0, HIGHEST_EPISODE));
        self.episodes_watched = small(fields.or("episodes_watched", &count, 0));
        self.pages_read = small(fields.or("pages_read", &count, 0));
        self.edition_pages = whole(fields, "edition_pages", (1, MOST));
    }

    /// Which copy of a book they have.
    fn read_edition(&mut self, fields: &mut Fields) {
        let isbn = Text::any().at_most(LONGEST_ISBN).then(check_isbn);
        let language = Text::any().like("^(en|gl|pt|es|eo)$", |text| LANGUAGES.contains(&text));
        self.edition_id = whole(fields, "edition_id", (1, LARGEST_ID));
        let isbn = fields.optional("isbn", &isbn);
        self.isbn = isbn.and_then(|typed| normal_isbn(&typed));
        self.language = fields.optional("language", &language);
        self.is_favorite = fields.or("is_favorite", &Flag, false);
    }

    /// What the fields say wrong only together.
    fn contradiction(&self) -> Option<String> {
        if self.title_id.is_none() && self.title.is_none() {
            return Some("Provide title_id, or media_type and title".to_owned());
        }
        if self.kind != Kind::Book && self.year.is_some_and(|year| year < FIRST_FILM) {
            return Some(format!("a film or show's year starts at {FIRST_FILM}"));
        }
        let has_two = self.edition_id.is_some() && self.isbn.is_some();
        has_two.then(|| "give an edition or an ISBN, not both".to_owned())
    }

    /// Reads it. Reading a page of a book that was only planned begins it.
    ///
    /// # Errors
    ///
    /// When it can't be used, or has something that only another kind of title has.
    pub fn read(mut fields: Fields) -> Result<Self, ApiError> {
        let mut wanted = Self::default();
        wanted.read_title(&mut fields);
        wanted.read_place(&mut fields);
        wanted.read_edition(&mut fields);
        if fields.is_sound()
            && let Some(reason) = wanted.contradiction()
        {
            fields.refuse(&reason);
        }
        let present = fields.present().to_vec();
        fields.finish()?;
        refuse_other_kinds(wanted.kind, &present)?;
        wanted.has_own_count = present.contains(&"episodes_watched");
        if wanted.kind == Kind::Book && wanted.pages_read > 0 && !present.contains(&"status") {
            wanted.status = status_after_reading(wanted.status);
        }
        Ok(wanted)
    }

    /// Whether it says that a whole series was seen, episode by episode.
    pub fn completes_a_series(&self) -> bool {
        self.kind == Kind::Series && self.status == Status::Completed && !self.has_own_count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_this_server_can_show_are_taken() {
        let taken = [
            "https://image.tmdb.org/t/p/w500/abc.jpg",
            "https://artworks.thetvdb.com/banners/posters/1.jpg",
            "/books/cover/12?size=M",
        ];
        assert!(taken.into_iter().all(is_shown));
        let left_out = [
            "https://image.tmdb.org/t/p/abc.jpg",
            "https://artworks.thetvdb.com/",
            "https://covers.openlibrary.org/b/id/1-M.jpg",
            "https://example.com/abc.jpg",
        ];
        assert!(!left_out.into_iter().any(is_shown));
    }
}
