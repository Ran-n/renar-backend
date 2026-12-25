/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.984282
+ Revised: 	2026/12/25 20:36:58.435088
*/

use renar_platform_database::{Database, Failure, Kind};
use renar_platform_settings::Secret;

use crate::{LIMITS, done, made};

const SLOW: &str = "CREATE FUNCTION slow() RETURNS trigger LANGUAGE plpgsql AS
    $$ BEGIN PERFORM pg_sleep(30); RETURN new; END $$;
    CREATE TRIGGER slow BEFORE INSERT ON login_events FOR EACH ROW EXECUTE FUNCTION slow();
    INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now())";

#[tokio::test]
async fn a_statement_and_a_pause_that_take_too_long_are_ended() {
    let (schema, database) = made().await;
    schema.run(SLOW).await;
    let mut work = database.begin().await.expect("a transaction");
    let slow = work
        .record_login((1, "x"), chrono::Utc::now())
        .await
        .expect_err("too slow");
    assert_eq!(slow.kind(), Kind::TimeLimit);
    drop(work);
    let mut work = database.begin().await.expect("a transaction");
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let idle = work.has_admin().await.expect_err("idle too long");
    assert_eq!(idle.kind(), Kind::Disconnected, "{idle}");
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn a_value_that_does_not_fit_is_the_callers_mistake_and_is_not_quoted() {
    let (schema, database) = made().await;
    let failure = database
        .ban_ip(&"9".repeat(46), "x")
        .await
        .expect_err("too long");
    assert_eq!(failure.kind(), Kind::Unstorable);
    let nul = database.ban_ip("\0", "x").await.expect_err("a NUL");
    assert_eq!(nul.kind(), Kind::Unstorable);
    schema
        .run("CREATE UNIQUE INDEX one_reason ON banned_ips (reason)")
        .await;
    database
        .ban_ip("203.0.113.1", "private")
        .await
        .expect("a ban");
    let twice: Failure = database
        .ban_ip("203.0.113.2", "private")
        .await
        .expect_err("twice");
    assert_eq!(twice.kind(), Kind::Other);
    assert!(twice.to_string().starts_with("sqlstate 23505"));
    assert!(!format!("{twice:?}{twice}").contains("private"));
    done((schema, database)).await;
}

#[tokio::test]
async fn a_migration_under_a_running_server_costs_one_request() {
    let (schema, database) = made().await;
    let ask = || async {
        let mut work = database.begin().await?;
        work.account_by_key("ana")
            .await
            .map(|found| found.is_none())
    };
    for _ in 0..3 {
        assert_eq!(ask().await, Ok(true));
    }
    schema
        .run("ALTER TABLE users ADD COLUMN new_one integer")
        .await;
    let stale = ask().await.expect_err("an old plan");
    assert_eq!(stale.kind(), Kind::StalePlan, "{stale}");
    database.heal(&stale);
    assert_eq!(ask().await, Ok(true));
    done((schema, database)).await;
}

#[tokio::test]
async fn no_database_is_an_error_without_the_address() {
    let address = Secret::new("postgresql+psycopg://ana@127.0.0.1:1/hidden".into());
    let database = Database::new(&address, LIMITS).expect("an address");
    let failure = database.banned_ips().await.expect_err("nobody there");
    assert!(!format!("{failure:?}").contains("hidden"));
    let refused = Database::new(&Secret::new("sqlite:///hidden".into()), LIMITS);
    assert!(refused.is_err_and(|error| !error.to_string().contains("hidden")));
}
