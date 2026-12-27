/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 20:23:27.869241
+ Revised: 	2026/12/27 21:49:22.198827
*/

//! The keys of the names and addresses that the database can't make itself: those with letters
//! outside ASCII, which are folded and replaced by tables that only the program has.

use std::collections::HashMap;

use renar_model_auth::{email_key, username_key};
use sqlx::{Executor, PgConnection};

use super::SchemaError;

/// The change after whose statements they are made.
pub(super) const AFTER: &str = "0008_account_keys";

/// Rows and the keys they are to have.
type Keys = (Vec<i32>, Vec<String>);

/// The statements for one kind of key.
struct Kind {
    /// The rows to make one for, with what it is made from.
    find: &'static str,
    /// Of the rows given, those whose key another one has.
    alike: &'static str,
    set: &'static str,
    /// The key of what was found.
    key: fn(&str) -> String,
    /// What is said of the rows that would have one key.
    refusal: fn(String) -> SchemaError,
}

/// Names with one of the spaces that Python's `str.isspace` knows and NFKC leaves.
const NAMES: Kind = Kind {
    find: r"SELECT id, username_key FROM users
        WHERE username_key ~ '[\u0009-\u000d\u001c-\u0020\u0085\u1680\u2028\u2029]' ORDER BY id",
    alike: "SELECT given.id, other.id FROM unnest($1::int[], $2::text[]) AS given (id, key)
        JOIN users AS other ON other.username_key = given.key AND other.id <> given.id ORDER BY 1",
    set: "UPDATE users SET username_key = given.key
        FROM unnest($1::int[], $2::text[]) AS given (id, key) WHERE users.id = given.id",
    key: username_key,
    refusal: SchemaError::SameName,
};
const ADDRESSES: Kind = Kind {
    find: "SELECT id, email FROM users WHERE email_key IS NULL ORDER BY id",
    alike: "SELECT given.id, other.id FROM unnest($1::int[], $2::text[]) AS given (id, key)
        JOIN users AS other ON other.email_key = given.key ORDER BY 1",
    set: "UPDATE users SET email_key = given.key
        FROM unnest($1::int[], $2::text[]) AS given (id, key) WHERE users.id = given.id",
    key: email_key,
    refusal: SchemaError::SameAddress,
};
/// Names of accounts that are gone, of which two may be the same.
const RELEASED: Kind = Kind {
    find: r"SELECT id, username_key FROM released_usernames
        WHERE username_key ~ '[\u0009-\u000d\u001c-\u0020\u0085\u1680\u2028\u2029]' ORDER BY id",
    alike: "SELECT 0, 0 FROM unnest($1::int[], $2::text[]) WHERE false",
    set: "UPDATE released_usernames SET username_key = given.key
        FROM unnest($1::int[], $2::text[]) AS given (id, key) WHERE released_usernames.id = given.id",
    key: username_key,
    refusal: SchemaError::SameName,
};

impl Kind {
    async fn keys(&self, work: &mut PgConnection) -> Result<Keys, sqlx::Error> {
        let found: Vec<(i32, String)> = sqlx::query_as(self.find).fetch_all(work).await?;
        let made = found.into_iter().map(|(id, text)| (id, (self.key)(&text)));
        Ok(made.unzip())
    }

    /// Each row that has the key of another one, as `3 = 7`: numbers, never what they are called.
    async fn alike(
        &self,
        work: &mut PgConnection,
        (ids, keys): &Keys,
    ) -> Result<String, sqlx::Error> {
        let mut first = HashMap::new();
        let mut pairs = Vec::new();
        for (id, key) in ids.iter().zip(keys) {
            if let Some(other) = first.insert(key, id) {
                pairs.push((*other, *id));
            }
        }
        let others = sqlx::query_as::<_, (i32, i32)>(self.alike)
            .bind(ids)
            .bind(keys);
        pairs.extend(others.fetch_all(work).await?);
        let named = pairs
            .into_iter()
            .map(|(one, other)| format!("{one} = {other}"));
        Ok(named.collect::<Vec<_>>().join("; "))
    }

    /// Writes the keys, unless two would be the same.
    async fn make(&self, work: &mut PgConnection) -> Result<(), SchemaError> {
        let keys = self.keys(work).await?;
        let alike = self.alike(work, &keys).await?;
        if !alike.is_empty() {
            return Err((self.refusal)(alike));
        }
        let set = sqlx::query(self.set).bind(&keys.0).bind(&keys.1);
        set.execute(work).await?;
        Ok(())
    }
}

/// Makes the keys that the change left as they were, and lets no address be without one from then on.
///
/// # Errors
///
/// When two names or two addresses count as the same, or the database fails.
pub(super) async fn make(work: &mut PgConnection) -> Result<(), SchemaError> {
    for kind in [NAMES, RELEASED, ADDRESSES] {
        kind.make(work).await?;
    }
    work.execute("ALTER TABLE users ALTER COLUMN email_key SET NOT NULL")
        .await?;
    Ok(())
}
