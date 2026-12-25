/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:04.226426
+ Revised: 	2026/12/25 16:38:39.938502
*/

//! Reading Open Library's records. They can hold anything: what isn't of the right kind counts as
//! missing.

use renar_model_titles::fields::{cut, items, number, object, objects, text, text_cut};
use renar_model_titles::{
    Author, Book, Edition, WorkPart, clean_isbn10, is_open_library_id, normal_isbn,
};
use serde_json::{Map, Value};

type Record = Map<String, Value>;

const MOST_BOOKS: usize = 20;
const MOST_AUTHORS: usize = 20;
const MOST_GENRES: usize = 20;
const LONGEST_NAME: usize = 300;
const LONGEST_GENRE: usize = 100;
const LONGEST_DESCRIPTION: usize = 5000;
const MOST_PAGES: i32 = 100_000;

/// `OL45883W`, from `/works/OL45883W` or as it is.
pub fn work_id(key: Option<&Value>) -> Option<String> {
    let key = key?.as_str()?;
    let id = key.strip_prefix("/works/").unwrap_or(key);
    is_open_library_id(id, WorkPart::Work).then(|| id.to_owned())
}

/// Whether a work was joined to another.
pub fn is_redirect(record: &Record) -> bool {
    let kind = object(record.get("type")).get("key");
    kind.and_then(Value::as_str) == Some("/type/redirect")
}

fn year(value: Option<&Value>) -> Option<i32> {
    let year = i32::try_from(value?.as_i64()?).ok()?;
    (-3000..=2100).contains(&year).then_some(year)
}

fn pages(value: Option<&Value>) -> Option<i32> {
    number(value).filter(|pages| *pages <= MOST_PAGES)
}

fn authors(found: &Record) -> Vec<Author> {
    let ids = items(found.get("author_key"));
    let id = |place: usize| {
        let id = ids.get(place)?.as_str()?;
        is_open_library_id(id, WorkPart::Author).then(|| id.to_owned())
    };
    let names = items(found.get("author_name")).iter().enumerate();
    let author = |(place, name): (usize, &Value)| {
        Some(Author {
            name: text_cut(Some(name), LONGEST_NAME)?,
            open_library_id: id(place),
        })
    };
    names.filter_map(author).take(MOST_AUTHORS).collect()
}

/// A work of a list. None without an id or a title.
fn book(found: &Record) -> Option<Book> {
    Some(Book {
        work_id: work_id(found.get("key"))?,
        title: text_cut(found.get("title"), LONGEST_NAME)?,
        year: year(found.get("first_publish_year")),
        authors: authors(found),
        page_count: pages(found.get("number_of_pages_median")),
        cover_id: number(found.get("cover_i")),
        overview: None,
        genres: Vec::new(),
    })
}

/// The works of a list that can be used.
pub fn books(list: &[Value]) -> Vec<Book> {
    let records = list.iter().filter_map(Value::as_object);
    records.filter_map(book).take(MOST_BOOKS).collect()
}

/// The number of the first cover; 0 and -1 stand for none.
fn first_cover(record: &Record) -> Option<i32> {
    let mut covers = items(record.get("covers")).iter();
    covers.find_map(|cover| number(Some(cover)))
}

/// A description is a text, or an object that has it.
fn description(record: &Record) -> Option<String> {
    let given = record.get("description");
    let given = given.map(|given| given.get("value").unwrap_or(given));
    text_cut(given, LONGEST_DESCRIPTION)
}

fn genres(record: &Record) -> Vec<String> {
    let subjects = items(record.get("subjects")).iter();
    let genres = subjects.filter_map(|subject| text_cut(Some(subject), LONGEST_GENRE));
    genres.take(MOST_GENRES).collect()
}

/// What a search for one work found, unless it is another.
fn found_of(id: &str, answer: &Record) -> Option<Book> {
    let found = items(answer.get("docs")).first()?.as_object()?;
    if work_id(found.get("key")).as_deref() != Some(id) {
        tracing::warn!("Open Library's search for the work {id} found another; it isn't used");
        return None;
    }
    book(found)
}

/// A work from its own record and from a search for it, which knows its authors, year, pages and
/// cover. When the search found nothing, the record's title and cover must do.
pub fn work(id: &str, record: &Record, search: &Record) -> Book {
    let bare = || Book {
        work_id: id.to_owned(),
        title: text_cut(record.get("title"), LONGEST_NAME).unwrap_or_else(|| id.to_owned()),
        year: None,
        authors: Vec::new(),
        page_count: None,
        cover_id: first_cover(record),
        overview: None,
        genres: Vec::new(),
    };
    Book {
        overview: description(record),
        genres: genres(record),
        ..found_of(id, search).unwrap_or_else(bare)
    }
}

/// The last year in a date someone typed: `March 2003`, `2021-01-03`.
fn typed_year(date: Option<&Value>) -> Option<i32> {
    let mut numbers = date?.as_str()?.split(|char: char| !char.is_ascii_digit());
    let year = numbers.rfind(|number| number.len() == 4)?;
    year.parse().ok().filter(|year| *year <= 2100)
}

fn language(record: &Record) -> Option<String> {
    let mut keys = objects(record.get("languages")).filter_map(|one| one.get("key")?.as_str());
    let code = |key: &str| {
        let code = key.strip_prefix("/languages/")?;
        let is_code = code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_lowercase());
        is_code.then(|| code.to_owned())
    };
    keys.find_map(code)
}

fn isbns(record: &Record) -> (Option<String>, Option<String>) {
    let texts = |name: &str| items(record.get(name)).iter().filter_map(Value::as_str);
    let ten = texts("isbn_10").find_map(clean_isbn10);
    let thirteen = texts("isbn_13").find_map(normal_isbn);
    let thirteen = thirteen.or_else(|| ten.as_deref().and_then(normal_isbn));
    (thirteen, ten)
}

/// An edition's record. None without an id.
pub fn edition(record: &Record) -> Option<Edition> {
    let key = record.get("key")?.as_str()?;
    let id = key.strip_prefix("/books/").unwrap_or(key);
    let (isbn_13, isbn_10) = isbns(record);
    let work = items(record.get("works")).first();
    is_open_library_id(id, WorkPart::Edition).then(|| Edition {
        edition_id: id.to_owned(),
        work_id: work_id(object(work).get("key")),
        isbn_13,
        isbn_10,
        page_count: pages(record.get("number_of_pages")),
        publisher: items(record.get("publishers"))
            .iter()
            .find_map(|name| text(Some(name)))
            .map(|name| cut(name, LONGEST_NAME)),
        publish_year: typed_year(record.get("publish_date")),
        language: language(record),
        cover_id: first_cover(record),
    })
}
