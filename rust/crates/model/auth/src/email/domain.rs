/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.255719
+ Revised: 	2026/12/25 15:41:04.785806
*/

//! What may stand after the @-sign: a domain name that mail can reach.

use idna::uts46::{AsciiDenyList, DnsLength, Hyphens, Uts46};

use super::{Checked, Spaces, TWO_STOPS, check_stops, excess, listed, refuse_unsafe, wrong};
use crate::unicode::{has_stop, is_domain_letter, is_refused, is_wide_space};

const LONGEST: usize = 253;
const LONGEST_LABEL: usize = 63;
/// Python's library also says which letter: no app shows that part.
const UNREADABLE: &str = "The part after the @-sign is not valid IDNA (it can't be decoded).";
/// Names no mail can be sent to.
const RESERVED: [&str; 6] = ["arpa", "invalid", "local", "localhost", "onion", "test"];
/// Characters the rules of domain names drop or replace, though they look like refused ones.
const REPLACED: [(char, char); 8] = [
    ('\u{AD}', '\u{AD}'),
    ('\u{200B}', '\u{200D}'),
    ('\u{2010}', '\u{2023}'),
    ('\u{2027}', '\u{2027}'),
    ('\u{202F}', '\u{2060}'),
    ('\u{2064}', '\u{2064}'),
    ('\u{FF0E}', '\u{FF0E}'),
    ('\u{1BCA0}', '\u{1BCA3}'),
];

/// A domain name in its two forms.
pub(super) struct Domain {
    /// With its own letters, as it is stored.
    pub(super) shown: String,
    /// In ASCII, as it is sent.
    pub(super) sent: String,
}

fn is_host_char(char: char) -> bool {
    char.is_ascii_alphanumeric() || matches!(char, '-' | '.') || !char.is_ascii()
}

fn is_usable(char: char) -> bool {
    let is_replaced = REPLACED
        .iter()
        .any(|(first, last)| (*first..=*last).contains(&char));
    is_replaced || !(is_refused(char) || is_wide_space(char) || has_stop(char))
}

fn refuse_chars(text: &str, fits: fn(char) -> bool, when: &str) -> Checked<()> {
    listed(text, fits).map_or(Ok(()), |bad| {
        wrong(format!(
            "The part after the @-sign contains invalid characters{when}: {bad}."
        ))
    })
}

/// Full stops and hyphens where no name has them.
fn check_places(domain: &str) -> Checked<()> {
    let ends = |sign: &str| {
        [
            format!("An email address cannot have a {sign} immediately after the @-sign."),
            format!("An email address cannot end with a {sign}."),
        ]
    };
    let [start, end] = ends("period");
    check_stops(domain, '.', [&start, &end])?;
    if domain.contains("..") {
        return wrong(TWO_STOPS);
    }
    let [start, end] = ends("hyphen");
    check_stops(domain, '-', [&start, &end])?;
    if domain.contains(".-") || domain.contains("-.") {
        return wrong("An email address cannot have a period and a hyphen next to each other.");
    }
    let is_odd = |label: &str| {
        let chars: Vec<char> = label.chars().take(4).collect();
        chars.get(2..) == Some(&['-', '-']) && !label.to_ascii_lowercase().starts_with("xn")
    };
    if domain.split('.').any(is_odd) {
        return wrong(
            "An email address cannot have two letters followed by two dashes immediately after \
             the @-sign or after a period, except Punycode.",
        );
    }
    Ok(())
}

/// The first letter of a label that no domain name may have.
fn refuse_letters(domain: &str) -> Checked<()> {
    for label in domain.split('.') {
        let bad = label
            .chars()
            .enumerate()
            .find(|(_, char)| !is_domain_letter(*char));
        if let Some((place, char)) = bad {
            let (point, place) = (u32::from(char), place + 1);
            return wrong(format!(
                "The part after the @-sign is invalid (Codepoint U+{point:04X} at position \
                 {place} of '{label}' not allowed)."
            ));
        }
    }
    Ok(())
}

fn both_forms(domain: &str) -> Checked<Domain> {
    let rules = Uts46::new();
    let (shown, valid) = rules.to_unicode(domain.as_bytes(), AsciiDenyList::EMPTY, Hyphens::Allow);
    if valid.is_err() {
        return wrong(UNREADABLE);
    }
    refuse_chars(&shown, is_host_char, " after Unicode normalization")?;
    check_places(&shown)?;
    refuse_letters(&shown)?;
    let sent = rules.to_ascii(
        shown.as_bytes(),
        AsciiDenyList::EMPTY,
        Hyphens::Allow,
        DnsLength::Ignore,
    );
    let Ok(sent) = sent else {
        return wrong(UNREADABLE);
    };
    Ok(Domain {
        sent: sent.into_owned(),
        shown: shown.into_owned(),
    })
}

/// Checks what follows the @-sign.
pub(super) fn check(domain: &str) -> Checked<Domain> {
    let length = domain.chars().count();
    if length > LONGEST {
        let reason = excess(length, LONGEST);
        return wrong(format!(
            "The email address is too long after the @-sign {reason}."
        ));
    }
    refuse_chars(domain, is_host_char, "")?;
    refuse_unsafe(domain, Spaces::Refused)?;
    refuse_chars(domain, is_usable, "")?;
    let forms = both_forms(domain)?;
    check_sent(&forms.sent)?;
    Ok(forms)
}

fn check_sent(sent: &str) -> Checked<()> {
    if sent.len() > LONGEST {
        let more = sent.len() - LONGEST;
        let plural = if more == 1 { "" } else { "s" };
        return wrong(format!(
            "The email address is too long after the @-sign ({more} byte{plural} too many after \
             IDNA encoding)."
        ));
    }
    if let Some(label) = sent.split('.').find(|label| label.len() > LONGEST_LABEL) {
        let reason = excess(label.len(), LONGEST_LABEL);
        return wrong(format!(
            "After the @-sign, periods cannot be separated by so many characters {reason}."
        ));
    }
    if !sent.contains('.') {
        return wrong("The part after the @-sign is not valid. It should have a period.");
    }
    if !sent.ends_with(|last: char| last.is_ascii_alphabetic()) {
        return wrong(
            "The part after the @-sign is not valid. It is not within a valid top-level domain.",
        );
    }
    let is_under = |name: &&str| {
        sent.strip_suffix(*name)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    };
    if RESERVED.iter().any(is_under) {
        return wrong(
            "The part after the @-sign is a special-use or reserved name that cannot be used \
             with email.",
        );
    }
    Ok(())
}
