/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.462058
+ Revised: 	2026/12/25 22:13:11.788604
*/

//! Roles in the admin panel.

use chrono::{DateTime, Utc};

use crate::panel::PanelRole;
use crate::{Result, Work};

impl Work {
    /// Whether this account is the only admin who can sign in: a banned one can't, so it doesn't
    /// count. The admins' rows stay locked until the transaction ends, always all of them in one
    /// order, so two changes at once can't leave none.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn is_last_admin(&mut self, id: i32) -> Result<bool> {
        let lock = "SELECT user_id FROM admin_accounts WHERE role = 'admin'
            ORDER BY user_id FOR UPDATE";
        let admins: Vec<i32> = sqlx::query_scalar(lock).fetch_all(&mut *self.0).await?;
        if !admins.contains(&id) {
            return Ok(false);
        }
        let others = "SELECT NOT EXISTS
            (SELECT FROM users WHERE id = ANY($1) AND id <> $2 AND NOT banned)";
        let others = sqlx::query_scalar(others).bind(&admins).bind(id);
        Ok(others.fetch_one(&mut *self.0).await?)
    }

    /// Gives an account a role: `admin` or `moderator`. Who may have one is the caller's to check.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_role(&mut self, id: i32, role: &str) -> Result<()> {
        let set = "INSERT INTO admin_accounts (user_id, role, granted_at) VALUES ($1, $2, $3)
            ON CONFLICT (user_id) DO UPDATE SET role = $2";
        let set = sqlx::query(set).bind(id).bind(role).bind(Utc::now());
        set.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The account's role, its row locked until the transaction ends. Take
    /// [`Work::is_last_admin`] first: every change of a role locks the admins before anything else.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn lock_role(&mut self, id: i32) -> Result<Option<PanelRole>> {
        let lock = "SELECT role FROM admin_accounts WHERE user_id = $1 FOR UPDATE";
        let lock = sqlx::query_scalar::<_, String>(lock).bind(id);
        let role = lock.fetch_optional(&mut *self.0).await?;
        Ok(role.and_then(|name| PanelRole::named(&name)))
    }

    /// Takes the account's role away. Its paired phones go with it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn remove_role(&mut self, id: i32) -> Result<()> {
        let remove = "DELETE FROM admin_accounts WHERE user_id = $1";
        let remove = sqlx::query(remove).bind(id);
        remove.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The name of everyone with a role, the role and since when: admins first, then by name.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn everyone_with_a_role(&mut self) -> Result<Vec<(String, String, DateTime<Utc>)>> {
        let list = "SELECT username, role, granted_at FROM admin_accounts
            JOIN users ON users.id = user_id ORDER BY role, username";
        Ok(sqlx::query_as(list).fetch_all(&mut *self.0).await?)
    }
}
