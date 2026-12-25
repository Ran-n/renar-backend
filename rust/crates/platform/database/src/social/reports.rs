/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:33.815295
+ Revised: 	2026/12/25 17:13:15.664890
*/

//! Reports to the moderators. One for each reporter and thing; nothing is hidden by them.

use chrono::Utc;

use crate::{Result, Work};

/// What can be reported, by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reported {
    /// A comment.
    Comment(i64),
    /// A review.
    Review(i64),
    /// A profile.
    Account(i64),
}

impl Reported {
    const fn add(self) -> (&'static str, i64) {
        match self {
            Self::Comment(id) => (
                "INSERT INTO comment_reports (comment_id, user_id, reason, created_at)
                    SELECT $1::bigint::integer, $2, $3, $4::timestamptz WHERE NOT EXISTS
                        (SELECT FROM comment_reports
                            WHERE comment_id = $1::bigint::integer AND user_id = $2)
                    ON CONFLICT ON CONSTRAINT uq_comment_report DO NOTHING",
                id,
            ),
            Self::Review(id) => (
                "INSERT INTO review_reports (review_id, reporter_id, reason, created_at)
                    SELECT $1::bigint::integer, $2, $3, $4::timestamptz WHERE NOT EXISTS
                        (SELECT FROM review_reports
                            WHERE review_id = $1::bigint::integer AND reporter_id = $2)
                    ON CONFLICT ON CONSTRAINT uq_review_report DO NOTHING",
                id,
            ),
            Self::Account(id) => (
                "INSERT INTO user_reports (reported_user_id, reporter_id, reason, created_at)
                    SELECT $1::bigint::integer, $2, $3, $4::timestamptz WHERE NOT EXISTS
                        (SELECT FROM user_reports
                            WHERE reported_user_id = $1::bigint::integer AND reporter_id = $2)
                    ON CONFLICT ON CONSTRAINT uq_user_report DO NOTHING",
                id,
            ),
        }
    }

    const fn remove(self) -> (&'static str, i64) {
        match self {
            Self::Comment(id) => (
                "DELETE FROM comment_reports WHERE comment_id = $1::bigint::integer
                    AND user_id = $2",
                id,
            ),
            Self::Review(id) => (
                "DELETE FROM review_reports WHERE review_id = $1::bigint::integer
                    AND reporter_id = $2",
                id,
            ),
            Self::Account(id) => (
                "DELETE FROM user_reports WHERE reported_user_id = $1::bigint::integer
                    AND reporter_id = $2",
                id,
            ),
        }
    }
}

impl Work {
    /// Stores a report. False when the reporter reported it before.
    ///
    /// # Errors
    ///
    /// When the database fails, or what is reported was deleted.
    pub async fn report(&mut self, what: Reported, reporter: i32, reason: &str) -> Result<bool> {
        let (add, id) = what.add();
        let add = sqlx::query(add).bind(id).bind(reporter).bind(reason);
        let added = add.bind(Utc::now()).execute(&mut *self.0).await?;
        Ok(added.rows_affected() > 0)
    }

    /// Takes a report back. Whether there was one.
    ///
    /// # Errors
    ///
    /// When the database fails, or the number fits nothing.
    pub async fn take_report_back(&mut self, what: Reported, reporter: i32) -> Result<bool> {
        let (remove, id) = what.remove();
        let remove = sqlx::query(remove).bind(id).bind(reporter);
        let removed = remove.execute(&mut *self.0).await?;
        Ok(removed.rows_affected() > 0)
    }
}
