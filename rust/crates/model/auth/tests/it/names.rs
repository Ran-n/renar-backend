/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.833041
+ Revised: 	2026/12/25 14:35:52.833041
*/

use std::collections::BTreeMap;

use renar_model_auth::{normalize_email, username_key};
use serde::Deserialize;

use crate::vectors;

const NAMES: &str = include_str!("../../../../../contract/vectors/names.json");

/// Capitals of Unicode 17, which this Rust has a small letter for and the recording Python
/// doesn't know at all. No address holds one: signing up refuses unassigned characters.
const NEW_CAPITALS: [std::ops::RangeInclusive<char>; 4] = [
    '\u{A7CE}'..='\u{A7CE}',
    '\u{A7D2}'..='\u{A7D2}',
    '\u{A7D4}'..='\u{A7D4}',
    '\u{16EA0}'..='\u{16EB8}',
];

#[derive(Deserialize)]
struct Recorded {
    keys: BTreeMap<String, String>,
    key_digests: Vec<String>,
    key_digests_between_letters: Vec<String>,
    emails: BTreeMap<String, String>,
    email_digests: Vec<String>,
    block: usize,
}

/// The first block of Unicode where `make` differs from what Python made, if any.
fn first_difference(
    recorded: &[String],
    block: usize,
    make: impl Fn(char) -> String,
) -> Option<usize> {
    let all: Vec<char> = ('\0'..=char::MAX).collect();
    assert_eq!(all.len().div_ceil(block), recorded.len());
    all.chunks(block).zip(recorded).position(|(chars, digest)| {
        let forms: Vec<String> = chars.iter().map(|char| make(*char)).collect();
        !blake3::hash(forms.join("\n").as_bytes())
            .to_hex()
            .starts_with(digest.as_str())
    })
}

#[test]
fn names_and_addresses_have_the_same_form_on_both_servers() {
    let recorded: Recorded = vectors(NAMES);
    for (name, key) in recorded.keys {
        assert_eq!(username_key(&name), key, "{name:?}");
        assert_eq!(username_key(&key), key, "a key is its own key");
    }
    for (email, stored) in recorded.emails {
        assert_eq!(normalize_email(&email), stored, "{email:?}");
    }
}

#[test]
fn every_character_of_unicode_is_folded_the_same() {
    let recorded: Recorded = vectors(NAMES);
    let block = recorded.block;
    assert_eq!(
        first_difference(&recorded.key_digests, block, |char| username_key(
            &char.to_string()
        )),
        None
    );
    let between = |char| username_key(&format!("a{char}b"));
    assert_eq!(
        first_difference(&recorded.key_digests_between_letters, block, between),
        None
    );
    let email = |char| {
        let address = format!("A{char}");
        if NEW_CAPITALS.iter().any(|range| range.contains(&char)) {
            return address.replace('A', "a");
        }
        normalize_email(&address)
    };
    assert_eq!(
        first_difference(&recorded.email_digests, block, email),
        None
    );
}
