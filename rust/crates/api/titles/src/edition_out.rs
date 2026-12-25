/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.490167
+ Revised: 	2026/12/25 16:38:33.180739
*/

//! An edition of a book, as every answer has it.

use renar_model_titles::edition_url;
use renar_platform_database::StoredEdition;
use serde::Serialize;

/// See the module. The order of its fields is part of the contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EditionOut {
    edition_id: i32,
    isbn_13: Option<String>,
    isbn_10: Option<String>,
    page_count: Option<i32>,
    publisher: Option<String>,
    publish_year: Option<i32>,
    language: Option<String>,
    poster_url: Option<String>,
}

impl From<StoredEdition> for EditionOut {
    fn from(edition: StoredEdition) -> Self {
        Self {
            edition_id: edition.id,
            isbn_13: edition.isbn_13,
            isbn_10: edition.isbn_10,
            page_count: edition.page_count,
            publisher: edition.publisher,
            publish_year: edition.publish_year,
            language: edition.language,
            poster_url: edition.cover_id.map(|_| edition_url(edition.id)),
        }
    }
}
