/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.585367
+ Revised: 	2026/12/27 21:29:41.086884
*/

//! The schema: made from the baseline and the changes since in an empty database, recognised in
//! one that has them, and refused in any other. [`Database::migrate`] brings an older one up to
//! date.
//!
//! `migrations/baseline.sql` is what the Python server's migrations made, and never changes. The
//! version table is still alembic's: a database that server used is taken over as it is.

mod history;
mod keys;
mod ownership;

use std::time::Duration;

use sqlx::{Executor, PgConnection};

pub use history::{History, Migration};

use crate::{Database, Failure};

/// The alembic revision the baseline equals.
pub const BASELINE: &str = "6c1e8a3b5d92";
const STATEMENTS: &str = include_str!("../migrations/baseline.sql");
/// The advisory lock held while the schema is looked at and changed, so that two programs never do
/// it at once. Its key is `hashtextextended(current_schema()::text, SCHEMA_LOCK)`: another schema
/// of the same database has its own.
pub const SCHEMA_LOCK: i64 = 0x0072_656e_6172;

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
    /// An older version of the schema, which can be brought up to date.
    #[error(
        "the database is at revision {found} and this server needs {needed}: stop the server, back \
         the database up and run `renar-server migrate`"
    )]
    Behind {
        /// The database's revision.
        found: String,
        /// The server's.
        needed: &'static str,
    },
    /// Another version of the schema.
    #[error(
        "the database is at revision {found}, which this server doesn't know (it needs {needed}): \
         an older one is brought to {BASELINE} with the Python server's `alembic upgrade head`, \
         and a newer one needs the server that made it"
    )]
    OtherRevision {
        /// The database's revision.
        found: String,
        /// The server's.
        needed: &'static str,
    },
    /// Tables of who knows what.
    #[error(
        "the database has tables but no alembic revision: it isn't Renar's, or it was only half made"
    )]
    Unknown,
    /// Some of it is another account's. The text says what and how to put it right.
    #[error("{0}")]
    Foreign(String),
    /// Two accounts have addresses that count as the same now. The text has their numbers.
    #[error(
        "nothing was migrated: give one of these accounts another address with the server you had, \
         theirs look the same: {0}"
    )]
    SameAddress(String),
    /// Accounts whose names differ only by spaces, by number: a change of the schema makes them one.
    #[error(
        "nothing was migrated: rename all but one of these accounts with the server you had, their \
         names differ only by spaces: {0}"
    )]
    SameName(String),
    /// A change of the schema failed.
    #[error("the migration {0} failed, and nothing of it was kept: {1}")]
    Migration(&'static str, #[source] Failure),
    /// The database failed.
    #[error(transparent)]
    Failed(#[from] Failure),
}

impl From<sqlx::Error> for SchemaError {
    fn from(error: sqlx::Error) -> Self {
        Self::Failed(error.into())
    }
}

/// Ends every other client session of this role in this database, and waits up to 10 seconds for
/// each.
const LEFTOVERS: &str = "
    SELECT pg_terminate_backend(pid, 10000) FROM pg_stat_activity
    WHERE pid <> pg_backend_pid() AND datname = current_database()
        AND usename = current_user AND backend_type = 'client backend'";

/// How the schema of a database compares with a history.
enum Found<'a> {
    Empty,
    /// It is in the history, and lacks these changes.
    Lacking(String, &'a [Migration]),
}

/// Waits for whoever is changing the schema, and keeps others from it until the transaction ends.
async fn hold(work: &mut PgConnection) -> Result<(), sqlx::Error> {
    let lock = "SELECT pg_advisory_xact_lock(hashtextextended(current_schema()::text, $1))";
    let lock = sqlx::query(lock).bind(SCHEMA_LOCK);
    lock.execute(work).await.map(drop)
}

async fn look<'a>(
    work: &mut PgConnection,
    history: &History<'a>,
) -> Result<Found<'a>, SchemaError> {
    let Some(found) = revision(&mut *work).await? else {
        return if has_tables(work).await? {
            Err(SchemaError::Unknown)
        } else {
            Ok(Found::Empty)
        };
    };
    if let Some(lacking) = history.after(&found) {
        return Ok(Found::Lacking(found, lacking));
    }
    let needed = history.newest();
    Err(SchemaError::OtherRevision { found, needed })
}

/// Makes these changes, each with its line in the version table.
async fn change(
    work: &mut PgConnection,
    migrations: &'static [Migration],
) -> Result<(), SchemaError> {
    for migration in migrations {
        let failed = |error: sqlx::Error| SchemaError::Migration(migration.revision, error.into());
        let statements = sqlx::raw_sql(migration.statements);
        statements.execute(&mut *work).await.map_err(failed)?;
        if migration.revision == keys::AFTER {
            keys::make(&mut *work).await?;
        }
        let stamp = sqlx::query("UPDATE alembic_version SET version_num = $1");
        let stamp = stamp.bind(migration.revision).execute(&mut *work).await;
        stamp.map_err(failed)?;
    }
    Ok(())
}

async fn make(work: &mut PgConnection, history: &History<'static>) -> Result<(), SchemaError> {
    // Functions name tables made further down the file.
    work.execute("SET LOCAL check_function_bodies = false")
        .await?;
    sqlx::raw_sql(STATEMENTS).execute(&mut *work).await?;
    let stamp = sqlx::query("INSERT INTO alembic_version (version_num) VALUES ($1)");
    stamp.bind(BASELINE).execute(&mut *work).await?;
    change(work, history.after(BASELINE).unwrap_or_default()).await
}

impl Database {
    /// Makes sure the schema is the one this server knows. An older one is refused, not changed:
    /// that is for [`Database::migrate`], after a backup.
    ///
    /// # Errors
    ///
    /// [`SchemaError`] when it is another one; the database is left as it was.
    pub async fn prepare(&self, history: History<'static>) -> Result<Prepared, SchemaError> {
        let mut work = self.begin_chore().await?;
        hold(&mut work).await?;
        match look(&mut work, &history).await? {
            Found::Lacking(_, []) => return Ok(Prepared::Recognised),
            Found::Lacking(found, _) => {
                let needed = history.newest();
                return Err(SchemaError::Behind { found, needed });
            }
            Found::Empty => make(&mut work, &history).await?,
        }
        work.commit().await?;
        Ok(Prepared::Created)
    }

    /// Makes the changes the database lacks, all of them or none, and gives their revisions. An
    /// empty one gets the whole schema.
    ///
    /// # Errors
    ///
    /// [`SchemaError`]; the database is left as it was.
    pub async fn migrate(
        &self,
        history: History<'static>,
    ) -> Result<Vec<&'static str>, SchemaError> {
        let mut work = self.begin_chore().await?;
        // Behind a forgotten session, a change would wait for ever and hold up everyone after it.
        work.execute("SET LOCAL lock_timeout = '60s'").await?;
        hold(&mut work).await?;
        ownership::check(&mut work).await?;
        let made = match look(&mut work, &history).await? {
            Found::Lacking(_, lacking) => {
                change(&mut work, lacking).await?;
                lacking.iter().map(|made| made.revision).collect()
            }
            Found::Empty => {
                make(&mut work, &history).await?;
                history.revisions().collect()
            }
        };
        work.commit().await?;
        Ok(made)
    }

    /// The revision of the database, once whoever is changing its schema is done. None when it has
    /// none.
    ///
    /// # Errors
    ///
    /// When the database fails, or somebody holds the schema for longer than `patience`.
    pub async fn settled_revision(&self, patience: Duration) -> Result<Option<String>, Failure> {
        let mut work = self.begin_chore().await?;
        let limit = sqlx::query("SELECT set_config('lock_timeout', $1, true)");
        let limit = limit.bind(patience.as_millis().to_string());
        limit.execute(&mut *work).await?;
        hold(&mut work).await?;
        Ok(revision(&mut work).await?)
    }

    /// Ends every other session of the server's role in the database, and gives how many there
    /// were. For when the server is stopped: what it left behind would keep others waiting, and one
    /// that holds nothing yet could take a lock a moment later. Only sessions of the same role can
    /// be ended, an operator's `psql` among them; what they hadn't committed is undone.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn end_leftovers(&self) -> Result<usize, Failure> {
        let mut work = self.begin_chore().await?;
        let ended = sqlx::query_scalar::<_, bool>(LEFTOVERS);
        Ok(ended.fetch_all(&mut *work).await?.len())
    }

    /// The name of the schema the server works in, `public` on most.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn schema_name(&self) -> Result<String, Failure> {
        let mut work = self.begin_chore().await?;
        let name = sqlx::query_scalar("SELECT current_schema()::text");
        Ok(name.fetch_one(&mut *work).await?)
    }

    /// How many bytes the database takes on the disk.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn size(&self) -> Result<u64, Failure> {
        let mut work = self.begin_chore().await?;
        let size = sqlx::query_scalar("SELECT pg_database_size(current_database())");
        let size: i64 = size.fetch_one(&mut *work).await?;
        Ok(u64::try_from(size).unwrap_or_default())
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
