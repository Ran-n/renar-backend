/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:03.168719
+ Revised: 	2026/12/25 16:38:38.601892
*/

//! Names as they are stored and compared.

use std::collections::HashSet;

use renar_model_auth::{is_space, strip};
use unicode_normalization::UnicodeNormalization;

use crate::Author;
use crate::fields::cut;

const LONGEST_GENRE: usize = 100;
const LONGEST_AUTHOR: usize = 300;

/// The genres worth keeping, each once.
#[must_use]
pub fn distinct_genres(names: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let names = names.iter().map(|name| cut(strip(name), LONGEST_GENRE));
    names
        .filter(|name| !name.is_empty() && seen.insert(name.clone()))
        .collect()
}

/// An author's name: composed letters, one space between words. Capitals stay as they are, since
/// how people write their name is part of it.
fn author_name(name: &str) -> String {
    let name: String = name.nfc().collect();
    let words = name.split(is_space).filter(|word| !word.is_empty());
    cut(&words.collect::<Vec<_>>().join(" "), LONGEST_AUTHOR)
}

/// The authors worth keeping, each once: by the catalogue's id, or by name without one.
#[must_use]
pub fn distinct_authors(authors: &[Author]) -> Vec<Author> {
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for author in authors {
        let id = author.open_library_id.clone();
        let name = author_name(&author.name);
        let key = id
            .clone()
            .map_or_else(|| (None, name.clone()), |id| (Some(id), String::new()));
        if !name.is_empty() && seen.insert(key) {
            kept.push(Author {
                name,
                open_library_id: id,
            });
        }
    }
    kept
}
