/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.370781
+ Revised: 	2026/12/25 15:41:04.909943
*/

//! Cutting an address at its @-sign, which may be hidden in quotes.

use unicode_normalization::UnicodeNormalization;

use super::{Checked, Spaces, listed, refuse_unsafe, wrong};
use crate::unicode::shown;

/// How many characters after one can combine with it.
const NEAR: usize = 32;

/// The parts of an address.
#[derive(Debug, Clone)]
pub(super) struct Split {
    /// What is before the @-sign, as written.
    pub(super) local: String,
    /// The same without its quotes.
    pub(super) plain_local: String,
    /// Whether it had quotes.
    pub(super) is_quoted: bool,
    /// What is after the @-sign.
    pub(super) domain: String,
    /// Whether a name and angle brackets, or the brackets alone, were round it.
    pub(super) is_named: bool,
}

/// A sign that a mark after it turns into another one is no sign.
fn stands_alone(chars: &[char], place: usize) -> bool {
    let near = &chars[place..chars.len().min(place + NEAR)];
    near.iter().copied().nfc().next() == chars.get(place).copied()
}

/// The place of the first of `signs` outside quotes.
fn find_unquoted(chars: &[char], signs: &[char]) -> Option<usize> {
    let (mut is_inside, mut is_escaped) = (false, false);
    for (place, char) in chars.iter().enumerate() {
        if !stands_alone(chars, place) {
            continue;
        }
        if is_inside {
            is_inside = *char != '"' || is_escaped;
            is_escaped = *char == '\\' && !is_escaped;
        } else if *char == '"' {
            is_inside = true;
        } else if signs.contains(char) {
            return Some(place);
        }
    }
    None
}

fn cut(text: &str, signs: &[char]) -> Checked<(String, String)> {
    let chars: Vec<char> = text.chars().collect();
    let Some(place) = find_unquoted(&chars, signs) else {
        return wrong(if text.contains('＠') {
            "The email address has the \"full-width\" at-sign (@) character instead of a regular at-sign."
        } else if text.contains('﹫') {
            "The email address has the \"small commercial at\" character instead of a regular at-sign."
        } else {
            "An email address must have an @-sign."
        });
    };
    let (left, right) = chars.split_at(place);
    Ok((left.iter().collect(), right.iter().collect()))
}

/// The text without quotes round it, and whether it had them.
fn unquoted(text: &str) -> Checked<(String, bool)> {
    let Some(inside) = text.strip_prefix('"') else {
        return Ok((text.to_owned(), false));
    };
    let mut plain = String::new();
    let mut chars = inside.chars();
    while let Some(char) = chars.next() {
        match char {
            '\\' => plain.extend(chars.next()),
            '"' => {
                let after: Vec<String> = chars.map(shown).collect();
                if after.is_empty() {
                    break;
                }
                let after = after.join(", ");
                return wrong(format!(
                    "Extra character(s) found after close quote: {after}"
                ));
            }
            _ => plain.push(char),
        }
    }
    Ok((plain, true))
}

/// The address between the brackets that `right` starts with.
fn unbracketed<'a>(left: &str, right: &'a str) -> Checked<&'a str> {
    let (name, is_quoted) = unquoted(left.trim_end_matches(crate::unicode::is_space))?;
    let is_plain = |char| (super::local::is_atom(char) && char.is_ascii()) || char == ' ';
    if let Some(bad) = listed(&name, is_plain).filter(|_| !is_quoted) {
        return wrong(format!(
            "The display name contains invalid characters when not quoted: {bad}."
        ));
    }
    refuse_unsafe(&name, Spaces::Allowed)?;
    if !right.contains('>') {
        return wrong(
            "An open angle bracket at the start of the email address has to be followed by a \
             close angle bracket at the end.",
        );
    }
    let inside = right.trim_end_matches(' ').strip_suffix('>');
    inside.map_or_else(
        || wrong("There can't be anything after the email address."),
        |inside| Ok(&inside[1..]),
    )
}

/// Cuts an address in its parts.
pub(super) fn split(address: &str) -> Checked<Split> {
    let (left, right) = cut(address, &['@', '<'])?;
    let is_named = right.starts_with('<');
    let (local, domain) = if is_named {
        cut(unbracketed(&left, &right)?, &['@'])?
    } else {
        (left, right)
    };
    let (plain_local, is_quoted) = unquoted(&local)?;
    let domain = domain.strip_prefix('@').unwrap_or(&domain).to_owned();
    Ok(Split {
        local,
        plain_local,
        is_quoted,
        domain,
        is_named,
    })
}
