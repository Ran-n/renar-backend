/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.975292
+ Revised: 	2026/12/25 14:42:39.463965
*/

use chrono::{DateTime, TimeDelta, Utc};
use renar_model_auth::{
    Access, Challenge, Claimed, Spent, Stage, access_token, fingerprint, issue_challenge,
    read_access, read_challenge,
};
use serde::Deserialize;

use crate::vectors;

const TOKENS: &str = include_str!("../../../../../contract/vectors/tokens.json");
const KEY: &str = "a key only this test signs with";

#[derive(Deserialize)]
struct Recorded {
    key: String,
    now: f64,
    access: Made,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Made {
    user: i32,
    minutes: i64,
    parts: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    parts: Vec<String>,
    user: Option<i32>,
    challenge: bool,
}

fn recorded() -> (Recorded, DateTime<Utc>) {
    let recorded: Recorded = vectors(TOKENS);
    let now = DateTime::parse_from_str(&recorded.now.to_string(), "%s%.f").expect("a moment");
    (recorded, now.into())
}

#[test]
fn both_servers_make_the_same_token() {
    let (recorded, now) = recorded();
    let made = recorded.access;
    assert_eq!(
        access_token(made.user, &recorded.key, (now, made.minutes)),
        made.parts.join(".")
    );
    let read = read_access(&made.parts.join("."), &recorded.key, now).expect("Python's own token");
    assert_eq!(
        read,
        Access {
            user_id: made.user,
            issued_at: Some(recorded.now)
        }
    );
}

#[test]
fn both_servers_accept_and_refuse_the_same_tokens() {
    let (recorded, now) = recorded();
    for case in recorded.cases {
        let token = case.parts.join(".");
        let user = read_access(&token, &recorded.key, now)
            .ok()
            .map(|access| access.user_id);
        assert_eq!(user, case.user, "{} as an access token", case.name);
        let challenge = read_challenge(&token, Stage::Code, (&recorded.key, now));
        // The one without a stage fails later in Python, when the account is looked up.
        let without_stage = case.name == "a challenge in a list";
        assert_eq!(
            challenge.is_ok(),
            case.challenge && !without_stage,
            "{} as a challenge: {challenge:?}",
            case.name
        );
    }
}

#[test]
fn a_password_change_ends_the_tokens_made_before_it() {
    let now = Utc::now();
    let changed = DateTime::from_timestamp_micros(now.timestamp_micros()).expect("a moment");
    let token = access_token(1, KEY, (now, 5));
    let access = read_access(&token, KEY, now).expect("a new token");
    assert!(!access.is_older_than(changed));
    assert!(access.is_older_than(changed + TimeDelta::microseconds(1)));
    assert!(
        Access {
            user_id: 1,
            issued_at: None
        }
        .is_older_than(changed)
    );
}

fn challenge(stage: Stage) -> Challenge<'static> {
    Challenge {
        user_id: 7,
        stage,
        fingerprint: "abc",
    }
}

#[test]
fn a_challenge_opens_its_own_step_for_ten_minutes_and_is_no_access_token() {
    let now = Utc::now();
    let token = issue_challenge(challenge(Stage::Code), KEY, now);
    let read = |stage, later| read_challenge(&token, stage, (KEY, now + TimeDelta::minutes(later)));
    let claimed = read(Stage::Code, 9).expect("still good");
    assert_eq!((claimed.user_id, claimed.fingerprint.as_str()), (7, "abc"));
    assert!(read(Stage::Enrol, 0).is_err());
    assert!(read(Stage::Code, 10).is_err());
    assert!(read_access(&token, KEY, now).is_err());
    assert!(Claimed::is_claimed_by(&token));
    assert!(!Claimed::is_claimed_by(&access_token(7, KEY, (now, 5))));
}

#[test]
fn a_challenge_signs_in_once() {
    let (now, spent) = (Utc::now(), Spent::default());
    let read =
        |token: &str| read_challenge(token, Stage::Code, (KEY, now)).expect("a good challenge");
    let first = read(&issue_challenge(challenge(Stage::Code), KEY, now));
    let other = read(&issue_challenge(challenge(Stage::Code), KEY, now));
    assert!(spent.spend(&first, now));
    assert!(spent.contains(&first) && !spent.spend(&first, now));
    assert!(!spent.contains(&other) && spent.spend(&other, now));
}

#[test]
fn a_fingerprint_changes_with_the_password_and_the_authenticator() {
    let first = fingerprint("hash", 1, KEY);
    assert_ne!(first, fingerprint("other", 1, KEY));
    assert_ne!(first, fingerprint("hash", 2, KEY));
    assert_ne!(first, fingerprint("hash", 1, "other"));
}
