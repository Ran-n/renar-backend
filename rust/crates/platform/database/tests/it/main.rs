/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.048426
+ Revised: 	2026/12/29 17:07:28.035743
*/

//! The database's statements against a real server, each test in a schema of its own.

mod bans;
mod dues;
mod episode_counts;
mod failures;
mod flagged;
mod follows;
mod giving_way;
mod joining;
mod keys;
mod large;
mod leaks;
mod library;
mod migrations;
mod numbers;
mod ours;
mod panel;
mod pictures;
mod popular;
mod recounts;
mod removal;
mod schema;
mod seen;
mod shared_out;
mod site;
mod social;
mod statistics;
mod taken_back;
mod titles;
mod trackers;
mod transfers;
mod upkeep;
mod usage;
mod year_titles;

use std::time::Duration;

use renar_platform_database::{Database, History};
use renar_platform_settings::{DatabaseLimits, Env, Seeds, Settings};
use renar_test_database::TestSchema;

/// Enough for a busy computer. What blocks another for good is found by the database itself.
const LIMITS: DatabaseLimits = DatabaseLimits {
    connections: 15,
    connect_s: 30,
    statement_s: 30,
    idle_transaction_s: 30,
};

fn open(schema: &TestSchema) -> Database {
    Database::new(&schema.address(), LIMITS).expect("an address")
}

/// A schema with Renar's tables, and the database that works in it.
async fn made() -> (TestSchema, Database) {
    filled(TestSchema::new().await).await
}

/// The same in a database of its own, for what ends every session in it.
async fn made_alone() -> (TestSchema, Database) {
    filled(TestSchema::alone().await).await
}

/// A schema as it was before the first change made here.
async fn made_at_baseline() -> (TestSchema, Database) {
    at_baseline(TestSchema::new().await).await
}

async fn at_baseline(schema: TestSchema) -> (TestSchema, Database) {
    let database = open(&schema);
    let made = database.prepare(History::of(&[])).await;
    made.expect("an empty schema");
    (schema, database)
}

async fn filled(schema: TestSchema) -> (TestSchema, Database) {
    let database = open(&schema);
    database
        .prepare(History::OURS)
        .await
        .expect("an empty schema");
    (schema, database)
}

async fn done((schema, database): (TestSchema, Database)) {
    database.close().await;
    schema.remove().await;
}

/// Waits until somebody waits for a row of a table.
async fn until_one_waits_for(schema: &TestSchema, table: &str) {
    until_so_many_wait_for(schema, table, 1).await;
}

/// The same for so many at once.
async fn until_so_many_wait_for(schema: &TestSchema, table: &str, count: i32) {
    // Who waits for a row that is being deleted waits for the transaction, not for the row.
    let waiting = format!(
        "SELECT (count(DISTINCT pid) >= {count})::text FROM pg_locks AS at JOIN pg_locks AS wanted USING (pid)
        WHERE at.relation = '{table}'::regclass AND NOT wanted.granted"
    );
    for _ in 0..1000 {
        if schema.lines(&waiting).await == ["true"] {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("fewer than {count} wait for a row of {table}");
}

/// The seeds of an environment.
fn seeds(given: &[(&str, &str)]) -> Seeds {
    let address = ("DATABASE_URL", "postgresql://u@127.0.0.1/d");
    let given = given.iter().chain([&address]);
    let env = Env::of(given.map(|(name, value)| ((*name).to_owned(), (*value).to_owned())));
    Settings::read(env, std::path::Path::new("."))
        .expect("settings")
        .seeds
}
