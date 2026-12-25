/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.442386
+ Revised: 	2026/12/25 14:35:54.442386
*/

//! Errors of the database, told apart by what a client is answered and safe to log.

use std::fmt;

/// The most of the database's own message that is logged, in characters.
const SHOWN_CHARS: usize = 200;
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
}

impl Failure {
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

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        let (kind, code, message) = match &error {
            sqlx::Error::Database(refused) => {
                let code = refused.code().unwrap_or_default().into_owned();
                (
                    kind_of(&code, refused.message()),
                    code,
                    refused.message().to_owned(),
                )
            }
            sqlx::Error::Io(lost) => (Kind::Disconnected, String::new(), lost.to_string()),
            // The value itself may be in the text of these.
            sqlx::Error::ColumnDecode { index, .. } => (
                Kind::Other,
                String::new(),
                format!("column {index} can't be read"),
            ),
            sqlx::Error::Encode(_) => (
                Kind::Unstorable,
                String::new(),
                "a value can't be sent".to_owned(),
            ),
            sqlx::Error::Decode(_) => (
                Kind::Other,
                String::new(),
                "a value can't be read".to_owned(),
            ),
            other => (Kind::Other, String::new(), other.to_string()),
        };
        let first: String = message
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(SHOWN_CHARS)
            .collect();
        let code = if code.is_empty() { "none" } else { &code };
        Self {
            kind,
            summary: format!("sqlstate {code}: {first}"),
        }
    }
}
