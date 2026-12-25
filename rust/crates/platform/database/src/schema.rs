/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.585367
+ Revised: 	2026/12/25 14:35:54.585367
*/

//! The schema: made from the baseline in an empty database, recognised in one alembic brought to
//! its head, and refused in any other.
//!
//! `migrations/baseline.sql` is written by `scripts/baseline.py` from the Python server's
//! migrations, never by hand.

use sqlx::{Executor, PgConnection};

use crate::{Database, Failure};

/// The alembic revision the baseline equals.
pub const BASELINE: &str = "6c1e8a3b5d92";
const STATEMENTS: &str = include_str!("../migrations/baseline.sql");
/// Held while the schema is looked at and made, so two servers starting at once don't both make it.
const LOCK: i64 = 0x0072_656e_6172;

/// What was done about the schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prepared {
    /// It was there already; nothing was changed.
    Recognised,
    /// The database was empty; now it has the schema.
    Created,
}

/// The database can't be used as it is. Nothing was changed.
#[derive(Debug, thiserror::Error)]
pub enum SchemaError {
    /// Another version of the schema.
    #[error(
        "the database is at alembic revision {0} and this server needs {BASELINE}: bring it there \
         with the Python server's `alembic upgrade head`, or run the server that fits it"
    )]
    OtherRevision(String),
    /// Tables of who knows what.
    #[error(
        "the database has tables but no alembic revision: it isn't Renar's, or it was only half made"
    )]
    Unknown,
    /// The database failed.
    #[error(transparent)]
    Failed(#[from] Failure),
}

impl From<sqlx::Error> for SchemaError {
    fn from(error: sqlx::Error) -> Self {
        Self::Failed(error.into())
    }
}

impl Database {
    /// Makes sure the schema is the one this server knows.
    ///
    /// # Errors
    ///
    /// [`SchemaError`] when it is another one; the database is left as it was.
    pub async fn prepare(&self) -> Result<Prepared, SchemaError> {
        let mut work = self.begin_chore().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(LOCK)
            .execute(&mut *work)
            .await?;
        match revision(&mut work).await? {
            Some(revision) if revision == BASELINE => return Ok(Prepared::Recognised),
            Some(revision) => return Err(SchemaError::OtherRevision(revision)),
            None if has_tables(&mut work).await? => return Err(SchemaError::Unknown),
            None => {}
        }
        // Functions name tables made further down the file.
        work.execute("SET LOCAL check_function_bodies = false")
            .await?;
        sqlx::raw_sql(STATEMENTS).execute(&mut *work).await?;
        let stamp = "INSERT INTO alembic_version (version_num) VALUES ($1)";
        sqlx::query(stamp)
            .bind(BASELINE)
            .execute(&mut *work)
            .await?;
        work.commit().await?;
        Ok(Prepared::Created)
    }
}

/// The revision alembic wrote down in the schema the connection works in. Only that one counts:
/// a name on its own would also find another schema's table.
async fn revision(work: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    let exists = "SELECT EXISTS (SELECT FROM pg_tables
        WHERE schemaname = current_schema() AND tablename = 'alembic_version')";
    if !sqlx::query_scalar::<_, bool>(exists)
        .fetch_one(&mut *work)
        .await?
    {
        return Ok(None);
    }
    let named = "SELECT string_agg(version_num, ', ') FROM alembic_version";
    sqlx::query_scalar(named).fetch_one(work).await
}

async fn has_tables(work: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let any = "SELECT EXISTS (SELECT FROM pg_tables WHERE schemaname = current_schema())";
    sqlx::query_scalar(any).fetch_one(work).await
}
