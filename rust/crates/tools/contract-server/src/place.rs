/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:24.411343
+ Revised: 	2026/12/25 15:46:28.219800
*/

//! Where the contract server may write: a schema it makes itself, in a scratch database of this
//! PC, and a folder that goes with it.
//!
//! Every table is emptied again and again, so an address that isn't plainly a scratch one is
//! refused before anything connects.

use std::path::{Path, PathBuf};
use std::{fs, io};

use renar_platform_settings::Secret;
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};

const VARIABLE: &str = "RENAR_TEST_DATABASE_URL";
/// The scratch account of the Python tests.
const DEFAULT: &str = "postgresql+psycopg://reska:reska@127.0.0.1:5432/reska";
const THIS_PC: [&str; 3] = ["127.0.0.1", "localhost", "::1"];
const SCRATCH_WORDS: [&str; 3] = ["test", "scratch", "throwaway"];
/// The first half of the lock that says a schema's run is alive. The Python tests sweep away the
/// schemas of runs that were killed (`_test_leftovers.py`), and tell them by it.
const LOCK_CLASS: i32 = 0x5245_4E49;

/// Why it doesn't start.
#[derive(Debug, thiserror::Error)]
pub enum PlaceError {
    /// The address isn't that of a scratch database.
    #[error("the database {0}")]
    NotScratch(&'static str),
    /// Its connections would write elsewhere.
    #[error("the connections land in the schema {0:?}, not in the one just made")]
    Elsewhere(Option<String>),
    /// The database failed.
    #[error("the database failed: {0}")]
    Database(#[from] sqlx::Error),
    /// The folder failed.
    #[error("the folder failed: {0}")]
    Folder(#[from] io::Error),
}

/// See the module.
pub struct Place {
    schema: String,
    /// The database, without the schema.
    server: String,
    folder: PathBuf,
    /// Holds the lock for as long as it is open.
    owner: PgConnection,
}

/// Whether a database's name says that it is a scratch one.
fn is_scratch_name(name: &str) -> bool {
    let is_word = |char: char| char.is_alphanumeric() || char == '_';
    let says_so = SCRATCH_WORDS.iter().any(|word| name.contains(word));
    name == "reska" || (says_so && name.chars().all(is_word))
}

/// The address without `SQLAlchemy`'s driver, once it is found to be a scratch database's.
fn checked(address: &str) -> Result<String, PlaceError> {
    let refused = |reason| Err(PlaceError::NotScratch(reason));
    if address.contains(['?', '#']) {
        return refused("address must carry no options");
    }
    let plain = address.replacen("+psycopg", "", 1);
    if !plain.starts_with("postgresql://") {
        return refused("address isn't one of PostgreSQL");
    }
    let options: PgConnectOptions = plain
        .parse()
        .map_err(|_| PlaceError::NotScratch("address isn't one of PostgreSQL"))?;
    let host = options.get_host().trim_matches(['[', ']']);
    if !THIS_PC.contains(&host) || options.get_socket().is_some() {
        return refused("must be on this PC: 127.0.0.1, localhost or ::1");
    }
    if !options.get_database().is_some_and(is_scratch_name) {
        return refused("isn't named as a scratch one: reska, *test*, *scratch* or *throwaway*");
    }
    Ok(plain)
}

impl Place {
    /// Makes the schema and the folder.
    ///
    /// # Errors
    ///
    /// When the database isn't a scratch one of this PC, or something fails.
    pub async fn take() -> Result<Self, PlaceError> {
        let given = std::env::var(VARIABLE).unwrap_or_else(|_| DEFAULT.to_owned());
        let server = checked(&given)?;
        let number: u32 = rand::random();
        let schema = format!("renar_itest_{number:08x}");
        let mut owner = PgConnection::connect(&server).await?;
        // Before the schema is there, so a sweep never sees it without an owner.
        sqlx::query("SELECT pg_advisory_lock($1, $2)")
            .bind(LOCK_CLASS)
            .bind(number.cast_signed())
            .execute(&mut owner)
            .await?;
        let make = AssertSqlSafe(format!("CREATE SCHEMA {schema}"));
        owner.execute(sqlx::raw_sql(make)).await?;
        let folder = std::env::temp_dir().join(schema.replacen("renar_itest_", "renar-itest-", 1));
        fs::create_dir_all(&folder)?;
        let place = Self {
            schema,
            server,
            folder,
            owner,
        };
        place.check().await?;
        Ok(place)
    }

    /// Makes sure a connection to its address writes in the schema.
    async fn check(&self) -> Result<(), PlaceError> {
        let mut connection = PgConnection::connect(self.address().expose()).await?;
        let found: Option<String> = sqlx::query_scalar("SELECT current_schema()::text")
            .fetch_one(&mut connection)
            .await?;
        connection.close().await?;
        if found.as_ref() == Some(&self.schema) {
            Ok(())
        } else {
            Err(PlaceError::Elsewhere(found))
        }
    }

    /// The schema's name.
    pub fn schema(&self) -> &str {
        &self.schema
    }

    /// The folder for pictures, logs and the key.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The address whose connections work in the schema.
    pub fn address(&self) -> Secret {
        let (server, schema) = (&self.server, &self.schema);
        Secret::new(format!("{server}?options=-csearch_path%3D{schema}"))
    }

    /// Takes the schema and the folder away.
    ///
    /// # Errors
    ///
    /// When either stays.
    pub async fn leave(mut self) -> Result<(), PlaceError> {
        let drop = AssertSqlSafe(format!("DROP SCHEMA {} CASCADE", self.schema));
        self.owner.execute(sqlx::raw_sql(drop)).await?;
        self.owner.close().await?;
        // The log is still open there, which Windows doesn't delete; it goes with the next sweep.
        if let Err(error) = fs::remove_dir_all(&self.folder) {
            let folder = self.folder.display();
            tracing::warn!("{folder} stays, for the tests' sweep to take: {error}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::checked;

    #[test]
    fn only_a_scratch_database_of_this_pc_is_taken() {
        for good in [
            super::DEFAULT,
            "postgresql://localhost/renar_test",
            "postgresql://[::1]:5433/my_scratch_2",
        ] {
            assert!(checked(good).is_ok(), "{good}");
        }
        for bad in [
            "postgresql://db.example.org/renar_test",
            "postgresql://127.0.0.1/renar",
            "postgresql://127.0.0.1/test-renar",
            "postgresql://127.0.0.1/renar_test?host=db.example.org",
            "postgresql://127.0.0.1/renar_test?options=-csearch_path%3Dpublic",
            "mysql://127.0.0.1/renar_test",
            "",
        ] {
            assert!(checked(bad).is_err(), "{bad}");
        }
    }
}
