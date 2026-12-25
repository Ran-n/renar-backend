/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.313824
+ Revised: 	2026/12/25 15:41:04.841885
*/

//! What may stand before the @-sign.

use super::split::Split;
use super::{Checked, Spaces, TWO_STOPS, check_stops, listed, refuse_unsafe, wrong};

/// A character of a word, full stops aside.
pub(super) fn is_atom(char: char) -> bool {
    char.is_ascii_alphanumeric() || !char.is_ascii() || "_!#$%&'*+-/=?^`{|}~".contains(char)
}

/// Words with single full stops between them.
fn is_dotted_words(text: &str) -> bool {
    text.split('.')
        .all(|word| !word.is_empty() && word.chars().all(is_atom))
}

/// Refuses a part that no mailbox can have.
pub(super) fn check(parts: &Split) -> Checked<()> {
    let local = parts.plain_local.as_str();
    if local.is_empty() {
        return wrong("There must be something before the @-sign.");
    }
    if is_dotted_words(local) {
        return if local.is_ascii() {
            Ok(())
        } else {
            refuse_unsafe(local, Spaces::Refused)
        };
    }
    if parts.is_quoted {
        let is_quotable = |char: char| char >= ' ' && char != '\u{7F}';
        return match listed(local, is_quotable) {
            Some(bad) => wrong(format!(
                "The email address contains invalid characters in quotes before the @-sign: {bad}."
            )),
            None => refuse_unsafe(local, Spaces::Allowed),
        };
    }
    if let Some(bad) = listed(local, |char| is_atom(char) || char == '.') {
        return wrong(format!(
            "The email address contains invalid characters before the @-sign: {bad}."
        ));
    }
    let ends = [
        "An email address cannot start with a period.",
        "An email address cannot have a period immediately before the @-sign.",
    ];
    check_stops(local, '.', ends)?;
    wrong(TWO_STOPS)
}
