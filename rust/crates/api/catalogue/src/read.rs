/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.492794
+ Revised: 	2026/12/25 16:38:30.470819
*/

//! Reading an answer of the film catalogue that goes on to the caller.
//!
//! The rules are those of the Python server, which reads a field the way Python does: nothing, an
//! empty text and 0 are the same, and a field of the wrong type spoils the whole answer. The caller
//! is then told that the catalogue is unavailable.

use axum::http::StatusCode;
use renar_api_shared::ApiError;
use serde_json::{Map, Value};

/// An object of an answer.
pub type Entry = Map<String, Value>;

/// An answer that isn't of the form it should have. It says where.
#[derive(Debug, PartialEq, Eq)]
pub struct Malformed(String);

/// What is read, unless the answer is malformed.
pub type Read<T> = Result<T, Malformed>;

impl Malformed {
    /// One that is wrong at this field.
    pub fn at(name: &str) -> Self {
        Self(name.to_owned())
    }
}

impl From<Malformed> for ApiError {
    fn from(Malformed(place): Malformed) -> Self {
        tracing::warn!("the film catalogue sent a malformed answer: {place}");
        Self::Refused(StatusCode::BAD_GATEWAY, "The film catalog is unavailable")
    }
}

fn malformed<T>(name: &str) -> Read<T> {
    Err(Malformed::at(name))
}

/// A field that says something.
pub fn filled<'a>(entry: &'a Entry, name: &str) -> Option<&'a Value> {
    entry.get(name).filter(|value| match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(list) => !list.is_empty(),
        Value::Object(object) => !object.is_empty(),
    })
}

/// A text, unless it is empty.
pub fn text<'a>(entry: &'a Entry, name: &str) -> Read<Option<&'a str>> {
    match filled(entry, name) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => malformed(name),
    }
}

/// The first of two texts that isn't empty.
pub fn either<'a>(entry: &'a Entry, names: [&str; 2]) -> Read<Option<&'a str>> {
    for name in names {
        if filled(entry, name).is_some() {
            return text(entry, name);
        }
    }
    Ok(None)
}

/// A text as it was sent, an empty one too.
pub fn verbatim(entry: &Entry, name: &str) -> Read<Option<String>> {
    match entry.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => malformed(name),
    }
}

/// A text that must be there, though it may be empty.
pub fn required_text(entry: &Entry, name: &str) -> Read<String> {
    verbatim(entry, name)?.ok_or_else(|| Malformed::at(name))
}

/// A whole number, 0 included.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a number that large is of no use to anyone"
)]
pub fn whole(entry: &Entry, name: &str) -> Read<Option<i64>> {
    match entry.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => {
            let number = number.as_i64().or_else(|| {
                let number = number.as_f64()?;
                (number.fract() == 0.0).then_some(number as i64)
            });
            number.map_or_else(|| malformed(name), |number| Ok(Some(number)))
        }
        Some(_) => malformed(name),
    }
}

/// A list, empty when it isn't there.
pub fn list<'a>(entry: &'a Entry, name: &str) -> Read<&'a [Value]> {
    match entry.get(name) {
        None => Ok(&[]),
        Some(Value::Array(list)) => Ok(list),
        Some(_) => malformed(name),
    }
}

/// The objects of a list, at most so many. It may hold nothing else.
pub fn entries<'a>(entry: &'a Entry, (name, most): (&str, usize)) -> Read<Vec<&'a Entry>> {
    let list = list(entry, name)?.iter().take(most);
    list.map(|one| one.as_object().ok_or_else(|| Malformed::at(name)))
        .collect()
}

/// The year a date begins with.
pub fn year(date: &str) -> Option<i32> {
    let start = date.get(..4)?;
    let is_year = start.bytes().all(|byte| byte.is_ascii_digit());
    start.parse().ok().filter(|_| is_year)
}

/// The catalogue's grade, from 0 to 10, on this server's scale to 100. None when nobody voted.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a grade is at most ten, and one that isn't becomes the largest there is"
)]
pub fn grade(average: f64) -> Option<i64> {
    let grade = (average * 10.0).round_ties_even() as i64;
    (grade != 0).then_some(grade)
}

/// The grade of an entry and how many voted; anything but a number is nobody.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a number that large is of no use to anyone"
)]
pub fn votes(entry: &Entry) -> (Option<i64>, i64) {
    let number = |name| entry.get(name).and_then(Value::as_f64).unwrap_or(0.0);
    (grade(number("vote_average")), number("vote_count") as i64)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{either, grade, whole, year};

    #[test]
    fn a_field_is_read_as_python_reads_it() {
        let entry = json!({"title": "", "name": "Larkhollow", "runtime": 50.0, "odd": "x"});
        let entry = entry.as_object().expect("an object");
        assert_eq!(either(entry, ["title", "name"]), Ok(Some("Larkhollow")));
        assert_eq!(whole(entry, "runtime"), Ok(Some(50)));
        assert_eq!(whole(entry, "nothing"), Ok(None));
        assert!(whole(entry, "odd").is_err());
    }

    #[test]
    fn grades_and_years() {
        assert_eq!(
            [grade(7.5), grade(0.05), grade(0.04)],
            [Some(75), None, None]
        );
        assert_eq!(
            [year("1995-09-24"), year("95"), year("abcd-01")],
            [Some(1995), None, None]
        );
    }
}
