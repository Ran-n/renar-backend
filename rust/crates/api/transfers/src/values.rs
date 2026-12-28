/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.111398
+ Revised: 	2026/12/28 04:21:23.758812
*/

//! What the values of a file may be. A file can be edited by hand, or be from another version, so
//! each is held to the rules a request is; one that breaks them is left out, never put right.

mod moments;

use renar_model_auth::strip;
use renar_model_library::Status;
use renar_model_titles::fields::cut;
use serde_json::{Map, Value};

pub use moments::{happened, past, written};

/// A row of a file.
pub type Row = Map<String, Value>;

const LONGEST_TITLE: usize = 300;
const LONGEST_LIST_NAME: usize = 100;
/// The longest a text of each kind may be, as the routes that take them have it.
pub const LONGEST_COMMENT: usize = 2000;
/// See [`LONGEST_COMMENT`].
pub const LONGEST_REVIEW: usize = 10_000;
/// See [`LONGEST_COMMENT`].
pub const LONGEST_NOTES: usize = 10_000;
const LONGEST_LINK: usize = 500;
const LAST_SEASON: i32 = 1000;
const LAST_EPISODE: i32 = 10_000;
const LONGEST_RUNTIME: i32 = 100_000;
const FURTHEST_OFFSET: i32 = 14 * 60;

/// A whole number within bounds. An export writes no number as a text or with a point.
pub fn whole(value: Option<&Value>, (low, high): (i32, i32)) -> Option<i32> {
    let number = i32::try_from(value?.as_i64()?).ok()?;
    (low..=high).contains(&number).then_some(number)
}

/// A season's number.
pub fn season(value: Option<&Value>) -> Option<i32> {
    whole(value, (0, LAST_SEASON))
}

/// An episode's.
pub fn episode(value: Option<&Value>) -> Option<i32> {
    whole(value, (0, LAST_EPISODE))
}

/// A grade.
pub fn rating(value: Option<&Value>) -> Option<i32> {
    whole(value, (1, 100))
}

/// A year.
pub fn year(value: Option<&Value>) -> Option<i32> {
    whole(value, (1, 9999))
}

/// How far a clock was from UTC, in minutes.
pub fn utc_offset(value: Option<&Value>) -> Option<i32> {
    whole(value, (-FURTHEST_OFFSET, FURTHEST_OFFSET))
}

/// A text the database can hold, without the white space around it; empty for anything else.
pub fn plain(text: &str) -> String {
    strip(&text.replace('\0', "")).to_owned()
}

/// The same of a value, cut to a length in characters.
pub fn text(value: Option<&Value>, most: usize) -> String {
    let given = value.and_then(Value::as_str).unwrap_or_default();
    cut(&plain(given), most)
}

/// A title's name.
pub fn title_name(value: Option<&Value>) -> String {
    text(value, LONGEST_TITLE)
}

/// The same of a table's cell.
pub fn title_cell(cell: Option<&str>) -> String {
    cut(&plain(cell.unwrap_or_default()), LONGEST_TITLE)
}

/// A list's name.
pub fn list_name(value: &str) -> String {
    cut(&plain(value), LONGEST_LIST_NAME)
}

/// Someone's own link to a title. One that is too long isn't cut: it would lead elsewhere.
pub fn link(value: Option<&Value>) -> Option<String> {
    let link = plain(value?.as_str()?);
    let is_fitting = !link.is_empty() && link.chars().count() <= LONGEST_LINK;
    is_fitting.then_some(link)
}

/// Whether Python would call it true: it isn't null, false, zero or empty.
pub fn is_something(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(members)) => !members.is_empty(),
    }
}

/// Whether there is a value at all.
pub fn is_given(value: Option<&Value>) -> bool {
    value.is_some_and(|value| !value.is_null())
}

/// Where someone is with a title.
pub fn status(value: Option<&Value>) -> Option<Status> {
    Status::named(value?.as_str()?)
}

/// The rows in a list. One that is no object counts as an empty row, which is of no use to
/// anyone and is counted as such; what is no list has none.
pub fn rows(value: Option<&Value>) -> Vec<Row> {
    let items = value.and_then(Value::as_array);
    let row = |item: &Value| item.as_object().cloned().unwrap_or_default();
    items.into_iter().flatten().map(row).collect()
}

/// A cell of a table as a whole number, as Python's `int` reads it.
pub fn number_cell(cell: Option<&str>) -> Option<i64> {
    let text = strip(cell?);
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let parts = digits.split('_');
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !parts.clone().all(is_number) {
        return None;
    }
    text.replace('_', "").parse().ok()
}

fn cell_within(cell: Option<&str>, last: i32) -> Option<i32> {
    let number = i32::try_from(number_cell(cell)?).ok()?;
    (0..=last).contains(&number).then_some(number)
}

/// A season's number in a cell.
pub fn season_cell(cell: Option<&str>) -> Option<i32> {
    cell_within(cell, LAST_SEASON)
}

/// An episode's.
pub fn episode_cell(cell: Option<&str>) -> Option<i32> {
    cell_within(cell, LAST_EPISODE)
}

/// Seconds in a cell, no more than the longest title takes.
pub fn seconds_cell(cell: Option<&str>) -> Option<i32> {
    cell_within(cell, LONGEST_RUNTIME * 60)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{is_something, link, number_cell, plain, rating, whole};

    #[test]
    fn only_whole_numbers_within_bounds_count() {
        for (value, read) in [
            (json!(5), Some(5)),
            (json!(1), Some(1)),
            (json!(100), Some(100)),
            (json!(0), None),
            (json!(101), None),
            (json!(-5), None),
            (json!(5.0), None),
            (json!("5"), None),
            (json!(true), None),
            (json!([5]), None),
            (json!(null), None),
            (json!(9_999_999_999_999_999_999_u64), None),
        ] {
            assert_eq!(rating(Some(&value)), read, "{value}");
        }
        assert_eq!(whole(None, (0, 9)), None);
    }

    #[test]
    fn a_text_loses_what_the_database_cant_hold() {
        assert_eq!(plain(" a\0b\u{a0}\n"), "ab");
        assert_eq!(
            link(Some(&json!(" https://a.example/ "))).as_deref(),
            Some("https://a.example/")
        );
        assert_eq!(link(Some(&json!("x".repeat(501)))), None);
        assert_eq!(
            link(Some(&json!("x".repeat(500)))).map(|link| link.len()),
            Some(500)
        );
        assert_eq!(link(Some(&json!(["https://a.example"]))), None);
    }

    #[test]
    fn a_cell_is_a_number_as_python_reads_one() {
        for (cell, read) in [
            ("7", Some(7)),
            (" 07 ", Some(7)),
            ("+7", Some(7)),
            ("-7", Some(-7)),
            ("1_000", Some(1000)),
            ("", None),
            ("7.0", None),
            ("_7", None),
            ("²", None),
            ("99999999999999999999", None),
        ] {
            assert_eq!(number_cell(Some(cell)), read, "{cell:?}");
        }
        assert_eq!(number_cell(None), None);
    }

    #[test]
    fn nothing_is_nothing_in_every_type() {
        for nothing in [
            json!(null),
            json!(false),
            json!(0),
            json!(""),
            json!([]),
            json!({}),
        ] {
            assert!(!is_something(Some(&nothing)), "{nothing}");
        }
        for something in [
            json!(true),
            json!(1),
            json!("a"),
            json!([0]),
            json!({"a": null}),
        ] {
            assert!(is_something(Some(&something)), "{something}");
        }
    }
}
