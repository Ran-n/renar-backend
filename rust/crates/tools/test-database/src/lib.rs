/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:56.383920
+ Revised: 	2026/12/26 01:58:45.597815
*/

//! A throwaway schema for a test, in the same local database the Python tests use.
//!
//! `RENAR_TEST_DATABASE_URL` names another one.

use std::sync::atomic::{AtomicU32, Ordering};

use renar_platform_settings::Secret;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection, Row};

const LOCAL: &str = "postgresql+psycopg://reska:reska@127.0.0.1:5432/reska";
static MADE: AtomicU32 = AtomicU32::new(0);

/// A connection somebody left open.
pub struct Session(PgConnection);

impl Session {
    /// Whether the database still knows it.
    pub async fn is_alive(&mut self) -> bool {
        self.0.ping().await.is_ok()
    }
}

/// A schema of the test's own. [`TestSchema::remove`] takes it away again.
pub struct TestSchema {
    name: String,
    server: String,
}

impl Default for TestSchema {
    fn default() -> Self {
        let given = std::env::var("RENAR_TEST_DATABASE_URL").unwrap_or_else(|_| LOCAL.to_owned());
        let server = given.replacen("+psycopg", "", 1);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        Self {
            name: format!("renar_rust_{}_{number}", std::process::id()),
            server,
        }
    }
}

impl TestSchema {
    /// Makes an empty schema.
    ///
    /// # Panics
    ///
    /// When the test database isn't there, as everywhere in this crate.
    pub async fn new() -> Self {
        let schema = Self::default();
        let name = &schema.name;
        let make = format!("DROP SCHEMA IF EXISTS {name} CASCADE; CREATE SCHEMA {name};");
        schema.plain(&make).await;
        schema
    }

    /// Its name, which no other test has at the moment.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The address of the schema, as `DATABASE_URL` would give it.
    #[must_use]
    pub fn address(&self) -> Secret {
        let start = self
            .server
            .replacen("postgresql://", "postgresql+psycopg://", 1);
        Secret::new(format!("{start}?options=-csearch_path%3D{}", self.name))
    }

    async fn connection(&self) -> PgConnection {
        let failed = "the test database answers: start PostgreSQL, or set RENAR_TEST_DATABASE_URL";
        PgConnection::connect(&self.server).await.expect(failed)
    }

    async fn plain(&self, statements: &str) {
        let mut connection = self.connection().await;
        let run = sqlx::raw_sql(AssertSqlSafe(statements.to_owned()));
        connection.execute(run).await.expect("the statements run");
        connection.close().await.expect("the connection closes");
    }

    /// Runs statements in the schema, functions that name later tables included.
    ///
    /// # Panics
    ///
    /// When the database refuses one.
    pub async fn run(&self, statements: &str) {
        let place = format!(
            "SET search_path = {}; SET check_function_bodies = false;",
            self.name
        );
        self.plain(&format!("{place}\n{statements}")).await;
    }

    /// Runs statements in the schema and keeps the connection, with whatever they hold, until it is
    /// dropped.
    ///
    /// # Panics
    ///
    /// When the database refuses one.
    pub async fn stay(&self, statements: &str) -> Session {
        let mut connection = self.connection().await;
        let run = format!("SET search_path = {}; {statements}", self.name);
        let run = sqlx::raw_sql(AssertSqlSafe(run));
        connection.execute(run).await.expect("the statements run");
        Session(connection)
    }

    /// The first column of every row of a query, as text; an empty one for a null.
    ///
    /// # Panics
    ///
    /// When the database refuses it, or the column isn't text.
    pub async fn lines(&self, query: &str) -> Vec<String> {
        let mut connection = self.connection().await;
        let place = AssertSqlSafe(format!("SET search_path = {}", self.name));
        connection
            .execute(sqlx::raw_sql(place))
            .await
            .expect("the schema is there");
        let query = sqlx::query(AssertSqlSafe(query.to_owned()));
        let rows = connection.fetch_all(query).await.expect("the query runs");
        connection.close().await.expect("the connection closes");
        rows.iter()
            .map(|row| row.get::<Option<String>, _>(0).unwrap_or_default())
            .collect()
    }

    /// Takes the schema away.
    ///
    /// # Panics
    ///
    /// When the database refuses.
    pub async fn remove(self) {
        self.plain(&format!("DROP SCHEMA {} CASCADE", self.name))
            .await;
    }
}
