/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:31:13.071801
+ Revised: 	2026/12/28 09:32:43.124473
*/

//! What the program does for itself, as its updater calls it.

use std::process::{Command, Output};

use renar_platform_database::BASELINE;
use renar_server::version;
use renar_test_database::TestSchema;

fn program(arguments: &str, schema: Option<&TestSchema>) -> Output {
    let mut program = Command::new(env!("CARGO_BIN_EXE_renar-server"));
    let arguments = arguments.split_whitespace();
    program.args(arguments).current_dir(std::env::temp_dir());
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

/// The updater asks this while the old server still runs, so a setting that only the new version
/// refuses has to be told here, not when the server is stopped.
#[test]
fn it_refuses_settings_it_could_not_start_with() {
    let schema = |settings: &[(&str, &str)]| {
        let mut program = Command::new(env!("CARGO_BIN_EXE_renar-server"));
        program.arg("schema").current_dir(std::env::temp_dir());
        program.envs(settings.iter().copied());
        program.output().expect("the program runs")
    };
    let address = ("DATABASE_URL", "postgresql://renar@127.0.0.1:1/renar");
    let range = ("EXEMPT_IPS", r#"["192.0.2.0/24"]"#);
    let refused = schema(&[address, range]);
    let why = String::from_utf8_lossy(&refused.stderr);
    assert_eq!(refused.status.code(), Some(1));
    assert!(why.starts_with("schema: EXEMPT_IPS must hold IP"), "{why}");
    assert!(refused.stdout.is_empty(), "{refused:?}");
    // Good settings, and none of a server's.
    let one = ("EXEMPT_IPS", r#"["192.0.2.7"]"#);
    for settings in [&[address, one][..], &[range]] {
        let said = schema(settings);
        assert!(said.status.success(), "{said:?}");
        assert!(serde_json::from_slice::<serde_json::Value>(&said.stdout).is_ok());
    }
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

/// Somebody who only asks what `migrate` does mustn't have the database changed.
#[tokio::test]
async fn what_takes_nothing_does_nothing_when_it_is_given_something() {
    let schema = TestSchema::new().await;
    for name in ["migrate", "schema"] {
        for help in ["--help", "-h", "now --help"] {
            let asked = program(&format!("{name} {help}"), Some(&schema));
            let said = String::from_utf8_lossy(&asked.stdout);
            let usage = format!("usage: renar-server {name}");
            assert!(
                asked.status.success() && said.starts_with(&usage),
                "{asked:?}"
            );
        }
        for wrong in ["--dry-run", "now"] {
            let refused = program(&format!("{name} {wrong}"), Some(&schema));
            let why = String::from_utf8_lossy(&refused.stderr);
            assert_eq!(refused.status.code(), Some(2));
            assert!(why.starts_with(&format!("{name}: {wrong}?")), "{why}");
            assert!(refused.stdout.is_empty(), "{refused:?}");
        }
    }
    let tables = "SELECT tablename::text FROM pg_tables WHERE schemaname = current_schema()";
    assert!(schema.lines(tables).await.is_empty());
    schema.remove().await;
}

/// As with every other command: 2 when it was called wrongly, 1 when it couldn't.
#[test]
fn what_is_called_wrongly_ends_with_two() {
    for (line, wrong) in [
        ("units --bogus", "units: --bogus?"),
        ("units --root", "units: --root?"),
        ("update --bogus", "update: --bogus?"),
        ("update --bogus now", "update: --bogus?"),
    ] {
        let refused = program(line, None);
        let why = String::from_utf8_lossy(&refused.stderr);
        assert_eq!(refused.status.code(), Some(2), "{line}: {why}");
        assert!(why.starts_with(wrong), "{line}: {why}");
        assert!(refused.stdout.is_empty(), "{refused:?}");
    }
    // Without settings it is called rightly and can do nothing.
    assert_eq!(program("update", None).status.code(), Some(1));
}
