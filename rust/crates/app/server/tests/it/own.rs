/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:31:13.071801
+ Revised: 	2026/12/26 00:31:13.071801
*/

//! What the program does for itself, as its updater calls it.

use std::process::{Command, Output};

use renar_platform_database::BASELINE;
use renar_server::version;
use renar_test_database::TestSchema;

fn program(argument: &str, schema: Option<&TestSchema>) -> Output {
    let mut program = Command::new(env!("CARGO_BIN_EXE_renar-server"));
    program.arg(argument).current_dir(std::env::temp_dir());
    if let Some(schema) = schema {
        program.env("DATABASE_URL", schema.address().expose());
    }
    program.output().expect("the program runs")
}

#[test]
fn it_says_which_database_it_needs_without_one() {
    let said = program("schema", None);
    assert!(said.status.success());
    let said: serde_json::Value = serde_json::from_slice(&said.stdout).expect("JSON");
    assert_eq!(said["version"], version());
    assert_eq!(said["from"][0], BASELINE);
    let from = said["from"].as_array().expect("a list");
    assert_eq!(from.last(), Some(&said["revision"]));
}

#[tokio::test]
async fn it_brings_a_database_up_to_date() {
    let schema = TestSchema::new().await;
    for expected in ["the database is at ", "the database is up to date"] {
        let done = program("migrate", Some(&schema));
        let said = String::from_utf8_lossy(&done.stdout);
        assert!(
            done.status.success() && said.starts_with(expected),
            "{done:?}"
        );
    }
    let broken = "UPDATE alembic_version SET version_num = 'unknown'";
    schema.run(broken).await;
    let refused = program("migrate", Some(&schema));
    let why = String::from_utf8_lossy(&refused.stderr);
    assert_eq!(refused.status.code(), Some(1));
    assert!(
        why.contains("migrate: the database is at revision unknown"),
        "{why}"
    );
    schema.remove().await;
}
