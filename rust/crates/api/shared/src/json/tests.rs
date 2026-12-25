/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.727788
+ Revised: 	2026/12/25 14:35:50.727788
*/

use serde_json::json;

use super::Broken;
use super::reader::{DEEPEST, parse};

#[test]
fn values_are_what_python_makes_of_them() {
    let texts = [
        (
            r#" {"a": [1, -0, 2.50, 1e3, 18446744073709551615], "a": null} "#,
            json!({"a": null}),
        ),
        (
            "[1, -2, 2.50, 1e3, 1E-2]",
            json!([1, -2, 2.5, 1000.0, 0.01]),
        ),
        ("18446744073709551615", json!(u64::MAX)),
        (
            "[true, false, null, NaN, -Infinity, 1e999]",
            json!([true, false, null, null, null, null]),
        ),
        (
            r#""\"\\\/\b\f\n\r\té\u00e9\ud83d\ude00""#,
            json!("\"\\/\u{8}\u{c}\n\r\téé😀"),
        ),
        (
            r#""\ud83dx\ude00\ud83d\u0041""#,
            json!("\u{fffd}x\u{fffd}\u{fffd}A"),
        ),
        ("[]", json!([])),
        ("[[], {}]", json!([[], {}])),
    ];
    for (text, value) in texts {
        assert_eq!(parse(text), Ok(value), "{text}");
    }
}

#[test]
fn mistakes_are_found_where_python_finds_them() {
    let texts = [
        ("", "Expecting value", 0),
        ("[1,", "Expecting value", 3),
        ("[1", "Expecting ',' delimiter", 2),
        (r#"{"é":1 "b""#, "Expecting ',' delimiter", 7),
        (r#""\u12""#, "Invalid \\uXXXX escape", 2),
        (r#""a\"#, "Unterminated string starting at", 0),
        ("1e", "Extra data", 1),
        ("1e+", "Extra data", 1),
        ("--1", "Expecting value", 0),
        ("nulL", "Expecting value", 0),
    ];
    for (text, what, place) in texts {
        assert_eq!(parse(text), Err(Broken::At(what, place)), "{text}");
    }
}

#[test]
fn endless_nesting_is_refused_before_it_hurts() {
    assert_eq!(parse(&"[".repeat(1_000_000)), Err(Broken::TooDeep));
    let deep = format!("{}{}", "[".repeat(DEEPEST), "]".repeat(DEEPEST));
    assert!(parse(&deep).is_ok());
}
