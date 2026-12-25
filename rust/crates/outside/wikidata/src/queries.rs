/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:05.615404
+ Revised: 	2026/12/25 16:38:44.613957
*/

//! The two questions, in SPARQL: `screens_of_book.rq` and `books_of_screen.rq`.
//!
//! The properties they name, each checked on its page: P144 "based on", P648 "Open Library ID"
//! (that of a work ends in W), P4947 "TMDB movie ID", P4983 "TMDB TV series ID", P361 "part of" and
//! P527 "has part(s)". Both name the same pairs in the same way, so the page of a book and that of
//! a film read the same links.

use renar_model_titles::{WorkPart, is_open_library_id};

/// The most rows of an answer. The queries sort them, so what is cut is the same every time.
pub const ROW_LIMIT: usize = 200;
const SCREENS_OF_BOOK: &str = include_str!("screens_of_book.rq");
const BOOKS_OF_SCREEN: &str = include_str!("books_of_screen.rq");
const MOST_DIGITS: usize = 16;

/// Whether a text is an item of Wikidata: `Q42`.
#[must_use]
pub fn is_item(text: &str) -> bool {
    text.strip_prefix('Q').is_some_and(|digits| {
        (1..=MOST_DIGITS).contains(&digits.len())
            && !digits.starts_with('0')
            && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// Whether a text is a work of Open Library.
pub fn is_work(text: &str) -> bool {
    is_open_library_id(text, WorkPart::Work)
}

/// Asks for the films and series based on a book. Nothing but an id gets into the query, or a
/// request could change what it asks.
pub fn screens_of_book(work: &str) -> Option<String> {
    is_work(work).then(|| SCREENS_OF_BOOK.trim_end().replace("{WORK}", work))
}

/// Asks for the books a film or series is based on.
pub fn books_of_screen(item: &str) -> Option<String> {
    is_item(item).then(|| BOOKS_OF_SCREEN.trim_end().replace("{ITEM}", item))
}
