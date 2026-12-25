/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:55.424677
+ Revised: 	2026/12/25 19:06:52.378637
*/

//! Writing pages. Whatever a person wrote is escaped, because the templates escape everything
//! that they aren't told to leave.

use std::fmt::{self, Write};

use askama::Template;
use askama::filters::Escaper;
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{ApiError, plain};

use crate::stop::Shown;

const HTML: &str = "text/html; charset=utf-8";

/// Escapes the five signs that mean something in a page, also between quotes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Escaped;

impl Escaper for Escaped {
    fn write_escaped_str<W: Write>(&self, mut page: W, text: &str) -> fmt::Result {
        let mut rest = text;
        while let Some(place) = rest.find(['&', '<', '>', '"', '\'']) {
            let (before, sign) = rest.split_at(place);
            page.write_str(before)?;
            page.write_str(match sign.as_bytes().first() {
                Some(b'&') => "&amp;",
                Some(b'<') => "&lt;",
                Some(b'>') => "&gt;",
                Some(b'"') => "&quot;",
                _ => "&#x27;",
            })?;
            rest = sign.get(1..).unwrap_or_default();
        }
        page.write_str(rest)
    }
}

/// What is around the content of a page.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    /// Where the panel is.
    pub root: &'a str,
    /// The page's name.
    pub title: &'a str,
    /// Its sign, as HTML.
    pub icon: &'static str,
}

/// Where a page leads back to.
#[derive(Debug, Clone)]
pub struct Back<'a> {
    /// What the page's bar says.
    pub name: &'a str,
    /// The page before this one.
    pub link: String,
    /// What the link in the bar says.
    pub pill: &'a str,
    /// What the link above the content says.
    pub label: &'a str,
}

impl<'a> Back<'a> {
    /// The usual one, from the page called `name` to the one called `label`.
    pub const fn to(name: &'a str, link: String, label: &'a str) -> Self {
        Self {
            name,
            link,
            pill: label,
            label,
        }
    }
}

/// A page with its status.
pub fn show(status: StatusCode, page: &impl Template) -> Shown {
    let written = page.render();
    let html =
        written.map_err(|error| ApiError::Crash(format!("a page can't be made: {error}")))?;
    Ok(plain(status, HTML, html))
}

/// A page that goes well.
pub fn show_ok(page: &impl Template) -> Shown {
    show(StatusCode::OK, page)
}

/// A moment as people read it, such as "16 Jul 2026 09:05".
pub fn stamp(at: &DateTime<Utc>) -> String {
    at.format("%-d %b %Y %H:%M").to_string()
}

/// The same for one that may never have come.
pub fn some_stamp(at: Option<&DateTime<Utc>>) -> String {
    at.map_or_else(|| "—".to_owned(), stamp)
}

/// A moment as a table sorts it.
pub fn sortable(at: Option<&DateTime<Utc>>) -> String {
    at.map_or_else(String::new, |at| {
        at.format("%Y-%m-%dT%H:%M:%S%.6f+00:00").to_string()
    })
}

/// What a form asks before it is sent, for its `onsubmit`; `[]` in it is filled with a name. The
/// name is a JavaScript string there, inside of an attribute that the page escapes.
pub fn confirm(question: &str, name: &str) -> String {
    let question = question.replacen("[]", &format!("[{name}]"), 1);
    format!("return confirm({})", serde_json::Value::from(question))
}

/// The letter in place of a picture that isn't there.
pub fn first_letter(name: &str) -> String {
    let first = name.chars().next();
    first.map_or_else(String::new, |first| first.to_uppercase().collect())
}

/// How a name of the database reads: `tv_show` as "tv show".
pub fn spaced(name: &str) -> String {
    name.replace('_', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_person_wrote_is_escaped() {
        let mut page = String::new();
        let text = "<b>\"é\" & 'co'</b>";
        Escaped
            .write_escaped_str(&mut page, text)
            .expect("a string takes everything");
        let expected = "&lt;b&gt;&quot;é&quot; &amp; &#x27;co&#x27;&lt;/b&gt;";
        assert_eq!(page, expected);
    }

    #[test]
    fn a_moment_is_written_day_first() {
        let at = DateTime::from_timestamp(1_784_192_700, 0).expect("a moment");
        assert_eq!(stamp(&at), "16 Jul 2026 09:05");
        assert_eq!(some_stamp(None), "—");
    }

    #[test]
    fn a_name_cant_leave_the_question_it_is_in() {
        let question = confirm("Ban []? []", r#"a"b\')"#);
        assert_eq!(question, r#"return confirm("Ban [a\"b\\')]? []")"#);
        assert_eq!(first_letter("élan"), "É");
        assert_eq!(first_letter(""), "");
    }
}
