/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.511840
+ Revised: 	2026/12/28 04:41:28.467541
*/

//! Answers from the titles people have, for when a catalogue is down.

use renar_model_titles::Kind;

use super::{Title, title_columns};
use crate::{Result, Work};

/// A text to look for with `LIKE`, whose own signs stand for themselves.
pub(crate) fn containing(text: &str) -> String {
    let text = text
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{text}%")
}

impl Work {
    /// Films or series someone has whose name holds a text, by name.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn search_titles(
        &mut self,
        kind: Kind,
        (text, most): (&str, i64),
    ) -> Result<Vec<Title>> {
        let search = concat!(
            "SELECT ",
            title_columns!(),
            r" FROM titles WHERE media_type = $1::mediatype AND tmdb_id IS NOT NULL
                AND title ILIKE $2 ESCAPE '\'
                AND EXISTS (SELECT FROM media_items WHERE title_id = titles.id)
            ORDER BY title LIMIT $3"
        );
        let search = sqlx::query_as(search)
            .bind(kind.stored())
            .bind(containing(text))
            .bind(most);
        Ok(search.fetch_all(&mut *self.0).await?)
    }

    /// The films or series most people have, by the count that is kept of each title: an index has them
    /// in this order.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn popular_titles(&mut self, kind: Kind, most: i64) -> Result<Vec<Title>> {
        let popular = concat!(
            "SELECT ",
            title_columns!(),
            " FROM title_trackers JOIN titles ON titles.id = title_id
            WHERE trackers > 0 AND media_type = $1::mediatype AND tmdb_id IS NOT NULL
            ORDER BY trackers DESC, title_id DESC LIMIT $2"
        );
        let popular = sqlx::query_as(popular).bind(kind.stored()).bind(most);
        Ok(popular.fetch_all(&mut *self.0).await?)
    }
}
