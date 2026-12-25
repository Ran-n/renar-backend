/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.923590
+ Revised: 	2026/12/25 16:38:38.233956
*/

//! The people of a title.

use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::fields::{number, text_cut};

/// How many of the cast are stored; the page of the credits has them all.
pub const MOST_CAST: usize = 20;
const LONGEST_NAME: usize = 200;
const LONGEST_TEXT: usize = 300;

/// Someone in the credits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credited {
    /// The catalogue's number.
    pub tmdb_id: i32,
    /// The name.
    pub name: String,
    /// The file of their photo.
    pub profile_path: Option<String>,
    /// The part they play.
    pub character: Option<String>,
}

fn read(one: &Map<String, Value>) -> Option<Credited> {
    Some(Credited {
        tmdb_id: number(one.get("id"))?,
        name: text_cut(one.get("name"), LONGEST_NAME)?,
        profile_path: text_cut(one.get("profile_path"), LONGEST_TEXT),
        character: text_cut(one.get("character"), LONGEST_TEXT),
    })
}

/// The people of a list, each once and in its order. An entry without a number or a name is
/// passed over.
#[must_use]
pub fn credited<'a>(
    list: impl IntoIterator<Item = &'a Map<String, Value>>,
    most: usize,
) -> Vec<Credited> {
    let mut seen = HashSet::new();
    list.into_iter()
        .filter_map(read)
        .filter(|one| seen.insert(one.tmdb_id))
        .take(most)
        .collect()
}
