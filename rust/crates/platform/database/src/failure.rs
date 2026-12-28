/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.442386
+ Revised: 	2026/12/28 00:57:44.531242
*/

//! Errors of the database, told apart by what a client is answered and safe to log.

use std::fmt;

/// The most of the database's own message that is logged, in characters.
const SHOWN_CHARS: usize = 200;
/// What to do about a connection that TLS, or the lack of it, kept from being made.
const ABOUT_TLS: &str = "; `?sslmode=` in DATABASE_URL says whether to use TLS, such as \
    `?sslmode=disable` or `?sslmode=require`";
const STALE_PLAN: &str = "cached plan must not change result type";

/// What went wrong, as far as an answer depends on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A statement ran into its time limit.
    TimeLimit,
    /// The connection was lost: idle too long in a transaction, or a restart.
    Disconnected,
    /// Another request won a lock both waited for.
    LostLock,
    /// A migration changed a table under a prepared statement.
    StalePlan,
    /// A value doesn't fit its column.
    Unstorable,
    /// Anything else: a bug, or no database at all.
    Other,
}

/// A failed statement. Its text is the SQLSTATE and the first line of the database's message:
/// the lines after it can quote what a row holds.
#[derive(Clone, PartialEq, Eq)]
pub struct Failure {
    kind: Kind,
    summary: String,
    /// The unique index a value was already in.
    duplicate_of: Option<String>,
    /// Whether a rule between rows refused it.
    is_conflict: bool,
    /// Whether somebody else held a lock for longer than it waits.
    is_lock_timeout: bool,
}

impl Failure {
    /// Whether it failed because one of these unique indexes has the value already.
    #[must_use]
    pub fn is_duplicate_of(&self, indexes: &[&str]) -> bool {
        self.duplicate_of
            .as_deref()
            .is_some_and(|index| indexes.contains(&index))
    }

    /// Whether it failed because rows would contradict each other: two that must differ, or one
    /// that points at nothing.
    #[must_use]
    pub const fn is_conflict(&self) -> bool {
        self.is_conflict
    }

    /// Whether it failed because somebody else held a lock for longer than it waits.
    #[must_use]
    pub const fn is_lock_timeout(&self) -> bool {
        self.is_lock_timeout
    }

    /// Whether it failed only because others worked on the same rows, so that it may be tried again.
    #[must_use]
    pub fn gave_way(&self) -> bool {
        self.is_lock_timeout || self.kind == Kind::LostLock
    }

    /// Something was taken by other requests each time it was looked for.
    pub(crate) fn lost_race() -> Self {
        Self {
            kind: Kind::LostLock,
            summary: "other requests made and removed the same row meanwhile".to_owned(),
            duplicate_of: None,
            is_conflict: false,
            is_lock_timeout: false,
        }
    }

    /// What went wrong.
    #[must_use]
    pub const fn kind(&self) -> Kind {
        self.kind
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.summary)
    }
}

impl fmt::Debug for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.summary)
    }
}

impl std::error::Error for Failure {}

fn kind_of(code: &str, message: &str) -> Kind {
    match code {
        "57014" => Kind::TimeLimit,
        // ended by an administrator, a crash or a restart, or for sitting idle in a transaction
        "57P01" | "57P02" | "57P03" | "25P03" => Kind::Disconnected,
        "40P01" | "40001" => Kind::LostLock,
        _ if message.contains(STALE_PLAN) => Kind::StalePlan,
        _ if code.starts_with("22") => Kind::Unstorable,
        _ => Kind::Other,
    }
}

/// The unique index that refused a value, if one did.
fn duplicate_of(error: &sqlx::Error) -> Option<String> {
    let refused = error.as_database_error()?;
    let index = refused
        .constraint()
        .filter(|_| refused.is_unique_violation());
    index.map(str::to_owned)
}

/// The kind of a failure, its SQLSTATE and what may be told of it.
fn read(error: &sqlx::Error) -> (Kind, String, String) {
    let told = |kind, text: String| (kind, "none".to_owned(), text);
    match error {
        sqlx::Error::Database(refused) => {
            let (code, message) = (refused.code().unwrap_or_default(), refused.message());
            (
                kind_of(&code, message),
                code.into_owned(),
                message.to_owned(),
            )
        }
        sqlx::Error::Io(lost) => told(Kind::Disconnected, lost.to_string()),
        // The value itself may be in the text of these.
        sqlx::Error::ColumnDecode { index, .. } => {
            told(Kind::Other, format!("column {index} can't be read"))
        }
        sqlx::Error::Encode(_) => told(Kind::Unstorable, "a value can't be sent".to_owned()),
        sqlx::Error::Decode(_) => told(Kind::Other, "a value can't be read".to_owned()),
        other => told(Kind::Other, other.to_string()),
    }
}

/// Whether the server and the database didn't agree on TLS: the handshake failed, or the rules of
/// `pg_hba.conf`, which can ask for TLS or forbid it, let nobody in this way.
fn is_about_tls(error: &sqlx::Error, code: &str, message: &str) -> bool {
    match error {
        sqlx::Error::Tls(_) => true,
        // What a handshake that fails comes as.
        sqlx::Error::Io(lost) => lost.kind() == std::io::ErrorKind::InvalidData,
        _ => code == "28000" && message.contains("pg_hba.conf"),
    }
}

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        let (kind, code, message) = read(&error);
        let hint = if is_about_tls(&error, &code, &message) {
            ABOUT_TLS
        } else {
            ""
        };
        let first = message.lines().next().unwrap_or_default();
        let first: String = first.chars().take(SHOWN_CHARS).collect();
        Self {
            kind,
            is_conflict: code.starts_with("23"),
            is_lock_timeout: code == "55P03",
            summary: format!("sqlstate {code}: {first}{hint}"),
            duplicate_of: duplicate_of(&error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_about_tls_is_told_from_other_refusals() {
        // Only its kind matters here: that it is neither of the connection nor of the handshake.
        let refused = sqlx::Error::RowNotFound;
        let rule =
            "pg_hba.conf rejects connection for host \"192.0.2.1\", user \"a\", SSL encryption";
        assert!(is_about_tls(&refused, "28000", rule));
        assert!(!is_about_tls(
            &refused,
            "28000",
            "role \"a\" does not exist"
        ));
        assert!(!is_about_tls(&refused, "28P01", "password failed"));
        let lost = |kind| sqlx::Error::Io(std::io::Error::from(kind));
        assert!(is_about_tls(
            &lost(std::io::ErrorKind::InvalidData),
            "none",
            ""
        ));
        assert!(!is_about_tls(
            &lost(std::io::ErrorKind::ConnectionReset),
            "none",
            ""
        ));
    }
}
