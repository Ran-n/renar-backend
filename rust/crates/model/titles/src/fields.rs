/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.476409
+ Revised: 	2026/12/25 16:38:35.956719
*/

//! Reading a field of a catalogue's answer that is to be stored. The answer can hold anything:
//! what isn't of the right kind counts as missing, so one odd field never spoils the rest.

use std::sync::LazyLock;

use chrono::NaiveDate;
use renar_model_auth::strip;
use serde_json::{Map, Value};

/// More seasons than any real show has: a number past it would only make a long loop.
pub const MOST_SEASONS: i32 = 500;
/// About 69 days: nothing runs longer.
const LONGEST_RUNTIME: f64 = 100_000.0;
static NOTHING: LazyLock<Map<String, Value>> = LazyLock::new(Map::new);

/// The first characters of a text.
#[must_use]
pub fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// A text without the spaces round it; none when it is blank.
#[must_use]
pub fn text(value: Option<&Value>) -> Option<&str> {
    let text = strip(value?.as_str()?);
    (!text.is_empty()).then_some(text)
}

/// The same, cut to a column's size.
#[must_use]
pub fn text_cut(value: Option<&Value>, most: usize) -> Option<String> {
    text(value).map(|text| cut(text, most))
}

/// A text that fits a column; a longer one isn't stored at all.
#[must_use]
pub fn fitting(text: String, most: usize) -> Option<String> {
    (text.chars().count() <= most).then_some(text)
}

/// A whole number from 0 to what a column holds.
#[must_use]
pub fn count(value: Option<&Value>) -> Option<i32> {
    let count = i32::try_from(value?.as_i64()?).ok()?;
    (count >= 0).then_some(count)
}

/// A number that names something at a catalogue: whole, and above 0.
#[must_use]
pub fn number(value: Option<&Value>) -> Option<i32> {
    count(value).filter(|number| *number > 0)
}

/// How long something runs, in whole minutes.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "it is between 0 and the longest runtime"
)]
pub fn minutes(value: Option<&Value>) -> Option<i32> {
    let minutes = value?.as_f64()?;
    let is_real = minutes > 0.0 && minutes <= LONGEST_RUNTIME;
    let whole = minutes.round_ties_even() as i32;
    (is_real && whole > 0).then_some(whole)
}

/// `2001-03-04`.
#[must_use]
pub fn day(value: Option<&Value>) -> Option<NaiveDate> {
    let text = value?.as_str().filter(|text| !text.is_empty())?;
    let read = (text.len() == 10).then(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok());
    let read = read.flatten();
    if read.is_none() {
        tracing::warn!("a catalogue sent a date that isn't one: {text:?}");
    }
    read
}

/// The members of an object; none for anything else.
#[must_use]
pub fn object(value: Option<&Value>) -> &Map<String, Value> {
    value.and_then(Value::as_object).unwrap_or(&NOTHING)
}

/// The parts of a list; none for anything else.
#[must_use]
pub fn items(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// The objects of a list; anything else in it is left out.
pub fn objects(value: Option<&Value>) -> impl Iterator<Item = &Map<String, Value>> {
    items(value).iter().filter_map(Value::as_object)
}
