/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.465467
+ Revised: 	2026/12/28 04:43:53.735557
*/

//! What makes two usernames the same name and two e-mail addresses the same address, which names are
//! refused, and the stored form of an address. Which texts are addresses is `email.rs`'s to say.
//!
//! The letter tables are the Python server's own: `data/folding.txt`, written by `scripts/unicode_tables.py`, and
//! Unicode's list of look-alikes, which both servers read from `src/renar_backend/users/unicode`.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use unicode_normalization::UnicodeNormalization;

pub use problem::NameProblem;

use crate::email::read_address;
use crate::unicode::{is_space, lower, only_char, pair, strip};

mod problem;
#[cfg(test)]
mod tests;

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

/// Changes a text over and over until it stays the same.
fn settled(mut text: String, change: impl Fn(&str) -> String) -> String {
    for _ in 0..MAX_ROUNDS {
        let changed = change(&text);
        if changed == text {
            break;
        }
        text = changed;
    }
    text
}

/// The key that the Python server makes: spaces inside a name count.
fn spaced_key(name: &str) -> String {
    settled(fold(name), |key| fold(&skeleton(key)))
}

/// The form two names share when they count as the same name: letter case, invisible characters, spaces and look-alike
/// letters make no difference. A key is its own key.
///
/// It is stored. Whoever changes it writes a migration that makes the stored ones again, as `0008_account_keys` did.
#[must_use]
pub fn username_key(name: &str) -> String {
    let key = spaced_key(name);
    if key.contains(is_space) {
        spaced_key(&key.replace(is_space, ""))
    } else {
        key
    }
}

fn email_fold(text: &str) -> String {
    let folded = casefold(&text.nfkc().collect::<String>());
    let mut alike = String::with_capacity(folded.len());
    for char in folded.nfd() {
        match TABLES.prototypes.get(&char).filter(|_| !char.is_ascii()) {
            Some(other) => alike.push_str(other),
            None => alike.push(char),
        }
    }
    alike.nfc().collect()
}

/// The form two addresses share when they count as the same address: letter case makes no difference, nor does a letter
/// outside ASCII that looks like another. Letters of ASCII are never taken for each other, because `john1@` and `johnl@`
/// can be two people. A key is its own key, and is stored, like that of a name.
#[must_use]
pub fn email_key(email: &str) -> String {
    settled(email.to_owned(), email_fold)
}

/// What the server keeps of where it mailed a code, to count those to one address.
#[must_use]
pub fn email_hash(email: &str) -> [u8; 32] {
    blake3::hash(email_key(email).as_bytes()).into()
}

/// The stored form of an e-mail address.
#[must_use]
pub fn normalize_email(email: &str) -> String {
    lower(strip(email))
}

/// The stored form of the address in a text that someone typed, by the rule of the sign-up; `None` when it is none.
#[must_use]
pub fn typed_email(text: &str) -> Option<String> {
    let address = read_address(text).ok()?;
    Some(normalize_email(&address))
}
