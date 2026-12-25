/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.909253
+ Revised: 	2026/12/25 15:41:01.672927
*/

use chrono::DateTime;
use data_encoding::HEXLOWER;
use renar_model_auth::{
    HashCost, Hasher, Sealed, fingerprint, looks_like_recovery_code, matching_step,
    new_recovery_codes, new_secret, open_sealed, password_fits, recovery_code_hash, seal,
    secret_link,
};
use serde::Deserialize;

use crate::vectors;

const PASSWORDS: &str = include_str!("../../../../../contract/vectors/passwords.json");
const SECRETS: &str = include_str!("../../../../../contract/vectors/secrets.json");

#[derive(Deserialize)]
struct Tried {
    typed: String,
    hash: String,
    fits: bool,
}

#[derive(Deserialize)]
struct Recorded {
    fingerprint_parts: [String; 3],
    fingerprint: String,
    sealing_key: String,
    sealed_for: i32,
    sealed: String,
    authenticator: String,
    now: f64,
    codes: Vec<(String, Option<i64>)>,
    recovery: Vec<(String, bool, String)>,
}

#[test]
fn a_password_fits_the_hashes_it_fits_in_python() {
    for tried in vectors::<Vec<Tried>>(PASSWORDS) {
        let fits = password_fits(&tried.typed, &tried.hash);
        assert_eq!(
            fits, tried.fits,
            "{:?} against {:?}",
            tried.typed, tried.hash
        );
    }
}

/// Python reads a hash by its version, cost and salt: with those of one of its own hashes, the same text comes out.
#[test]
fn a_hash_made_here_is_the_one_python_makes_from_the_same_salt() {
    let recorded = vectors::<Vec<Tried>>(PASSWORDS);
    for made in recorded
        .iter()
        .filter(|tried| tried.fits && tried.hash.starts_with("$2b$12$"))
    {
        let salt = made
            .hash
            .parse::<bcrypt::HashParts>()
            .expect("a hash")
            .get_salt_raw();
        let here = bcrypt::hash_with_salt(&made.typed, 12, salt).expect("a hash");
        assert_eq!(here.to_string(), made.hash);
    }
    let hasher = Hasher::new(HashCost::REAL);
    let new = hasher.hash("correct horse 1").expect("a hash");
    assert!(new.starts_with("$2b$12$") && password_fits("correct horse 1", &new));
    assert!(hasher.hash(&"x".repeat(73)).is_err());
}

#[test]
fn the_same_codes_fit_the_same_secret() {
    let recorded: Recorded = vectors(SECRETS);
    let now = DateTime::parse_from_str(&recorded.now.to_string(), "%s%.f")
        .expect("a moment")
        .into();
    for (code, step) in recorded.codes {
        assert_eq!(
            matching_step(&recorded.authenticator, &code, now),
            step,
            "{code:?}"
        );
    }
    for (code, looks, hash) in recorded.recovery {
        assert_eq!(looks_like_recovery_code(&code), looks, "{code:?}");
        assert_eq!(recovery_code_hash(&code), hash, "{code:?}");
    }
}

#[test]
fn a_secret_sealed_by_python_opens_for_its_own_account_only() {
    let recorded: Recorded = vectors(SECRETS);
    let bytes = |hex: &str| HEXLOWER.decode(hex.as_bytes()).expect("hexadecimal");
    let (key, sealed) = (bytes(&recorded.sealing_key), bytes(&recorded.sealed));
    let open = |key: &[u8], user_id| {
        open_sealed(
            key,
            Sealed {
                user_id,
                bytes: &sealed,
            },
        )
    };
    assert_eq!(
        open(&key, recorded.sealed_for),
        Some(recorded.authenticator)
    );
    assert_eq!(open(&key, recorded.sealed_for + 1), None);
    assert_eq!(open(&[0; 32], recorded.sealed_for), None);
    assert_eq!(
        open_sealed(
            &key,
            Sealed {
                user_id: 1,
                bytes: b"short"
            }
        ),
        None
    );
}

#[test]
fn an_account_has_the_same_fingerprint_on_both_servers() {
    let recorded: Recorded = vectors(SECRETS);
    let [hash, version, key] = recorded.fingerprint_parts;
    assert_eq!(
        fingerprint(&hash, version.parse().expect("a number"), &key),
        recorded.fingerprint
    );
}

#[test]
fn a_new_authenticator_secret_is_sealed_for_one_account() {
    let (key, secret) = ([7; 32], new_secret());
    assert_eq!(secret.len(), 32);
    assert_ne!(secret, new_secret());
    let bytes = seal(&key, 5, &secret).expect("sealed");
    let open = |user_id| {
        open_sealed(
            &key,
            Sealed {
                user_id,
                bytes: &bytes,
            },
        )
    };
    assert_eq!(open(5), Some(secret));
    assert_eq!(open(6), None);
    assert!(seal(b"short", 5, "x").is_none());
    assert_eq!(
        secret_link("ABC", "ana ñ/b@c"),
        "otpauth://totp/renar:ana%20%C3%B1/b%40c?secret=ABC&issuer=renar"
    );
}

#[test]
fn an_account_gets_ten_recovery_codes_that_differ() {
    let codes = new_recovery_codes();
    let different: std::collections::HashSet<_> = codes.iter().collect();
    assert_eq!((codes.len(), different.len()), (10, 10));
    for code in &codes {
        assert!(looks_like_recovery_code(code) && code.len() == 14, "{code}");
    }
}
