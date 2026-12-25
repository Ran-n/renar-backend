/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.288003
+ Revised: 	2026/12/25 16:38:35.765057
*/

//! A book as the book catalogue knows it.

/// An author, by name and, when it is known, by the catalogue's id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Author {
    /// The name.
    pub name: String,
    /// Open Library's id.
    pub open_library_id: Option<String>,
}

/// A work: a book across all its editions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    /// Open Library's id of the work.
    pub work_id: String,
    /// The title.
    pub title: String,
    /// The year it first came out.
    pub year: Option<i32>,
    /// Who wrote it, in the catalogue's order.
    pub authors: Vec<Author>,
    /// The pages of an ordinary edition.
    pub page_count: Option<i32>,
    /// The number of its cover.
    pub cover_id: Option<i32>,
    /// What it is about. Only a work asked for by itself has one.
    pub overview: Option<String>,
    /// Its subjects, likewise.
    pub genres: Vec<String>,
}

/// One printing of a book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edition {
    /// Open Library's id of the edition.
    pub edition_id: String,
    /// The work it is an edition of.
    pub work_id: Option<String>,
    /// Its ISBN of thirteen digits.
    pub isbn_13: Option<String>,
    /// Its ISBN of ten.
    pub isbn_10: Option<String>,
    /// Its pages.
    pub page_count: Option<i32>,
    /// Who printed it.
    pub publisher: Option<String>,
    /// When.
    pub publish_year: Option<i32>,
    /// Its language, in the three letters libraries use.
    pub language: Option<String>,
    /// The number of its cover.
    pub cover_id: Option<i32>,
}
