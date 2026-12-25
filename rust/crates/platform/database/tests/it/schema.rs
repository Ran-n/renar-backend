/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.111066
+ Revised: 	2026/12/26 00:27:26.249910
*/

use std::collections::BTreeSet;
use std::path::Path;

use renar_platform_database::{BASELINE, History, Prepared, SchemaError};
use renar_test_database::TestSchema;

use crate::{done, made, open};

const TABLES: &str = "SELECT c.relname || ' ' || c.relkind::text || ' ' || c.oid
    FROM pg_class c WHERE c.relnamespace = current_schema()::regnamespace ORDER BY 1";

#[tokio::test]
async fn an_empty_database_gets_the_schema_and_a_known_one_is_left_alone() {
    let (schema, database) = made().await;
    let before = schema.lines(TABLES).await;
    assert!(before.len() > 100);
    assert_eq!(
        schema
            .lines("SELECT version_num FROM alembic_version")
            .await,
        [BASELINE]
    );
    let again = database
        .prepare(History::OURS)
        .await
        .expect("a known schema");
    assert_eq!(again, Prepared::Recognised);
    assert_eq!(schema.lines(TABLES).await, before);
    done((schema, database)).await;
}

#[tokio::test]
async fn two_servers_starting_at_once_make_it_once() {
    let schema = TestSchema::new().await;
    let database = open(&schema);
    let (one, other) = tokio::join!(
        database.prepare(History::OURS),
        database.prepare(History::OURS)
    );
    let mut prepared = [one.expect("prepared"), other.expect("prepared")];
    prepared.sort_by_key(|prepared| *prepared == Prepared::Created);
    assert_eq!(prepared, [Prepared::Recognised, Prepared::Created]);
    done((schema, database)).await;
}

#[tokio::test]
async fn another_revision_is_refused_and_left_as_it_was() {
    let schema = TestSchema::new().await;
    schema
        .run(
            "CREATE TABLE alembic_version (version_num varchar(32));
            INSERT INTO alembic_version VALUES ('0123456789ab');",
        )
        .await;
    let database = open(&schema);
    let refused = database
        .prepare(History::OURS)
        .await
        .expect_err("another revision");
    assert!(
        matches!(&refused, SchemaError::OtherRevision { found, .. } if found == "0123456789ab")
    );
    assert!(refused.to_string().contains(BASELINE));
    assert_eq!(schema.lines(TABLES).await.len(), 1);
    done((schema, database)).await;
}

#[tokio::test]
async fn tables_without_a_revision_are_refused() {
    for tables in [
        "CREATE TABLE theirs (id int)",
        "CREATE TABLE alembic_version (version_num text)",
    ] {
        let schema = TestSchema::new().await;
        schema.run(tables).await;
        let database = open(&schema);
        assert!(
            matches!(
                database.prepare(History::OURS).await,
                Err(SchemaError::Unknown)
            ),
            "{tables}"
        );
        done((schema, database)).await;
    }
}

/// The names in quotes after `name =` or `name:` in a migration.
fn quoted(migration: &str, name: &str) -> Vec<String> {
    let line = migration.lines().find(|line| {
        line.strip_prefix(name)
            .is_some_and(|rest| rest.starts_with([' ', ':', '=']))
    });
    let quoted = line
        .unwrap_or_default()
        .split(['"', '\''])
        .skip(1)
        .step_by(2);
    quoted.map(str::to_owned).collect()
}

/// A migration added to the Python server makes the baseline old: run `scripts/baseline.py`, and
/// give `BASELINE` the new revision. That ends with the first change in `History::OURS`: from then on
/// only this server changes the schema.
#[test]
fn the_baseline_is_the_last_migration() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../alembic/versions");
    let (mut made, mut followed) = (BTreeSet::new(), BTreeSet::new());
    for entry in std::fs::read_dir(folder).expect("the migrations") {
        let path = entry.expect("an entry").path();
        if path.extension().is_some_and(|end| end == "py") {
            let migration = std::fs::read_to_string(path).expect("a migration");
            made.extend(quoted(&migration, "revision"));
            followed.extend(quoted(&migration, "down_revision"));
        }
    }
    let last: Vec<_> = made.difference(&followed).collect();
    assert_eq!(last, [BASELINE]);
}
