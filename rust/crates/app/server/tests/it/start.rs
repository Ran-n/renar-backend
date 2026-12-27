/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.025505
+ Revised: 	2026/12/27 23:59:21.183306
*/

use std::path::Path;

use renar_server::{StartError, prepare, version};
use renar_test_database::TestSchema;

use crate::running::{KEY, Running, settings};

const HERE: &str = ".";

async fn refusal(schema: &TestSchema, more: &[(&str, &str)]) -> StartError {
    let settings = settings(schema, Path::new(HERE), more);
    let Err(refused) = prepare(settings).await else {
        panic!("it started with {more:?}")
    };
    refused
}

#[tokio::test]
async fn a_weak_key_or_the_old_shared_login_stops_it() {
    let schema = TestSchema::new().await;
    let weak = refusal(
        &schema,
        &[("SECRET_KEY", "change-me-please-0123456789abcdefgh")],
    )
    .await;
    assert!(matches!(weak, StartError::ForgeableKey(_)));
    let old = [("ADMIN_USERNAME", "x"), ("ADMIN_TOTP_SECRET", "SENTINEL")];
    let first = refusal(&schema, &old).await.to_string();
    assert!(
        first.starts_with("ADMIN_USERNAME, ADMIN_TOTP_SECRET in the server's environment")
            && first.contains("sudo renar admin-grant <username> admin")
            && !first.contains("uv run")
    );
    let admin = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
        VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now());
        INSERT INTO admin_accounts (user_id, role, granted_at) VALUES (1, 'admin', now())";
    schema.run(admin).await;
    let then = refusal(&schema, &old).await.to_string();
    assert!(then.contains("delete these lines") && !then.contains("admin-grant"));
    assert!(!format!("{first}{then}").contains("SENTINEL"));
    schema.remove().await;
}

#[test]
fn it_says_the_python_servers_version() {
    assert!(
        version().split('.').all(|part| part.parse::<u32>().is_ok()),
        "{}",
        version()
    );
    assert!(KEY.len() >= 32);
}

const LOGIN: &str = "username=seed_plain&password=correct+horse+1";

fn login(body: &str, length: usize) -> Vec<u8> {
    let head = "POST /auth/login HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\n\
        Content-Type: application/x-www-form-urlencoded\r\n";
    format!("{head}Content-Length: {length}\r\n\r\n{body}").into_bytes()
}

#[tokio::test]
async fn the_last_calls_are_counted_when_it_stops() {
    let server = Running::new("", &[]).await;
    assert_eq!(server.send(&login(LOGIN, LOGIN.len())).await.status, 200);
    let schema = server.stop().await;
    let counted = schema
        .lines("SELECT path || ' ' || count FROM endpoint_stats")
        .await;
    assert_eq!(counted, ["/auth/login 1"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_lost_table_is_a_bare_500_that_says_nothing() {
    let server = Running::new("", &[]).await;
    server.schema.run("DROP TABLE login_events").await;
    let answer = server.send(&login(LOGIN, LOGIN.len())).await;
    assert_eq!(
        (answer.status, answer.body.as_slice()),
        (500, b"Internal Server Error".as_slice())
    );
    let names: Vec<_> = answer
        .headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names, ["content-length", "content-type"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_body_without_a_length_is_measured_while_it_comes() {
    let server = Running::new("", &[]).await;
    let head = "POST /auth/login/code HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\n\
        Content-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n";
    let small = [head.as_bytes(), b"2\r\n{}\r\n0\r\n\r\n"].concat();
    assert_eq!(server.send(&small).await.status, 422);
    let size = 1024 * 1024 + 1;
    let big = [
        head.as_bytes(),
        format!("{size:x}\r\n").as_bytes(),
        &vec![b' '; size],
        b"\r\n0\r\n\r\n",
    ]
    .concat();
    let refused = server.send(&big).await;
    assert_eq!(
        (refused.status, refused.body.as_slice()),
        (413, br#"{"detail":"Request body too large"}"#.as_slice())
    );
    server.stop().await.remove().await;
}

#[tokio::test]
async fn without_the_guard_nobody_is_turned_away() {
    let server = Running::new(
        "",
        &[("ABUSE_GUARD_ENABLED", "false"), ("EXEMPT_IPS", "[]")],
    )
    .await;
    for _ in 0..7 {
        let wrong = LOGIN.replace("horse", "house");
        assert_eq!(server.send(&login(&wrong, wrong.len())).await.status, 401);
    }
    let bait = server
        .send(b"GET /.env HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\n\r\n")
        .await;
    assert_eq!(bait.status, 404);
    let schema = server.stop().await;
    assert_eq!(
        schema.lines("SELECT ip FROM banned_ips").await,
        Vec::<String>::new()
    );
    schema.remove().await;
}

#[test]
fn every_route_can_be_reached() {
    let hidden = renar_server::routes().hidden();
    assert!(
        hidden.is_empty(),
        "an earlier route takes these: {hidden:?}"
    );
}
