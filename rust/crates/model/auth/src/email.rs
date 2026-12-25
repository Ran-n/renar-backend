/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.191756
+ Revised: 	2026/12/25 15:41:04.716756
*/

//! Which texts are e-mail addresses, by the rules of the Python server's `email-validator`, down
//! to the wording of a refusal: a person reads it in the app.

mod domain;
mod local;
mod split;

use unicode_normalization::UnicodeNormalization;

use crate::unicode::{is_mark, is_refused, is_space, is_wide_space, lower, shown, strip};
use split::{Split, split};

/// Longer than any address, and than any check here should be run on.
const LONGEST_TEXT: usize = 2048;
/// In bytes, as it is sent.
const LONGEST_ADDRESS: usize = 254;
/// Mailboxes that are the same in capitals everywhere (RFC 2142).
const SAME_IN_CAPITALS: [&str; 15] = [
    "info",
    "marketing",
    "sales",
    "support",
    "abuse",
    "noc",
    "security",
    "postmaster",
    "hostmaster",
    "usenet",
    "news",
    "webmaster",
    "www",
    "uucp",
    "ftp",
];

/// Why a text isn't an address, in words for whoever typed it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct AddressProblem(pub String);

type Checked<T> = Result<T, AddressProblem>;

fn wrong<T>(reason: impl Into<String>) -> Checked<T> {
    Err(AddressProblem(reason.into()))
}

/// The characters that don't fit, each once, as a refusal names them.
fn listed(text: &str, fits: impl Fn(char) -> bool) -> Option<String> {
    let mut bad: Vec<String> = text
        .chars()
        .filter(|char| !fits(*char))
        .map(shown)
        .collect();
    bad.sort_unstable();
    bad.dedup();
    (!bad.is_empty()).then(|| bad.join(", "))
}

/// Refuses characters that would show an address as another one, or as nothing.
fn refuse_unsafe(text: &str, may_have_spaces: Spaces) -> Checked<()> {
    let is_unsafe = |(place, char): (usize, char)| {
        let is_loose_mark = place == 0 && is_mark(char);
        let is_bad_space = may_have_spaces == Spaces::Refused && is_wide_space(char);
        (is_loose_mark || is_bad_space || is_refused(char)).then_some(char)
    };
    let mut bad: Vec<char> = text.chars().enumerate().filter_map(is_unsafe).collect();
    bad.sort_unstable();
    bad.dedup();
    if bad.is_empty() {
        return Ok(());
    }
    let shown: Vec<String> = bad.into_iter().map(shown).collect();
    let shown = shown.join(", ");
    wrong(format!(
        "The email address contains unsafe characters: {shown}."
    ))
}

/// Whether a text may have spaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spaces {
    Allowed,
    Refused,
}

/// Full stops, and in a domain hyphens, can't be just anywhere. `ends` are the refusals of one
/// at the start and at the end.
fn check_stops(text: &str, sign: char, ends: [&str; 2]) -> Checked<()> {
    let [at_start, at_end] = ends;
    if text.ends_with(sign) {
        wrong(at_end)
    } else if text.starts_with(sign) {
        wrong(at_start)
    } else {
        Ok(())
    }
}

const TWO_STOPS: &str = "An email address cannot have two periods in a row.";

/// `(3 characters too many)`
fn excess(length: usize, limit: usize) -> String {
    let more = length - limit;
    let plural = if more > 1 { "s" } else { "" };
    format!("({more} character{plural} too many)")
}

/// The address inside `Some Name <address>`, or the whole text when it isn't written so.
fn inside_brackets(text: &str) -> &str {
    let trimmed = strip(text);
    let whole = || {
        let inner = trimmed.strip_suffix('>')?;
        let start = if inner.starts_with('"') {
            let close = inner.rmatch_indices('"').map(|(place, _)| place);
            close.filter(|place| *place >= 2).find_map(|place| {
                let rest = inner[place + 1..].trim_start_matches(is_space);
                rest.starts_with('<').then(|| inner.len() - rest.len())
            })?
        } else {
            let start = inner.find('<')?;
            let is_name = |char: char| {
                char.is_alphanumeric() || is_space(char) || "_.!#$%&'*+-/=?^`{|}~".contains(char)
            };
            inner[..start].chars().all(is_name).then_some(start)?
        };
        Some(&inner[start + 1..]).filter(|address| !address.is_empty())
    };
    whole().unwrap_or(text)
}

/// The address in a text, its domain in small letters.
///
/// # Errors
///
/// Why it isn't one.
pub fn read_address(text: &str) -> Checked<String> {
    if text.chars().count() > LONGEST_TEXT {
        return wrong(format!("Length must not exceed {LONGEST_TEXT} characters"));
    }
    if text.contains(['\r', '\n']) {
        return wrong("Carriage return and line feed characters are not allowed");
    }
    let parts = split(strip(inside_brackets(text)))?;
    let local = local_part(&parts)?;
    if parts.domain.is_empty() {
        return wrong("There must be something after the @-sign.");
    }
    if parts.domain.starts_with('[') && parts.domain.ends_with(']') {
        return wrong("A bracketed IP address after the @-sign is not allowed here.");
    }
    let domain = domain::check(&parts.domain)?;
    let address = format!("{local}@{}", domain.shown);
    let sent = format!("{local}@{}", domain.sent);
    check_length(
        &format!("{}@{}", parts.local, parts.domain),
        [&address, &sent],
    )?;
    if parts.is_named {
        return wrong(
            "A display name and angle brackets around the email address are not permitted here.",
        );
    }
    Ok(address)
}

/// The part before the @-sign, in its normal form.
fn local_part(parts: &Split) -> Checked<String> {
    local::check(parts)?;
    let normal: String = parts.plain_local.nfc().collect();
    if normal != parts.plain_local {
        let again = Split {
            plain_local: normal.clone(),
            ..parts.clone()
        };
        local::check(&again).map_err(|AddressProblem(why)| {
            AddressProblem(format!("After Unicode normalization: {why}"))
        })?;
    }
    if parts.is_quoted {
        return wrong("Quoting the part before the @-sign is not allowed here.");
    }
    let small = lower(&normal);
    let is_same = normal.is_ascii() && SAME_IN_CAPITALS.contains(&small.as_str());
    Ok(if is_same { small } else { normal })
}

fn check_length(given: &str, [address, sent]: [&str; 2]) -> Checked<()> {
    let limit = LONGEST_ADDRESS;
    if given.len() > limit {
        let reason = if given.is_ascii() {
            excess(given.len(), limit)
        } else {
            uncertain_excess(given)
        };
        return wrong(format!("The email address is too long {reason}."));
    }
    let forms = [
        (address, "after normalization"),
        (
            sent,
            "when the part after the @-sign is converted to IDNA ASCII",
        ),
    ];
    for (form, when) in forms {
        if form.len() > limit {
            let more = form.len() - limit;
            let plural = if more > 1 { "s" } else { "" };
            return wrong(format!(
                "The email address is too long {when} ({more} byte{plural} too many)."
            ));
        }
    }
    Ok(())
}

/// How many characters are too many when each takes one byte or several.
fn uncertain_excess(given: &str) -> String {
    let more = given.len() - LONGEST_ADDRESS;
    let widest = given.chars().map(char::len_utf8).max().unwrap_or(1);
    let least = (more / widest).max(1);
    let plural = if more > 1 { "s" } else { "" };
    if least == more {
        format!("({more} character{plural} too many)")
    } else {
        format!("({least}-{more} character{plural} too many)")
    }
}
