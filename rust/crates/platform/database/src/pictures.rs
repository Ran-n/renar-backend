/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.271015
+ Revised: 	2026/12/25 20:36:58.271906
*/

//! The rows of stored pictures. Six columns point at them, so everything that hangs a picture up
//! or takes one away goes through here.
//!
//! A picture has a lock of its own, named by its hash. Whoever hangs it up holds it together with
//! others until their transaction ends; whoever deletes it holds it alone until the file is gone
//! too. So a file is never deleted under a row that was just made for the same bytes.

use chrono::Utc;
use sqlx::{Postgres, Transaction};

use crate::{Database, Result, Work};

/// The lock of a picture: the first 16 digits of its hash as a number.
fn lock_of(hash: &str) -> i64 {
    let start = hash.get(..16).unwrap_or_default();
    u64::from_str_radix(start, 16)
        .unwrap_or_default()
        .cast_signed()
}

/// A picture whose row goes with [`Unhung::release`], as does its lock: delete the file first.
/// Without it the row stays, hangs nowhere, and is used again when the same bytes are stored.
pub struct Unhung {
    /// The hash that names the file.
    pub hash: String,
    lock: Transaction<'static, Postgres>,
}

impl Unhung {
    /// Has the row gone for good, and lets the same bytes be stored again.
    ///
    /// # Errors
    ///
    /// When the database fails, which lets go of the lock too and keeps the row.
    pub async fn release(self) -> Result<()> {
        Ok(self.lock.commit().await?)
    }
}

impl Work {
    /// Keeps a picture from being deleted until this transaction ends. Call it before the file is
    /// stored.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn hold_picture(&mut self, hash: &str) -> Result<()> {
        let hold = "SELECT pg_advisory_xact_lock_shared($1)";
        let hold = sqlx::query(hold).bind(lock_of(hash));
        hold.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The row of a held picture, made when there is none. `source` is where it was fetched
    /// from, kept if the row has no such note yet.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn picture_row(
        &mut self,
        (hash, size): (&str, i32),
        source: Option<&str>,
    ) -> Result<i32> {
        let find = "SELECT id FROM images WHERE hash = $1";
        let make = "INSERT INTO images (hash, size_bytes, created_at) VALUES ($1, $2, $3)
            ON CONFLICT (hash) DO NOTHING RETURNING id";
        let find = || sqlx::query_scalar(find).bind(hash);
        let mut row = find().fetch_optional(&mut *self.0).await?;
        if row.is_none() {
            let make = sqlx::query_scalar(make).bind(hash).bind(size);
            let make = make.bind(Utc::now());
            row = make.fetch_optional(&mut *self.0).await?;
        }
        let id = match row {
            Some(id) => id,
            // Another request made it since.
            None => find().fetch_one(&mut *self.0).await?,
        };
        if source.is_some() {
            let note = "UPDATE images SET source_url = $2 WHERE id = $1 AND source_url IS NULL";
            let note = sqlx::query(note).bind(id).bind(source);
            note.execute(&mut *self.0).await?;
        }
        Ok(id)
    }

    /// The hash of the picture kept for something of another service.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn external_picture(
        &mut self,
        (source, key): (&str, &str),
    ) -> Result<Option<String>> {
        let find = "SELECT hash FROM external_images JOIN images ON images.id = image_id
            WHERE source = $1 AND key = $2";
        let find = sqlx::query_scalar(find).bind(source).bind(key);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// How many bytes the pictures kept of other services take.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn external_pictures_size(&mut self) -> Result<i64> {
        let sum = "SELECT coalesce(sum(size_bytes), 0)::bigint FROM images
            WHERE EXISTS (SELECT FROM external_images WHERE image_id = images.id)";
        Ok(sqlx::query_scalar(sum).fetch_one(&mut *self.0).await?)
    }

    /// Remembers which picture is kept for something of another service.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_external_picture(
        &mut self,
        (source, key): (&str, &str),
        image: i32,
    ) -> Result<()> {
        let set = "INSERT INTO external_images (source, key, image_id) VALUES ($1, $2, $3)
            ON CONFLICT ON CONSTRAINT uq_external_image DO NOTHING";
        let set = sqlx::query(set).bind(source).bind(key).bind(image);
        set.execute(&mut *self.0).await?;
        Ok(())
    }
}

impl Database {
    /// Deletes the row of a picture that hangs nowhere any more, and gives its hash for the file
    /// to follow. `None` when it still hangs somewhere or is gone already. Call it once the
    /// transaction that took the picture down has ended.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn unhang_picture(&self, id: i32) -> Result<Option<Unhung>> {
        // All on one connection: waiting for a second while holding one would leave many who do
        // this at once waiting for each other.
        let mut lock = self.pool.begin().await?;
        let find = "SELECT hash FROM images WHERE id = $1";
        let hash: Option<String> = sqlx::query_scalar(find)
            .bind(id)
            .fetch_optional(&mut *lock)
            .await?;
        let Some(hash) = hash else {
            return Ok(None);
        };
        sqlx::query("SET LOCAL lock_timeout = '5s'")
            .execute(&mut *lock)
            .await?;
        let hold = sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(lock_of(&hash));
        hold.execute(&mut *lock).await?;
        let delete = "DELETE FROM images WHERE id = $1
            AND NOT EXISTS (SELECT FROM users WHERE avatar_id = $1 OR background_id = $1)
            AND NOT EXISTS (SELECT FROM media_items
                WHERE custom_poster_image_id = $1 OR custom_backdrop_image_id = $1)
            AND NOT EXISTS (SELECT FROM episode_custom_stills WHERE still_image_id = $1)
            AND NOT EXISTS (SELECT FROM external_images WHERE image_id = $1)";
        let gone = sqlx::query(delete).bind(id).execute(&mut *lock).await?;
        Ok((gone.rows_affected() == 1).then_some(Unhung { hash, lock }))
    }
}
