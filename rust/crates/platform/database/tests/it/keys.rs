/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 21:29:42.909457
+ Revised: 	2026/12/27 21:49:22.262176
*/

//! The keys that say which names and which addresses are the same, made for the accounts that were
//! there and kept by whoever writes an address.

use renar_model_auth::{email_key, username_key};
use renar_platform_database::{History, NewAccount, SchemaError};
use renar_test_database::TestSchema;

use crate::{done, made, made_at_baseline};

/// The key of a name as versions before `0008_account_keys` made it: spaces inside it count.
const OLD: [(&str, &str, &str); 6] = [
    ("Ada Lovelace", "ada lovelace", "Ada@example.com"),
    (
        "Bea\u{a0}\u{3000}Ruiz",
        "bea  ruiz",
        "jos\u{e9}@example.com",
    ),
    ("e \u{301}va", "e \u{301}va", "j\u{43e}hn1@example.com"),
    ("cai", "cai", "johnl@example.com"),
    // A letter that has no small form in one piece, so its key has it in two.
    (
        "\u{1e96}a \u{1e96}o",
        "h\u{331}a h\u{331}o",
        "h@example.com",
    ),
    ("dora", "dora", "ana@b\u{fc}cher.example"),
];
const KEYS: &str = "SELECT username_key || ' ' || email_key FROM users ORDER BY id";

/// Makes the accounts, the first with number 1.
async fn fill(schema: &TestSchema, accounts: &[(&str, &str, &str)]) {
    for (place, (name, key, email)) in accounts.iter().enumerate() {
        let (id, email) = (place + 1, email.to_lowercase());
        let add = format!(
            "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
                VALUES ({id}, '{name}', '{key}', '{email}', 'x', now());
            INSERT INTO released_usernames (username, username_key, released_at)
                VALUES ('{name}', '{key}', now())"
        );
        schema.run(&add).await;
    }
}

#[tokio::test]
async fn stored_accounts_get_the_keys_that_the_server_looks_for() {
    let (schema, database) = made_at_baseline().await;
    fill(&schema, &OLD).await;
    database.migrate(History::OURS).await.expect("all of them");
    let keys = OLD.map(|(name, _, email)| format!("{} {}", username_key(name), email_key(email)));
    assert_eq!(schema.lines(KEYS).await, keys);
    let released = "SELECT username_key FROM released_usernames ORDER BY id";
    let names = OLD.map(|(name, _, _)| username_key(name));
    assert_eq!(schema.lines(released).await, names);
    let mut work = database.begin().await.expect("a transaction");
    for (id, (name, _, email)) in (1..).zip(OLD) {
        let by_name = work.account_by_key(&username_key(name)).await;
        let by_email = work.account_by_email(&email_key(email)).await;
        for found in [by_name, by_email] {
            assert_eq!(found.expect("a look").map(|one| one.id), Some(id), "{name}");
        }
    }
    drop(work);
    done((schema, database)).await;
}

/// The refusal of accounts that are one now, after which nothing is changed.
async fn refused(accounts: &[(&str, &str, &str)]) -> String {
    let (schema, database) = made_at_baseline().await;
    fill(&schema, accounts).await;
    let refused = database.migrate(History::OURS).await;
    let refused: SchemaError = refused.expect_err("two are one");
    let revision = schema.lines("SELECT version_num FROM alembic_version");
    assert_eq!(revision.await, [renar_platform_database::BASELINE]);
    done((schema, database)).await;
    refused.to_string()
}

#[tokio::test]
async fn accounts_that_would_be_one_are_named_by_number_and_stop_it() {
    let names = [
        ("ada b", "ada b", "one@example.com"),
        ("cai", "cai", "two@example.com"),
        ("a dab", "a dab", "three@example.com"),
    ];
    let told = refused(&names).await;
    assert!(
        told.contains("0008_account_keys") && told.contains("1 = 3"),
        "{told}"
    );
    assert!(told.contains("rename") && !told.contains("ada"), "{told}");
    let names = [
        ("\u{e9}va b", "\u{e9}va b", "one@example.com"),
        ("\u{e9}vab", "\u{e9}vab", "two@example.com"),
        ("\u{e9} vab", "\u{e9} vab", "three@example.com"),
    ];
    let told = refused(&names).await;
    assert!(
        told.contains("rename") && told.contains("1 = 3") && told.contains("1 = 2"),
        "{told}"
    );
    let addresses = [
        ("ana", "ana", "john@example.com"),
        ("bea", "bea", "j\u{43e}hn@example.com"),
        ("cai", "cai", "jos\u{e9}@example.com"),
        ("dora", "dora", "j\u{43e}s\u{e9}@example.com"),
    ];
    let told = refused(&addresses).await;
    assert!(told.contains("3 = 4") && told.contains("2 = 1"), "{told}");
    assert!(!told.contains("example.com"), "{told}");
}

fn account<'a>(name: &'a str, (email, key): (&'a str, &'a str)) -> NewAccount<'a> {
    NewAccount {
        username: name,
        username_key: name,
        email,
        email_key: key,
        password_hash: "x",
        is_waved_through: false,
        terms_accepted_at: None,
    }
}

/// Of an address that looks like somebody's, none is free until they leave it.
#[tokio::test]
async fn an_address_is_free_again_when_its_account_moves_or_goes() {
    let (schema, database) = made().await;
    let (own, alike) = ("john@example.com", "j\u{43e}hn@example.com");
    let key = email_key(alike);
    assert_eq!(key, own);
    let mut work = database.begin().await.expect("a transaction");
    let first = work.add_account(&account("ana", (own, own))).await;
    let first = first.expect("an account");
    assert!(work.email_is_taken(&key).await.expect("a look"));
    work.commit().await.expect("it is kept");
    let mut work = database.begin().await.expect("a transaction");
    let twin = work.add_account(&account("bea", (alike, &key))).await;
    let twin = twin.expect_err("the index has it");
    assert!(twin.is_duplicate_of(renar_platform_database::EMAIL_INDEXES));
    drop(work);
    let mut work = database.begin().await.expect("a transaction");
    let other = "other@example.com";
    let moved = work.replace_email(first, (other, other)).await;
    moved.expect("it moves");
    assert!(!work.email_is_taken(&key).await.expect("a look"));
    let second = work.add_account(&account("bea", (alike, &key))).await;
    let second = second.expect("it is free");
    work.remove_account(second).await.expect("it goes");
    assert!(!work.email_is_taken(&key).await.expect("a look"));
    drop(work);
    done((schema, database)).await;
}
