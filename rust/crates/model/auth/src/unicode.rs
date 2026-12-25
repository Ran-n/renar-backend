/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.500964
+ Revised: 	2026/12/25 15:41:05.034180
*/

//! What the characters of Unicode 16.0 are, from tables the Python server's own Unicode wrote
//! (`scripts/unicode_tables.py`). Names and addresses are stored in a form made from them, so a
//! newer toolchain or library must not change what they say.

use std::collections::HashMap;
use std::sync::LazyLock;

const LETTERS: &str = include_str!("../data/letters.txt");
const NAMES: &str = include_str!("../data/names.txt");
const CAPITAL_SIGMA: char = 'Σ';

/// Runs of characters, in order.
#[derive(Default)]
struct Spans(Vec<(char, char)>);

impl Spans {
    fn read(kind: &str) -> Self {
        let spans = LETTERS.lines().filter_map(|line| {
            let (first, last) = line
                .strip_prefix(kind)?
                .strip_prefix(';')?
                .split_once("..")?;
            Some((only_char(first)?, only_char(last)?))
        });
        Self(spans.collect())
    }

    fn contains(&self, char: char) -> bool {
        let after = self.0.partition_point(|(first, _)| *first <= char);
        after
            .checked_sub(1)
            .and_then(|place| self.0.get(place))
            .is_some_and(|(_, last)| char <= *last)
    }
}

struct Letters {
    small: HashMap<char, String>,
    cased: Spans,
    skipped: Spans,
    refused: Spans,
    space: Spans,
    mark: Spans,
    dotted: Spans,
    domain: Spans,
}

static TABLES: LazyLock<Letters> = LazyLock::new(|| Letters {
    small: LETTERS
        .lines()
        .filter_map(|line| line.strip_prefix("lower;"))
        .filter_map(pair)
        .collect(),
    cased: Spans::read("cased"),
    skipped: Spans::read("skipped"),
    refused: Spans::read("refused"),
    space: Spans::read("space"),
    mark: Spans::read("mark"),
    dotted: Spans::read("dotted"),
    domain: Spans::read("domain"),
});

/// `0041;0061 0062;…`: a character and the text that stands for it.
pub(crate) fn pair(line: &str) -> Option<(char, String)> {
    let mut fields = line.split(';');
    Some((only_char(fields.next()?)?, text(fields.next()?)?))
}

pub(crate) fn text(points: &str) -> Option<String> {
    let char_of = |point: &str| u32::from_str_radix(point, 16).ok().and_then(char::from_u32);
    points.split_whitespace().map(char_of).collect()
}

pub(crate) fn only_char(points: &str) -> Option<char> {
    // Half of a pair is no character here, but a run of refused ones may begin or end at one.
    let point = u32::from_str_radix(points.trim(), 16).ok()?;
    match point {
        0xD800..0xDC00 => Some('\u{D7FF}'),
        0xDC00..0xE000 => Some('\u{E000}'),
        _ => char::from_u32(point),
    }
}

/// Python's `str.strip`, which also takes the four separators U+001C to U+001F for spaces.
#[must_use]
pub fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Whether Python takes the character for a space.
#[must_use]
pub fn is_space(char: char) -> bool {
    char.is_whitespace() || ('\u{1C}'..='\u{1F}').contains(&char)
}

/// Whether a capital sigma between these two is the last letter of its word, which has a small
/// form of its own.
fn ends_word(before: &[char], after: &[char]) -> bool {
    let is_met = |char: &&char| !TABLES.skipped.contains(**char);
    let cased = |char: Option<&char>| char.is_some_and(|char| TABLES.cased.contains(*char));
    cased(before.iter().rev().find(is_met)) && !cased(after.iter().find(is_met))
}

/// Python's `str.lower`.
#[must_use]
pub fn lower(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut small = String::with_capacity(text.len());
    for (place, char) in chars.iter().enumerate() {
        let (before, after) = (&chars[..place], &chars[place + 1..]);
        match TABLES.small.get(char) {
            _ if *char == CAPITAL_SIGMA && ends_word(before, after) => small.push('ς'),
            Some(form) => small.push_str(form),
            None => small.push(*char),
        }
    }
    small
}

/// Whether a character is a control, invisible, private, unassigned, or a break between lines.
pub(crate) fn is_refused(char: char) -> bool {
    TABLES.refused.contains(char)
}

/// Whether it is a space of any width.
pub(crate) fn is_wide_space(char: char) -> bool {
    TABLES.space.contains(char)
}

/// Whether it combines with the character before it.
pub(crate) fn is_mark(char: char) -> bool {
    TABLES.mark.contains(char)
}

/// Whether it stands for a text with a full stop in it.
pub(crate) fn has_stop(char: char) -> bool {
    TABLES.dotted.contains(char)
}

/// Whether a domain name may hold it.
pub(crate) fn is_domain_letter(char: char) -> bool {
    TABLES.domain.contains(char)
}

/// A character as Python's address check shows it: itself in quotes, or its name.
pub(crate) fn shown(char: char) -> String {
    match char {
        '\\' => "\"\\\"".to_owned(),
        '\'' => "\"'\"".to_owned(),
        _ if is_refused(char) || is_wide_space(char) || is_mark(char) => name_of(char),
        _ => format!("'{char}'"),
    }
}

fn name_of(char: char) -> String {
    let point = u32::from(char);
    let start = format!("{point:04X};");
    let named = NAMES.lines().find_map(|line| line.strip_prefix(&start));
    named.map_or_else(
        || {
            if point < 0xFFFF {
                format!("U+{point:04X}")
            } else {
                format!("U+{point:08X}")
            }
        },
        str::to_owned,
    )
}
