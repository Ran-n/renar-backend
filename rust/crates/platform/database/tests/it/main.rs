/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.048426
+ Revised: 	2026/12/27 18:12:54.077485
*/

//! The database's statements against a real server, each test in a schema of its own.

mod bans;
mod failures;
mod library;
mod migrations;
mod panel;
mod pictures;
mod schema;
mod site;
mod social;
mod statistics;
mod titles;
mod transfers;
mod upkeep;
mod usage;

use renar_platform_database::{Database, History};
use renar_platform_settings::{DatabaseLimits, Env, Seeds, Settings};
use renar_test_database::TestSchema;

const LIMITS: DatabaseLimits = DatabaseLimits {
    connections: 15,
    statement_s: 1,
    idle_transaction_s: 1,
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

/// The seeds of an environment.
fn seeds(given: &[(&str, &str)]) -> Seeds {
    let address = ("DATABASE_URL", "postgresql://u@127.0.0.1/d");
    let given = given.iter().chain([&address]);
    let env = Env::of(given.map(|(name, value)| ((*name).to_owned(), (*value).to_owned())));
    Settings::read(env, std::path::Path::new("."))
        .expect("settings")
        .seeds
}
