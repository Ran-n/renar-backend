/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.462058
+ Revised: 	2026/12/25 15:41:06.174921
*/

//! Roles in the admin panel.

use chrono::Utc;

use crate::{Result, Work};

impl Work {
    /// Whether this account is the only admin. The admins' rows stay locked until the transaction
    /// ends, always all of them in one order, so two changes at once can't leave none.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn is_last_admin(&mut self, id: i32) -> Result<bool> {
        let lock = "SELECT user_id FROM admin_accounts WHERE role = 'admin'
            ORDER BY user_id FOR UPDATE";
        let admins: Vec<i32> = sqlx::query_scalar(lock).fetch_all(&mut *self.0).await?;
        Ok(admins == [id])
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
}
