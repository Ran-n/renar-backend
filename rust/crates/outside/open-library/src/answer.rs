/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:31:06.907768
+ Revised: 	2026/12/27 02:03:31.882642
*/

//! What is asked for and what comes back, or why nothing does.

use renar_outside_http::Reply;
use serde_json::{Map, Value};

/// Why there is no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OpenLibraryError {
    /// It has no such work, edition or cover.
    #[error("Open Library has no such thing")]
    NotFound,
    /// It can't be reached, or answers nonsense.
    #[error("Open Library is unavailable")]
    Unavailable,
}

/// Over which time the works read most are counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    /// A day.
    Day,
    /// A year: the nearest there is to a list of the popular ones.
    Year,
}

impl Period {
    /// Both.
    pub const ALL: [Self; 2] = [Self::Day, Self::Year];

    pub(crate) const fn path(self) -> &'static str {
        match self {
            Self::Day => "/trending/daily.json",
            Self::Year => "/trending/yearly.json",
        }
    }
}

/// The size of a cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverSize {
    /// About 180 pixels wide.
    Medium,
    /// Up to 500.
    Large,
}

impl CoverSize {
    /// The letter that names it.
    #[must_use]
    pub const fn letter(self) -> char {
        match self {
            Self::Medium => 'M',
            Self::Large => 'L',
        }
    }
}

pub type Result<T> = std::result::Result<T, OpenLibraryError>;

/// The object an answer is.
pub fn body(path: &str, reply: &Reply) -> Result<Map<String, Value>> {
    if reply.status == 404 {
        return Err(OpenLibraryError::NotFound);
    }
    if reply.status != 200 {
        tracing::warn!("Open Library answered HTTP {} for {path}", reply.status);
        return Err(OpenLibraryError::Unavailable);
    }
    let Some(Value::Object(answer)) = reply.json() else {
        tracing::warn!("Open Library answered no JSON object for {path}");
        return Err(OpenLibraryError::Unavailable);
    };
    Ok(answer)
}

/// The list an answer must have: without it the answer is broken, not empty.
pub fn list<'a>(answer: &'a Map<String, Value>, name: &str, path: &str) -> Result<&'a [Value]> {
    let list = answer.get(name).and_then(Value::as_array);
    list.map(Vec::as_slice).ok_or_else(|| {
        tracing::warn!("Open Library answered {path} without {name:?}");
        OpenLibraryError::Unavailable
    })
}
