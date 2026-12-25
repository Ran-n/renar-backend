/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.465467
+ Revised: 	2026/12/25 16:38:27.028913
*/

//! What makes two usernames the same name, which names are refused, and the stored form of an
//! e-mail address.
//!
//! The letter tables are the Python server's own: `data/folding.txt`, written by `scripts/unicode_tables.py`, and
//! Unicode's list of look-alikes, which both servers read from `src/renar_backend/users/unicode`.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use unicode_normalization::UnicodeNormalization;

pub use problem::NameProblem;

use crate::unicode::{lower, only_char, pair, strip};

mod problem;

const FOLDING: &str = include_str!("../data/folding.txt");
const LOOK_ALIKES: &str =
    include_str!("../../../../../src/renar_backend/users/unicode/18.0.0/confusables.txt");
/// A look-alike's prototype can have a look-alike of its own: fold until nothing changes, at most this often.
const MAX_ROUNDS: usize = 8;
/// Characters nobody sees that aren't in Unicode's category Cf.
const INVISIBLE: [(char, char); 8] = [
    ('\u{34F}', '\u{34F}'),
    ('\u{115F}', '\u{1160}'),
    ('\u{17B4}', '\u{17B5}'),
    ('\u{180B}', '\u{180F}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{FE00}', '\u{FE0F}'),
    ('\u{FFA0}', '\u{FFA0}'),
    ('\u{E0100}', '\u{E01EF}'),
];

struct Tables {
    folds: HashMap<char, String>,
    hidden: HashSet<char>,
    prototypes: HashMap<char, String>,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables {
    folds: FOLDING
        .lines()
        .filter_map(|line| line.strip_prefix("fold;"))
        .filter_map(pair)
        .collect(),
    hidden: FOLDING
        .lines()
        .filter_map(|line| line.strip_prefix("hidden;"))
        .filter_map(only_char)
        .collect(),
    prototypes: LOOK_ALIKES
        .lines()
        .filter_map(|line| pair(line.split('#').next()?))
        .collect(),
});

fn is_seen(char: char) -> bool {
    !TABLES.hidden.contains(&char)
        && !INVISIBLE
            .iter()
            .any(|(first, last)| (*first..=*last).contains(&char))
}

/// Each character replaced by what the table has for it.
fn mapped(text: &str, table: &HashMap<char, String>) -> String {
    text.chars()
        .fold(String::with_capacity(text.len()), |mut whole, char| {
            match table.get(&char) {
                Some(other) => whole.push_str(other),
                None => whole.push(char),
            }
            whole
        })
}

/// A text without the difference between capital and small letters, by the Unicode of the Python
/// server: `Straße` and `STRASSE` are one.
#[must_use]
pub fn casefold(text: &str) -> String {
    mapped(text, &TABLES.folds)
}

fn fold(text: &str) -> String {
    let seen: String = text.nfkc().filter(|char| is_seen(*char)).collect();
    casefold(strip(&seen))
}

/// The "skeleton" of UTS #39: every look-alike letter replaced by its prototype.
fn skeleton(text: &str) -> String {
    mapped(&text.nfd().collect::<String>(), &TABLES.prototypes)
        .nfd()
        .collect()
}

/// The form two names share when they count as the same name: letter case, invisible characters, spaces around it and
/// look-alike letters make no difference. A key is its own key.
#[must_use]
pub fn username_key(name: &str) -> String {
    let mut key = fold(name);
    for _ in 0..MAX_ROUNDS {
        let folded = fold(&skeleton(&key));
        if folded == key {
            break;
        }
        key = folded;
    }
    key
}

/// The stored form of an e-mail address.
#[must_use]
pub fn normalize_email(email: &str) -> String {
    lower(strip(email))
}
