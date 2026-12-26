/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:50:53.972502
+ Revised: 	2026/12/26 01:26:08.214118
*/

//! Accounts with a role in the panel.

use sqlx::FromRow;

use super::named::named;
use crate::{Result, Work};

named! {
    /// What an account may do in the panel.
    PanelRole {
        /// Everything.
        Admin = "admin",
        /// Moderation only.
        Moderator = "moderator",
    }
}

/// An account with a role.
#[derive(Clone, FromRow)]
pub struct Holder {
    /// The account's id.
    pub user_id: i32,
    /// Its name.
    pub username: String,
    /// The hash of its password.
    pub password_hash: String,
    /// Its role.
    #[sqlx(try_from = "String")]
    pub role: PanelRole,
    /// The version of its authenticator, 0 when it never had one.
    pub version: i32,
    /// Whether its authenticator is on.
    pub has_authenticator: bool,
    /// Whether it is neither banned nor about to be deleted.
    pub may_sign_in: bool,
}

/// What a number in a request names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Belonging {
    /// An account.
    Account,
    /// A comment.
    Comment,
    /// A review.
    Review,
    /// A moderation decision.
    Decision,
}

const HOLDER: &str = "SELECT u.id AS user_id, u.username, u.password_hash, a.role,
        coalesce(t.version, 0) AS version, t.secret_enc IS NOT NULL AS has_authenticator,
        NOT u.banned AND u.deletion_requested_at IS NULL AS may_sign_in
    FROM users u JOIN admin_accounts a ON a.user_id = u.id
    LEFT JOIN user_authenticators t ON t.user_id = u.id";

impl Work {
    /// Whether anyone can sign in to the panel.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn has_role_holders(&mut self) -> Result<bool> {
        let any = "SELECT EXISTS (SELECT FROM admin_accounts)";
        Ok(sqlx::query_scalar(any).fetch_one(&mut *self.0).await?)
    }

    /// The account, if it has a role.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn holder(&mut self, id: i32) -> Result<Option<Holder>> {
        let find = format!("{HOLDER} WHERE u.id = $1");
        let find = sqlx::query_as(sqlx::AssertSqlSafe(find)).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The account of this name, by its key, if it has a role.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn holder_by_key(&mut self, key: &str) -> Result<Option<Holder>> {
        let find = format!("{HOLDER} WHERE u.username_key = $1");
        let find = sqlx::query_as(sqlx::AssertSqlSafe(find)).bind(key);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The role of each of these accounts that has one.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn roles_of(&mut self, ids: &[i32]) -> Result<Vec<(i32, PanelRole)>> {
        let find = "SELECT user_id, role FROM admin_accounts WHERE user_id = ANY($1)";
        let find = sqlx::query_as::<_, (i32, String)>(find).bind(ids);
        let found = find.fetch_all(&mut *self.0).await?;
        let known = |(id, name): (i32, String)| Some((id, PanelRole::named(&name)?));
        Ok(found.into_iter().filter_map(known).collect())
    }

    /// Those of these comments beneath which, at any depth, somebody with a role wrote, other than
    /// this account.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn answered_by_holders(&mut self, comments: &[i32], but: i32) -> Result<Vec<i32>> {
        let find = "WITH RECURSIVE beneath AS (
                SELECT parent_id AS top, id, user_id FROM comments WHERE parent_id = ANY($1)
                UNION ALL SELECT top, reply.id, reply.user_id
                FROM beneath JOIN comments AS reply ON reply.parent_id = beneath.id)
            SELECT DISTINCT top FROM beneath JOIN admin_accounts USING (user_id)
            WHERE user_id <> $2";
        let find = sqlx::query_scalar(find).bind(comments).bind(but);
        Ok(find.fetch_all(&mut *self.0).await?)
    }

    /// Whether this is an account with a role, or belongs to one. What isn't there doesn't.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn is_role_holders(&mut self, what: Belonging, id: i64) -> Result<bool> {
        let find = match what {
            Belonging::Account => {
                "SELECT EXISTS (SELECT FROM admin_accounts WHERE user_id = $1::bigint::integer)"
            }
            Belonging::Comment => {
                "SELECT EXISTS (SELECT FROM comments JOIN admin_accounts USING (user_id)
                    WHERE comments.id = $1::bigint::integer)"
            }
            Belonging::Review => {
                "SELECT EXISTS (SELECT FROM reviews JOIN admin_accounts USING (user_id)
                    WHERE reviews.id = $1::bigint::integer)"
            }
            Belonging::Decision => {
                "SELECT EXISTS (SELECT FROM moderation_decisions JOIN admin_accounts USING (user_id)
                    WHERE moderation_decisions.id = $1::bigint::integer)"
            }
        };
        let find = sqlx::query_scalar(find).bind(id);
        Ok(find.fetch_one(&mut *self.0).await?)
    }
}
