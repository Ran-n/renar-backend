/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.439467
+ Revised: 	2026/12/27 23:59:21.811766
*/

//! Which new names are refused outright: those with characters nobody sees, and those that mix
//! alphabets that don't belong together ("highly restrictive" in UTS #39).

use std::collections::HashSet;
use std::sync::LazyLock;

use unicode_normalization::UnicodeNormalization;

use super::username_key;
use crate::unicode::{is_refused, only_char};

const SCRIPTS: &str =
    include_str!("../../../../../../src/renar_backend/users/unicode/18.0.0/Scripts.txt");
/// What goes with any alphabet: digits, punctuation, combining marks.
const ANYWHERE: [&str; 3] = ["Common", "Inherited", "Unknown"];
/// The mixes that are allowed: Japanese, Chinese and Korean, each with Latin.
const MIXES: [&[&str]; 3] = [
    &["Latin", "Han", "Hiragana", "Katakana"],
    &["Latin", "Han", "Bopomofo"],
    &["Latin", "Han", "Hangul"],
];

type Script = (char, char, &'static str);

static TABLE: LazyLock<Vec<Script>> = LazyLock::new(|| {
    let mut scripts: Vec<_> = SCRIPTS.lines().filter_map(script_line).collect();
    scripts.sort_unstable();
    scripts
});

/// `0041..005A ; Latin # …`
fn script_line(line: &'static str) -> Option<Script> {
    let (span, name) = line.split('#').next()?.split_once(';')?;
    let (first, last) = span.split_once("..").unwrap_or((span, span));
    Some((only_char(first)?, only_char(last)?, name.trim()))
}

fn script(char: char) -> &'static str {
    let after = TABLE.partition_point(|(first, _, _)| *first <= char);
    let found = after.checked_sub(1).and_then(|place| TABLE.get(place));
    found
        .filter(|(_, last, _)| char <= *last)
        .map_or("Unknown", |(_, _, name)| name)
}

fn mixes_alphabets(name: &str) -> bool {
    let scripts: HashSet<_> = name
        .nfkc()
        .map(script)
        .filter(|script| !ANYWHERE.contains(script))
        .collect();
    let fits = |mix: &&[&str]| scripts.iter().all(|script| mix.contains(script));
    scripts.len() > 1 && !MIXES.iter().any(fits)
}

/// Why a new name is refused, whoever has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NameProblem {
    /// It would pass for an address in the sign-in's one field.
    #[error("Username must not contain @")]
    At,
    /// It has characters nobody sees, or nothing else.
    #[error("Username must not contain invisible or control characters")]
    Invisible,
    /// It could pass for somebody else's.
    #[error("Username must not mix alphabets, such as Latin with Cyrillic or Greek")]
    MixedAlphabets,
}

impl NameProblem {
    /// What is wrong with a name, if anything.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        // By the key, which the sign-in compares: a letter that looks like the sign counts as it.
        let key = username_key(name);
        if key.contains('@') {
            Some(Self::At)
        } else if name.chars().any(is_refused) || key.is_empty() {
            Some(Self::Invisible)
        } else {
            mixes_alphabets(name).then_some(Self::MixedAlphabets)
        }
    }
}
