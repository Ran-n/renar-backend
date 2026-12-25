/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.585367
+ Revised: 	2026/12/26 00:47:28.074066
*/

//! The schema: made from the baseline and the changes since in an empty database, recognised in
//! one that has them, and refused in any other. [`Database::migrate`] brings an older one up to
//! date.
//!
//! `migrations/baseline.sql` is written by `scripts/baseline.py` from the Python server's
//! migrations, never by hand. The version table is still alembic's, so that server finds its own
//! schema until the first change here.

mod history;
mod ownership;

use sqlx::{Executor, PgConnection};

pub use history::{History, Migration};

use crate::{Database, Failure};

/// The alembic revision the baseline equals.
pub const BASELINE: &str = "6c1e8a3b5d92";
const STATEMENTS: &str = include_str!("../migrations/baseline.sql");
/// The advisory lock held while the schema is looked at and changed, so that two programs never do
/// it at once.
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

/// How the schema of a database compares with a history.
enum Found<'a> {
    Empty,
    /// It is in the history, and lacks these changes.
    Lacking(String, &'a [Migration]),
}

/// Waits for whoever is changing the schema, and keeps others from it until the transaction ends.
async fn hold(work: &mut PgConnection) -> Result<(), sqlx::Error> {
    let lock = sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(SCHEMA_LOCK);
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
    /// When the database fails.
    pub async fn settled_revision(&self) -> Result<Option<String>, Failure> {
        let mut work = self.begin_chore().await?;
        hold(&mut work).await?;
        Ok(revision(&mut work).await?)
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
