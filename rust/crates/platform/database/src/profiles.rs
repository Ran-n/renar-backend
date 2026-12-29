/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.333075
+ Revised: 	2026/12/29 18:33:56.714166
*/

//! What an owner changes in their account.

use chrono::{DateTime, Utc};

use crate::{Result, Work};

/// How many former names of an account are kept from others. Without a limit, whoever changes theirs
/// over and over could keep as many names as they like.
const FORMER_NAMES: i64 = 5;

/// How an owner set the app up; what is `None` stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preferences {
    /// The app's language.
    pub language: Option<String>,
    /// The app's theme.
    pub theme: Option<String>,
    /// Whether titles show in their own language.
    pub show_original_titles: Option<bool>,
    /// Whether the home screen has its large picture.
    pub home_hero_enabled: Option<bool>,
    /// Whether the app opens on the home screen.
    pub home_on_launch: Option<bool>,
    /// How the home screen shows progress.
    pub home_progress_style: Option<String>,
    /// How an episode's number is written.
    pub episode_label_style: Option<String>,
    /// Whether the welcome was shown.
    pub has_seen_welcome: Option<bool>,
    /// Whether episodes that got out before their air date count as out.
    pub shows_leaks: Option<bool>,
}

/// One of an account's two pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnPicture {
    /// The small one beside its name.
    Avatar,
    /// The banner behind its profile.
    Background,
}

impl Work {
    /// Runs a statement about one account, its number bound first.
    async fn change<'q, T>(&mut self, statement: &'static str, id: i32, value: T) -> Result<()>
    where
        T: sqlx::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + 'q,
    {
        let change = sqlx::query(statement).bind(id).bind(value);
        change.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Gives an account another name. The one it had is kept from others for a while
    /// ([`Work::name_is_cooling`]), unless the new one is only another spelling of it.
    ///
    /// # Errors
    ///
    /// When the database fails, or another account took the name first; so do all of this file.
    pub async fn rename(&mut self, id: i32, (name, key): (&str, &str)) -> Result<()> {
        // The account first, so a second change of its name waits and releases the name it finds.
        let hold = "SELECT FROM users WHERE id = $1 FOR NO KEY UPDATE";
        sqlx::query(hold).bind(id).execute(&mut *self.0).await?;
        let release =
            "INSERT INTO released_usernames (username, username_key, released_at, user_id)
            SELECT username, username_key, now(), id FROM users
            WHERE id = $1 AND username_key <> $2";
        let release = sqlx::query(release).bind(id).bind(key);
        release.execute(&mut *self.0).await?;
        let rename = "UPDATE users SET username = $2, username_key = $3 WHERE id = $1";
        let rename = sqlx::query(rename).bind(id).bind(name).bind(key);
        rename.execute(&mut *self.0).await?;
        // The one it has now isn't a former one, and of those only the last ones are kept.
        let forget = "DELETE FROM released_usernames WHERE user_id = $1 AND (username_key = $2
            OR id IN (SELECT id FROM released_usernames WHERE user_id = $1 AND username_key <> $2
                ORDER BY id DESC OFFSET $3))";
        let forget = sqlx::query(forget).bind(id).bind(key).bind(FORMER_NAMES);
        forget.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Writes down the address an account is moving to, or that it isn't moving any more.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_pending_email(&mut self, id: i32, email: Option<&str>) -> Result<()> {
        let set = "UPDATE users SET pending_email = $2 WHERE id = $1";
        self.change(set, id, email).await
    }

    /// Replaces an account's address, given with its key.
    ///
    /// # Errors
    ///
    /// When the database fails, or another account has the address.
    pub async fn replace_email(&mut self, id: i32, (email, key): (&str, &str)) -> Result<()> {
        let replace = "UPDATE users SET email = $2, email_key = $3 WHERE id = $1";
        let replace = sqlx::query(replace).bind(id).bind(email).bind(key);
        replace.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Writes down that the owner proved the account's address.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn confirm_email(&mut self, id: i32) -> Result<()> {
        let confirm = "UPDATE users SET email_confirmed = true, email_confirmation_bypassed = false
            WHERE id = $1";
        sqlx::query(confirm).bind(id).execute(&mut *self.0).await?;
        Ok(())
    }

    /// Moves an account to `email`, the address it was moving to, which its owner just proved. The
    /// address comes with its key.
    /// Nothing changes when it is moving to another one by now.
    ///
    /// # Errors
    ///
    /// When the database fails, or another account took the address meanwhile.
    pub async fn finish_email_change(&mut self, id: i32, (email, key): (&str, &str)) -> Result<()> {
        let finish = "UPDATE users SET email = pending_email, email_key = $3, pending_email = NULL,
            email_confirmed = true, email_confirmation_bypassed = false
            WHERE id = $1 AND pending_email = $2";
        let finish = sqlx::query(finish).bind(id).bind(email).bind(key);
        finish.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Gives the tester's perks to an account whose proven address waits for them: premium for
    /// ever and the mark. Whether it did.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn claim_tester_perks(&mut self, id: i32) -> Result<bool> {
        // The account's row is locked before the list is read: an operator who adds the address at
        // the same time either sees it confirmed or is seen here.
        let lock = "SELECT email FROM users WHERE id = $1 FOR NO KEY UPDATE";
        let email: String = sqlx::query_scalar(lock)
            .bind(id)
            .fetch_one(&mut *self.0)
            .await?;
        let take = "DELETE FROM tester_invites WHERE email = $1";
        let taken = sqlx::query(take).bind(email).execute(&mut *self.0).await?;
        if taken.rows_affected() == 0 {
            return Ok(false);
        }
        let give = "UPDATE users SET premium_until = '9999-01-01T00:00:00Z',
            tester_since = coalesce(tester_since, $2) WHERE id = $1";
        self.change(give, id, Utc::now()).await?;
        Ok(true)
    }

    /// Stores what the owner set up, leaving the rest. Whether anything is another now.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn save_preferences(&mut self, id: i32, chosen: &Preferences) -> Result<bool> {
        self.settle_choice(id, chosen).await?;
        let save =
            "UPDATE users SET language = coalesce($2, language), theme = coalesce($3, theme),
                show_original_titles = coalesce($4, show_original_titles),
                home_hero_enabled = coalesce($5, home_hero_enabled),
                home_on_launch = coalesce($6, home_on_launch),
                home_progress_style = coalesce($7, home_progress_style),
                episode_label_style = coalesce($8, episode_label_style),
                has_seen_welcome = coalesce($9, has_seen_welcome),
                shows_leaks = coalesce($10, shows_leaks)
            WHERE id = $1 AND (language, theme, show_original_titles, home_hero_enabled, home_on_launch,
                    home_progress_style, episode_label_style, has_seen_welcome, shows_leaks)
                IS DISTINCT FROM (coalesce($2, language), coalesce($3, theme),
                    coalesce($4, show_original_titles), coalesce($5, home_hero_enabled),
                    coalesce($6, home_on_launch), coalesce($7, home_progress_style),
                    coalesce($8, episode_label_style), coalesce($9, has_seen_welcome),
                    coalesce($10, shows_leaks))";
        let save = sqlx::query(save)
            .bind(id)
            .bind(&chosen.language)
            .bind(&chosen.theme)
            .bind(chosen.show_original_titles)
            .bind(chosen.home_hero_enabled);
        let save = save
            .bind(chosen.home_on_launch)
            .bind(&chosen.home_progress_style)
            .bind(&chosen.episode_label_style)
            .bind(chosen.has_seen_welcome)
            .bind(chosen.shows_leaks);
        Ok(save.execute(&mut *self.0).await?.rows_affected() > 0)
    }

    /// Hangs up a picture, or takes the present one down.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_own_picture(
        &mut self,
        id: i32,
        which: OwnPicture,
        image: Option<i32>,
    ) -> Result<()> {
        let hang = match which {
            OwnPicture::Avatar => "UPDATE users SET avatar_id = $2 WHERE id = $1",
            OwnPicture::Background => "UPDATE users SET background_id = $2 WHERE id = $1",
        };
        self.change(hang, id, image).await
    }

    /// Changes a password. Tokens made before the moment it gives stop working, and the phones
    /// paired with the panel are forgotten.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn change_password(&mut self, id: i32, hash: &str) -> Result<DateTime<Utc>> {
        // The moment is read once the account is held: a sign-in with the old password that was
        // first is older then, however long this waited for it.
        self.lock_account(id).await?;
        let now = Utc::now();
        let change = "UPDATE users SET password_hash = $2, password_changed_at = $3 WHERE id = $1";
        let change = sqlx::query(change).bind(id).bind(hash).bind(now);
        change.execute(&mut *self.0).await?;
        self.forget_phones(id).await?;
        Ok(now)
    }

    /// Writes down when the owner asked for the account's deletion, or that they no longer do.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_deletion(&mut self, id: i32, asked: Option<DateTime<Utc>>) -> Result<()> {
        let set = "UPDATE users SET deletion_requested_at = $2 WHERE id = $1";
        self.change(set, id, asked).await
    }
}
