/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:12:34.257415
+ Revised: 	2026/12/25 17:25:00.272807
*/

//! The app's published versions.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// A published app file for one kind of phone.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Release {
    /// Its number.
    pub id: i32,
    /// The phones it runs on.
    pub platform: String,
    /// Its version.
    pub version: String,
    /// The BLAKE3 hash of the file, which also names it.
    pub blake3: String,
    /// Its SHA-256, which phones check.
    pub sha256: String,
    /// Its length.
    pub size_bytes: i64,
    /// What is new in it.
    pub changelog: Option<String>,
    /// The publisher's signature.
    pub signature: Option<String>,
    /// When it was published.
    pub uploaded_at: DateTime<Utc>,
}

const ADD: &str = "INSERT INTO app_releases
        (platform, version, blake3, sha256, size_bytes, changelog, signature, uploaded_at)
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING *";

impl Work {
    /// The versions of one platform, or of all, oldest upload first.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn releases(&mut self, platform: Option<&str>) -> Result<Vec<Release>> {
        let list = "SELECT * FROM app_releases WHERE $1::text IS NULL OR platform = $1
            ORDER BY id";
        let list = sqlx::query_as(list).bind(platform);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The release with this number. One too large for the column is refused by the database.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn release(&mut self, id: i64) -> Result<Option<Release>> {
        let find = "SELECT * FROM app_releases WHERE id = $1::bigint::integer";
        let find = sqlx::query_as(find).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The release of the file with this hash.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn release_of_file(&mut self, blake3: &str) -> Result<Option<Release>> {
        let find = "SELECT * FROM app_releases WHERE blake3 = $1";
        let find = sqlx::query_as(find).bind(blake3);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Stores a release; its number is the database's to give, and the `id` here is passed over.
    ///
    /// # Errors
    ///
    /// When the database fails, or the version or the file is published already.
    pub async fn add_release(&mut self, release: &Release) -> Result<Release> {
        let add = sqlx::query_as(ADD).bind(&release.platform);
        let add = add.bind(&release.version).bind(&release.blake3);
        let add = add.bind(&release.sha256).bind(release.size_bytes);
        let add = add.bind(&release.changelog).bind(&release.signature);
        let add = add.bind(release.uploaded_at);
        Ok(add.fetch_one(&mut *self.0).await?)
    }

    /// Gives an unsigned release its signature.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn sign_release(&mut self, id: i32, signature: &str) -> Result<()> {
        let sign = "UPDATE app_releases SET signature = $2 WHERE id = $1 AND signature IS NULL";
        let sign = sqlx::query(sign).bind(id).bind(signature);
        sign.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Takes a release away, giving what it was.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn delete_release(&mut self, id: i64) -> Result<Option<Release>> {
        let delete = "DELETE FROM app_releases WHERE id = $1::bigint::integer RETURNING *";
        let delete = sqlx::query_as(delete).bind(id);
        Ok(delete.fetch_optional(&mut *self.0).await?)
    }
}
