/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.020497
+ Revised: 	2026/12/25 16:38:29.162644
*/

//! A title as an answer of a catalogue lists it.

use std::collections::HashMap;

use renar_model_titles::fields::cut;
use renar_model_titles::{Author, Book, Kind, POSTER_BASE, cover_url};
use renar_platform_database::{Failure, Seen, Work};

use crate::read::{self, Malformed, Read, text};

const LONGEST_OVERVIEW: usize = 300;

/// What a catalogue calls a title.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    /// Its number at the film catalogue.
    Screen(i32),
    /// Its id at the book catalogue.
    Book(String),
}

/// See the module.
#[derive(Debug, Clone)]
pub struct Listed {
    /// What the catalogue calls it.
    pub key: Key,
    /// Its name.
    pub title: String,
    /// The year it came out.
    pub year: Option<i32>,
    /// Its poster, as it is stored.
    pub poster_url: Option<String>,
    /// What it is about.
    pub overview: Option<String>,
    /// Who wrote a book.
    pub authors: Vec<Author>,
    /// A book's pages.
    pub page_count: Option<i32>,
    /// The catalogue's grade and how many voted.
    pub votes: (Option<i64>, i64),
}

impl Listed {
    /// Its number at the film catalogue.
    pub const fn number(&self) -> Option<i32> {
        match self.key {
            Key::Screen(number) => Some(number),
            Key::Book(_) => None,
        }
    }
}

impl From<Book> for Listed {
    fn from(book: Book) -> Self {
        Self {
            key: Key::Book(book.work_id),
            title: book.title,
            year: book.year,
            poster_url: book.cover_id.map(cover_url),
            overview: book.overview,
            authors: book.authors,
            page_count: book.page_count,
            votes: (None, 0),
        }
    }
}

/// The address a picture of the film catalogue is stored under.
pub fn picture(entry: &read::Entry, (base, name): (&str, &str)) -> Read<Option<String>> {
    Ok(text(entry, name)?.map(|path| format!("{base}{path}")))
}

/// A film or series of a list; none for one without a name.
fn screen(entry: &read::Entry) -> Read<Option<Listed>> {
    let Some(title) = read::either(entry, ["title", "name"])? else {
        return Ok(None);
    };
    let id = entry.get("id").and_then(serde_json::Value::as_i64);
    let id = id.and_then(|id| i32::try_from(id).ok());
    let id = id.filter(|id| *id >= 0);
    let date = read::either(entry, ["release_date", "first_air_date"])?;
    let overview = text(entry, "overview")?.unwrap_or_default();
    Ok(Some(Listed {
        key: Key::Screen(id.ok_or_else(|| Malformed::at("id"))?),
        title: title.to_owned(),
        year: date.and_then(read::year),
        poster_url: picture(entry, (POSTER_BASE, "poster_path"))?,
        overview: Some(cut(overview, LONGEST_OVERVIEW)),
        authors: Vec::new(),
        page_count: None,
        votes: read::votes(entry),
    }))
}

/// The films or series of a list.
pub fn screens(answer: &read::Entry, most: usize) -> Read<Vec<Listed>> {
    let entries = read::entries(answer, ("results", most))?;
    let screens = entries.into_iter().map(screen);
    screens.filter_map(Result::transpose).collect()
}

fn seen<K>(listed: &Listed, key: K) -> Seen<K> {
    Seen {
        key,
        title: listed.title.clone(),
        year: listed.year,
        poster_url: listed.poster_url.clone(),
    }
}

/// Gives each its number here. One without a usable name gets none.
pub async fn see(
    work: &mut Work,
    (kind, listed): (Kind, &[Listed]),
) -> Result<HashMap<Key, i32>, Failure> {
    let (mut screens, mut books) = (Vec::new(), Vec::new());
    for one in listed {
        match &one.key {
            Key::Screen(id) => screens.push(seen(one, *id)),
            Key::Book(id) => books.push(seen(one, id.clone())),
        }
    }
    if kind == Kind::Book {
        let ids = work.see_books(&books).await?;
        return Ok(ids
            .into_iter()
            .map(|(key, id)| (Key::Book(key), id))
            .collect());
    }
    let ids = work.see_screens(kind, &screens).await?;
    let ids = ids.into_iter().map(|(key, id)| (Key::Screen(key), id));
    Ok(ids.collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Key, screens};

    #[test]
    fn a_result_without_a_name_is_left_out_and_one_without_a_number_spoils_the_list() {
        let read = |results: serde_json::Value| {
            let answer = json!({ "results": results });
            screens(answer.as_object().expect("an object"), 20)
        };
        let two = read(json!([
            {"id": 5, "name": "Larkhollow", "first_air_date": "2019-01-02", "vote_average": 7.5},
            {"id": 6, "title": null},
        ]));
        let two = two.expect("a list");
        assert_eq!(two.len(), 1);
        assert_eq!((&two[0].key, two[0].year), (&Key::Screen(5), Some(2019)));
        assert_eq!(two[0].votes, (Some(75), 0));
        assert!(read(json!([{"title": "Nameless"}])).is_err());
        assert!(read(json!([{"id": true, "title": "Odd"}])).is_err());
        assert!(read(json!(null)).is_err());
    }
}
