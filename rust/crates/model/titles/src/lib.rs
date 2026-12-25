/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.788387
+ Revised: 	2026/12/25 18:28:59.677851
*/

//! What a title is: its kind, the names it goes by, its editions and pictures, and which facts of
//! a catalogue's answer are kept. Rules only: nothing here asks a service or the database.

mod alike;
mod book;
mod editions;
mod facts;
pub mod fields;
mod isbn;
mod key;
mod kind;
mod link;
mod people;
mod pictures;
mod services;
mod tidy;

pub use alike::{likeness, without_spaces, without_year};
pub use book::{Author, Book, Edition};
pub use editions::{guessed_edition, in_order};
pub use facts::{Facts, NextEpisode, ShowFacts};
pub use isbn::{clean_isbn10, normal_isbn};
pub use key::{WorkPart, is_open_library_id, title_key};
pub use kind::{Kind, UnknownKind};
pub use link::Closeness;
pub use people::{Credited, MOST_CAST, credited};
pub use pictures::{
    BACKDROP_BASE, BACKDROP_SIZE, IMAGE_BASE, LONGEST_POSTER, PERSON_SIZE, POSTER_BASE,
    POSTER_SIZE, STILL_SIZE, StoredPicture, artwork_id, artwork_of_source, artwork_path,
    artwork_url, cover_url, edition_url, is_catalogue_file, is_shared_poster, person_url,
    still_url, stored_picture, title_url,
};
pub use services::{OWN_SERVICES, OwnService, mark_of, own_service};
pub use tidy::{distinct_authors, distinct_genres};

/// The app's languages.
pub const LANGUAGES: [&str; 5] = ["en", "gl", "pt", "es", "eo"];
