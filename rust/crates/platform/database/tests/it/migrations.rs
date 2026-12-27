/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:27:25.950279
+ Revised: 	2026/12/27 18:04:53.402682
*/

//! Bringing an older database up to date: all of it or nothing.

use std::time::Duration;

use renar_platform_database::{
    BASELINE, Database, History, Migration, Prepared, SCHEMA_LOCK, SchemaError,
};
use renar_platform_settings::Secret;
use renar_test_database::TestSchema;

use crate::{LIMITS, done, made_alone, made_at_baseline, open};

const PATIENCE: Duration = Duration::from_secs(20);
const REVISION: &str = "SELECT version_num FROM alembic_version";
const NOTES: &str = "SELECT text FROM test_notes ORDER BY 1";
const TWO: &[Migration] = &[
    Migration {
        revision: "0001_notes",
        statements: "CREATE TABLE test_notes (text text); INSERT INTO test_notes VALUES ('one');
            CREATE FUNCTION test_count() RETURNS bigint LANGUAGE sql
                AS $$ SELECT count(*) FROM test_notes; $$;",
    },
    Migration {
        revision: "0002_more",
        statements: "INSERT INTO test_notes VALUES ('two')",
    },
];
const BROKEN: &[Migration] = &[
    TWO[0],
    Migration {
        revision: "0002_broken",
        statements: "INSERT INTO test_notes VALUES ('two'); SELECT 1 / 0",
    },
];

#[tokio::test]
async fn a_database_is_brought_up_to_date_and_then_left_alone() {
    let (schema, database) = made_at_baseline().await;
    let behind = database.prepare(History::of(TWO)).await;
    let behind = behind.expect_err("it lacks two changes");
    assert!(matches!(&behind, SchemaError::Behind { found, .. } if found == BASELINE));
    assert!(behind.to_string().contains("renar-server migrate"));
    let done_now = database.migrate(History::of(TWO)).await.expect("both");
    assert_eq!(done_now, ["0001_notes", "0002_more"]);
    assert_eq!(schema.lines(REVISION).await, ["0002_more"]);
    assert_eq!(schema.lines(NOTES).await, ["one", "two"]);
    let again = database.migrate(History::of(TWO)).await.expect("nothing");
    assert!(again.is_empty());
    let known = database.prepare(History::of(TWO)).await;
    assert_eq!(known.expect("its own schema"), Prepared::Recognised);
    let older = database.prepare(History::OURS).await;
    let older = older.expect_err("an older server doesn't know it");
    assert!(matches!(older, SchemaError::OtherRevision { .. }));
    let settled = database
        .settled_revision(PATIENCE)
        .await
        .expect("a revision");
    assert_eq!(settled.as_deref(), Some("0002_more"));
    done((schema, database)).await;
}

#[tokio::test]
async fn an_empty_database_gets_every_change() {
    for is_server in [true, false] {
        let schema = TestSchema::new().await;
        let database = open(&schema);
        assert_eq!(database.settled_revision(PATIENCE).await, Ok(None));
        if is_server {
            let prepared = database.prepare(History::of(TWO)).await;
            assert_eq!(prepared.expect("an empty one"), Prepared::Created);
        } else {
            let made = database.migrate(History::of(TWO)).await;
            assert_eq!(made.expect("all"), [BASELINE, "0001_notes", "0002_more"]);
        }
        assert_eq!(schema.lines(NOTES).await, ["one", "two"]);
        done((schema, database)).await;
    }
}

#[tokio::test]
async fn a_change_that_fails_takes_the_others_with_it() {
    let (schema, database) = made_at_baseline().await;
    let failed = database.migrate(History::of(BROKEN)).await;
    let failed = failed.expect_err("it divides by zero");
    assert!(matches!(failed, SchemaError::Migration("0002_broken", _)));
    assert_eq!(schema.lines(REVISION).await, [BASELINE]);
    let left = "SELECT tablename::text FROM pg_tables
        WHERE schemaname = current_schema() AND tablename = 'test_notes'";
    assert!(schema.lines(left).await.is_empty());
    done((schema, database)).await;
}

#[tokio::test]
async fn two_at_once_make_each_change_once() {
    let (schema, database) = made_at_baseline().await;
    let other = open(&schema);
    let migrate = |database: Database| async move { database.migrate(History::of(TWO)).await };
    let (one, two) = tokio::join!(migrate(database.clone()), migrate(other.clone()));
    let count = one.expect("done").len() + two.expect("done").len();
    assert_eq!(count, 2);
    assert_eq!(schema.lines(NOTES).await, ["one", "two"]);
    other.close().await;
    done((schema, database)).await;
}

/// The tests' account can't make another, so it works in a schema of the system's own account.
#[tokio::test]
async fn nothing_is_changed_that_belongs_to_another_account() {
    let schema = TestSchema::new().await;
    let foreign = schema
        .address()
        .expose()
        .replace(schema.name(), "pg_catalog");
    let database = Database::new(&Secret::new(foreign), LIMITS).expect("an address");
    let refused = database.migrate(History::OURS).await;
    let Err(SchemaError::Foreign(told)) = refused else {
        panic!("it isn't ours: {refused:?}")
    };
    assert!(told.contains("Nothing was migrated") && told.contains(" OWNER TO "));
    assert!(database.check_ownership().await.is_err());
    database.close().await;
    let own = open(&schema);
    own.prepare(History::OURS).await.expect("its own");
    own.check_ownership().await.expect("all of it is ours");
    assert!(own.size().await.expect("a size") > 1_000_000);
    done((schema, own)).await;
}

/// The server's role can hold the lock for as long as it likes, and a killed server's session may
/// stay: neither may keep an updater from going back.
#[tokio::test]
async fn whoever_holds_the_schema_is_waited_for_only_so_long_and_can_be_ended() {
    let (schema, database) = made_alone().await;
    let hold = format!(
        "BEGIN; SELECT pg_advisory_xact_lock(hashtextextended(current_schema()::text, {SCHEMA_LOCK}))"
    );
    let mut holder = schema.stay(&hold).await;
    let mut writer = schema.stay("BEGIN; LOCK TABLE users").await;
    let mut other = schema.stay("SELECT 1").await;
    let short = Duration::from_millis(200);
    let failed = database.settled_revision(short).await;
    let failed = failed.expect_err("somebody holds it").to_string();
    assert!(failed.contains("55P03"), "{failed}");
    // The session that made the schema may still be on its way out.
    assert!(database.end_leftovers().await.expect("they end") >= 3);
    assert!(!holder.is_alive().await && !writer.is_alive().await);
    assert!(!other.is_alive().await, "it could take the lock next");
    let settled = database.settled_revision(PATIENCE).await;
    let newest = Some(History::OURS.newest());
    assert_eq!(settled.expect("a revision").as_deref(), newest);
    done((schema, database)).await;
}

/// The caller may have more connections open than the one that ends the others.
#[tokio::test]
async fn ending_the_others_leaves_the_caller_able_to_work() {
    let (schema, database) = made_alone().await;
    let open = tokio::join!(database.begin(), database.begin(), database.begin());
    assert!(open.0.is_ok() && open.1.is_ok() && open.2.is_ok());
    drop(open);
    database.end_leftovers().await.expect("they end");
    let ask = || database.settled_revision(PATIENCE);
    for revision in <[_; 3]>::from(tokio::join!(ask(), ask(), ask())) {
        let newest = Some(History::OURS.newest());
        assert_eq!(revision.expect("a revision").as_deref(), newest);
    }
    done((schema, database)).await;
}
