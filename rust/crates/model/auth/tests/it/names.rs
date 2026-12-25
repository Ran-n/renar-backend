/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.833041
+ Revised: 	2026/12/25 15:41:01.614712
*/

use std::collections::BTreeMap;

use renar_model_auth::{NameProblem, normalize_email, read_address, username_key};
use serde::Deserialize;

use crate::vectors;

const NAMES: &str = include_str!("../../../../../contract/vectors/names.json");

/// What Python made of one text typed as an address.
#[derive(Deserialize)]
struct Address {
    typed: String,
    stored: Option<String>,
    reason: Option<String>,
}

#[derive(Deserialize)]
struct Recorded {
    keys: BTreeMap<String, String>,
    key_digests: Vec<String>,
    key_digests_between_letters: Vec<String>,
    emails: BTreeMap<String, String>,
    addresses: Vec<Address>,
    problems: BTreeMap<String, Option<String>>,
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
    let email = |char| normalize_email(&format!("A{char}"));
    assert_eq!(
        first_difference(&recorded.email_digests, block, email),
        None
    );
}

/// A refusal of an encoded name that can't be decoded, without which letter was wrong: only
/// Python's library tells.
fn without_letter(reason: &str) -> String {
    let start = reason
        .split_once("not valid IDNA (")
        .map(|(start, _)| start);
    start.unwrap_or(reason).to_owned()
}

#[test]
fn the_same_texts_are_addresses_and_the_others_are_refused_in_the_same_words() {
    let recorded: Recorded = vectors(NAMES);
    let differences: Vec<String> = recorded
        .addresses
        .into_iter()
        .filter_map(|address| {
            let Address {
                typed,
                stored,
                reason,
            } = address;
            let python = stored.ok_or_else(|| without_letter(&reason.unwrap_or_default()));
            let rust = read_address(&typed).map_err(|problem| without_letter(&problem.0));
            (python != rust).then(|| format!("{typed:?}: {python:?}, here {rust:?}"))
        })
        .collect();
    assert!(differences.is_empty(), "{differences:#?}");
}

#[test]
fn the_same_new_names_are_refused() {
    let recorded: Recorded = vectors(NAMES);
    for (name, problem) in recorded.problems {
        let here = NameProblem::of(&name).map(|problem| problem.to_string());
        assert_eq!(here, problem, "{name:?}");
    }
}
