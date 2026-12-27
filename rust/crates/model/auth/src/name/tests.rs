/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 20:22:52.757947
+ Revised: 	2026/12/27 23:59:21.975962
*/

//! The keys over every character there is. Those of names are compared with what Python made, spaces aside.

use serde::Deserialize;

use super::{NameProblem, email_key, spaced_key, typed_email, username_key};
use crate::unicode::is_space;

const NAMES: &str = include_str!("../../../../../contract/vectors/names.json");

#[derive(Deserialize)]
struct Recorded {
    key_digests: Vec<String>,
    key_digests_between_letters: Vec<String>,
    block: usize,
}

fn every_char() -> Vec<char> {
    ('\0'..=char::MAX).collect()
}

/// The first block of Unicode where `make` differs from what Python made, if any.
fn first_difference(
    recorded: &[String],
    block: usize,
    make: impl Fn(char) -> String,
) -> Option<usize> {
    let all = every_char();
    assert_eq!(all.len().div_ceil(block), recorded.len());
    all.chunks(block).zip(recorded).position(|(chars, digest)| {
        let forms: Vec<String> = chars.iter().map(|char| make(*char)).collect();
        !blake3::hash(forms.join("\n").as_bytes())
            .to_hex()
            .starts_with(digest.as_str())
    })
}

#[test]
fn every_character_of_a_name_is_folded_as_python_does() {
    let recorded: Recorded = serde_json::from_str(NAMES).expect("a recorded file");
    let alone = |char: char| spaced_key(&char.to_string());
    let differs = first_difference(&recorded.key_digests, recorded.block, alone);
    assert_eq!(differs, None);
    let between = |char| spaced_key(&format!("a{char}b"));
    let digests = &recorded.key_digests_between_letters;
    assert_eq!(first_difference(digests, recorded.block, between), None);
}

/// `0008_account_keys` makes the new keys of stored names from their old ones: the server by this rule, and the
/// database, for those in ASCII, by taking the spaces out.
#[test]
fn a_new_key_can_be_made_from_the_old_one() {
    // Not the syllables and ideographs, which are many and never change.
    let is_plain = |char: &char| matches!(u32::from(*char), 0x3400..=0xD7A3 | 0xE000..=0xF8FF | 0x1_7000..=0x1_8CFF | 0x2_0000..);
    for char in every_char().into_iter().filter(|char| !is_plain(char)) {
        let name = format!("a{char} \u{301}b {char}e");
        let (old, key) = (spaced_key(&name), username_key(&name));
        assert_eq!(username_key(&old), key, "{name:?}");
        assert_eq!(username_key(&key), key, "{name:?}");
        if old.is_ascii() {
            assert_eq!(old.replace(is_space, ""), key, "{name:?}");
        }
    }
}

#[test]
fn names_that_differ_by_spaces_are_one() {
    for name in [
        "Ada Lovelace",
        "ada  lovelace ",
        "a\u{a0}dalove\u{3000}lace",
    ] {
        assert_eq!(username_key(name), "adalovelace", "{name:?}");
    }
}

#[test]
fn only_letters_outside_ascii_are_taken_for_what_they_look_like() {
    let own = [
        "john1@example.com",
        "johnl@example.com",
        "modern@example.com",
        "modem@example.com",
        "o0|@example.com",
        "josé@example.com",
    ];
    for address in own {
        assert_eq!(email_key(address), address);
    }
    for (address, alike) in [
        ("j\u{43e}hn1@example.com", "john1@example.com"),
        ("\u{ff4a}ohn1@ex\u{430}mple.com", "john1@example.com"),
        ("jos\u{435}\u{301}@example.com", "josé@example.com"),
        ("John1@Example.com", "john1@example.com"),
    ] {
        assert_eq!(email_key(address), alike, "{address:?}");
    }
}

#[test]
fn the_key_of_an_address_is_its_own_key() {
    for char in every_char() {
        let key = email_key(&format!("a{char}e{char}\u{301}@example.com"));
        assert_eq!(email_key(&key), key, "{char:?}");
        if char.is_ascii() {
            let plain = email_key(&format!("a{char}@b"));
            assert_eq!(plain, format!("a{}@b", char.to_ascii_lowercase()));
        }
    }
}

#[test]
fn an_address_is_read_as_the_sign_up_reads_it() {
    let stored = [
        (" Ana@Example.com ", Some("ana@example.com")),
        ("jose\u{301}@example.com", Some("jos\u{e9}@example.com")),
        ("ana@xn--bcher-kva.example", Some("ana@bücher.example")),
        ("ana", None),
        ("ana@b", None),
    ];
    for (typed, address) in stored {
        assert_eq!(typed_email(typed).as_deref(), address, "{typed:?}");
    }
}

/// The sign-in tells a name from an address by the sign, and compares keys.
#[test]
fn no_name_has_a_letter_that_counts_as_the_sign_of_an_address() {
    for sign in ['@', '\u{ff20}', '\u{fe6b}'] {
        let name = format!("ana{sign}example.com");
        assert_eq!(username_key(&name), username_key("ana@example.com"));
        assert_eq!(NameProblem::of(&name), Some(NameProblem::At), "{sign:?}");
    }
    for sign in every_char() {
        let name = format!("a{sign}b");
        if username_key(&name).contains('@') {
            assert_eq!(NameProblem::of(&name), Some(NameProblem::At), "{sign:?}");
        }
    }
}
