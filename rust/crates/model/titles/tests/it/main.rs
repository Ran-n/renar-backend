/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:03.332157
+ Revised: 	2026/12/25 16:38:38.858060
*/

//! The rules about titles, against what the Python server's code gives (`scripts/title_vectors.py`).

mod facts;
mod names;
mod pictures;

use serde_json::Value;

/// What the Python server's code gave.
fn recorded(part: &str) -> Vec<(String, Value)> {
    let text = include_str!("../../../../../contract/vectors/titles.json");
    let whole: Value = serde_json::from_str(text).expect("the vectors");
    serde_json::from_value(whole[part].clone()).expect("pairs")
}

/// Compares what a function gives with what was recorded, one text at a time.
fn same(part: &str, give: impl Fn(&str) -> Value) {
    let recorded = recorded(part);
    assert!(!recorded.is_empty(), "{part}");
    for (given, expected) in recorded {
        assert_eq!(give(&given), expected, "{part}: {given:?}");
    }
}
