/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:56.383920
+ Revised: 	2026/12/28 09:26:53.398816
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

    /// As [`TestSchema::run`], over this connection: for a test of so many statements that Windows
    /// would run out of ports.
    ///
    /// # Panics
    ///
    /// When the database refuses one.
    pub async fn run(&mut self, statements: &str) {
        let run = sqlx::raw_sql(AssertSqlSafe(statements.to_owned()));
        self.0.execute(run).await.expect("the statements run");
    }

    /// The same for one that may be refused. Whether it wasn't.
    pub async fn tries(&mut self, statements: &str) -> bool {
        let run = sqlx::raw_sql(AssertSqlSafe(statements.to_owned()));
        self.0.execute(run).await.is_ok()
    }

    /// As [`TestSchema::lines`], over this connection.
    ///
    /// # Panics
    ///
    /// When the database refuses it, or the column isn't text.
    pub async fn lines(&mut self, query: &str) -> Vec<String> {
        let query = sqlx::query(AssertSqlSafe(query.to_owned()));
        let rows = self.0.fetch_all(query).await.expect("the query runs");
        rows.iter()
            .map(|row| row.get::<Option<String>, _>(0).unwrap_or_default())
            .collect()
    }
}

/// A schema of the test's own. [`TestSchema::remove`] takes it away again.
pub struct TestSchema {
    name: String,
    server: String,
    /// The database from which the schema's own was made, if it has one.
    made_in: Option<String>,
}

impl Default for TestSchema {
    fn default() -> Self {
        let given = std::env::var("RENAR_TEST_DATABASE_URL").unwrap_or_else(|_| LOCAL.to_owned());
        let server = given.replacen("+psycopg", "", 1);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        Self {
            name: format!("renar_rust_{}_{number}", std::process::id()),
            server,
            made_in: None,
        }
    }
}

/// Ends a connection whose work is done. That the database may have gone first, which Windows tells as an error, is
/// no failure of a test.
async fn hang_up(connection: PgConnection) {
    drop(connection.close().await);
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

    /// Makes an empty schema in a database of its own, for what reaches every session of the
    /// tests' account in a database: in the shared one, that would be other tests.
    ///
    /// # Panics
    ///
    /// When the account may not make databases.
    pub async fn alone() -> Self {
        let mut schema = Self::default();
        let name = &schema.name;
        let mut connection = schema.connection().await;
        for statement in [
            format!("DROP DATABASE IF EXISTS {name}"),
            format!("CREATE DATABASE {name}"),
        ] {
            let made = connection.execute(sqlx::raw_sql(AssertSqlSafe(statement)));
            made.await.expect(
                "the tests' account may make databases: ALTER ROLE reska CREATEDB, as an administrator",
            );
        }
        hang_up(connection).await;
        let (place, _) = schema.server.rsplit_once('/').expect("an address");
        let own = format!("{place}/{name}");
        schema.made_in = Some(std::mem::replace(&mut schema.server, own));
        let make = format!("CREATE SCHEMA {}", schema.name);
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
        hang_up(connection).await;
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
        let mut session = self.stay("").await;
        let lines = session.lines(query).await;
        hang_up(session.0).await;
        lines
    }

    /// Takes the schema away.
    ///
    /// # Panics
    ///
    /// When the database refuses.
    pub async fn remove(mut self) {
        let what = if let Some(server) = self.made_in.take() {
            self.server = server;
            // Not `WITH (FORCE)`, which would also have to end an autovacuum of the system's. Without
            // it, that one is asked to go.
            let end = "SELECT pg_terminate_backend(pid, 10000) FROM pg_stat_activity
                WHERE usename = current_user AND datname";
            self.plain(&format!("{end} = '{}'", self.name)).await;
            format!("DROP DATABASE {}", self.name)
        } else {
            format!("DROP SCHEMA {} CASCADE", self.name)
        };
        self.plain(&what).await;
    }
}
