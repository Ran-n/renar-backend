/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:55.424677
+ Revised: 	2026/12/25 17:57:55.424677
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
}
