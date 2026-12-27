/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:33.347294
+ Revised: 	2026/12/27 23:59:21.269790
*/

//! `/svc` where the contract's cases don't look: near-misses of the secret, the bans guessing
//! earns, and two requests at once.

use renar_test_database::TestSchema;
use serde_json::{Value, json};

use super::read;
use crate::running::{Answer, Running};

const SECRET: &str = "a-made-up-service-secret-for-tests";
const BAN: &str = r#"{"ip": "203.0.113.9", "reason": "An invented reason."}"#;

/// A server with that secret, or none, whose guard lets everyone through, so that what `/svc`
/// itself does shows. `exempt` is its list of addresses left alone.
async fn server(secret: &str, exempt: &str) -> Running {
    let settings = [
        ("INTERNAL_SERVICE_SECRET", secret),
        ("EXEMPT_IPS", exempt),
        ("ABUSE_GUARD_ENABLED", "false"),
    ];
    Running::new("", &settings).await
}

async fn call(server: &Running, (call, secret): (&str, Option<&str>), body: &str) -> Answer {
    let secret = secret.map(|secret| format!("X-Internal-Secret: {secret}\r\n"));
    let secret = secret.unwrap_or_default();
    let length = body.len();
    let request = format!(
        "{call} HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\n{secret}\
         Content-Type: application/json\r\nContent-Length: {length}\r\n\r\n{body}"
    );
    server.send(request.as_bytes()).await
}

async fn lines(schema: &TestSchema, query: &str) -> Vec<String> {
    schema.lines(query).await
}

#[tokio::test]
async fn only_the_whole_secret_opens_it() {
    let server = server(SECRET, r#"["127.0.0.1"]"#).await;
    let longer = format!("{SECRET}x");
    let near = [
        None,
        Some(""),
        Some(&SECRET[1..]),
        Some(longer.as_str()),
        Some("é"),
    ];
    for secret in near.iter().cycle().take(12) {
        for route in ["GET /svc/bans", "POST /svc/bans", "POST /svc/strikes"] {
            let refused = call(&server, (route, *secret), BAN).await;
            assert_eq!(
                (refused.status, read(&refused)),
                (404, json!({"detail": "Not Found"})),
                "{route} {secret:?}"
            );
        }
    }
    let opened = call(&server, ("GET /svc/bans", Some(SECRET)), "").await;
    assert_eq!(read(&opened), json!({"ips": [], "temp_bans": {}}));
    // An exempt address is never punished, however often it is wrong.
    let schema = server.stop().await;
    let struck = "SELECT count(*)::text FROM strikes";
    assert_eq!(lines(&schema, struck).await, ["0"]);
    schema.remove().await;
}

#[tokio::test]
async fn without_a_configured_secret_nothing_opens_it() {
    let server = server("", r#"["127.0.0.1"]"#).await;
    for secret in [None, Some(""), Some("anything")] {
        let refused = call(&server, ("GET /svc/bans", secret), "").await;
        assert_eq!(refused.status, 404, "{secret:?}");
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_burst_of_guesses_is_one_offence() {
    let server = server(SECRET, "[]").await;
    let guess = || call(&server, ("GET /svc/bans", Some("wrong")), "");
    let guesses = futures_util::future::join_all((0..20).map(|_| guess())).await;
    assert!(guesses.iter().all(|refused| refused.status == 404));
    let schema = server.stop().await;
    let struck = "SELECT ip || '|' || count FROM strikes";
    assert_eq!(lines(&schema, struck).await, ["127.0.0.1|1"]);
    schema.remove().await;
}

#[tokio::test]
async fn guessing_ends_in_a_ban_for_good() {
    let server = server(SECRET, "[]").await;
    let before = "INSERT INTO strikes (ip, count, reason, last_offense_at)
        VALUES ('127.0.0.1', 4, 'the bans before', now())";
    server.schema.run(before).await;
    for _ in 0..10 {
        let refused = call(&server, ("GET /svc/bans", Some("wrong")), "").await;
        assert_eq!(refused.status, 404);
    }
    let schema = server.stop().await;
    let banned = "SELECT concat_ws('|', ip, reason) FROM banned_ips";
    let reason = "127.0.0.1|5 repeated offenses: repeated invalid /svc auth: >5/min";
    assert_eq!(lines(&schema, banned).await, [reason]);
    schema.remove().await;
}

#[tokio::test]
async fn two_at_once_store_one_ban_and_count_two_strikes() {
    let server = server(SECRET, "[]").await;
    let ban = || call(&server, ("POST /svc/bans", Some(SECRET)), BAN);
    let strike = || call(&server, ("POST /svc/strikes", Some(SECRET)), BAN);
    let (one, other) = tokio::join!(ban(), ban());
    assert_eq!((one.status, other.status), (200, 200));
    let (one, other) = tokio::join!(strike(), strike());
    let answers = [read(&one), read(&other)];
    assert!(answers.iter().all(|answer| answer["permanent"] == false));
    // The second offence bans twice as long, and the longer ban is the one in force.
    let listed = read(&call(&server, ("GET /svc/bans", Some(SECRET)), "").await);
    let until = |answer: &Value| answer["banned_until"].as_f64().expect("a moment");
    let longest = answers.iter().map(until).fold(0.0, f64::max);
    let kept = listed["temp_bans"]["203.0.113.9"]
        .as_f64()
        .expect("a moment");
    assert!((kept - longest).abs() < 1.0, "{kept} {longest}");
    let schema = server.stop().await;
    let counts = "SELECT (SELECT count(*) FROM banned_ips) || '|' || count FROM strikes";
    assert_eq!(lines(&schema, counts).await, ["1|2"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_ban_that_can_not_be_stored_is_a_server_error() {
    let rows = "ALTER TABLE banned_ips ADD CONSTRAINT none_stored CHECK (false);";
    let settings = [
        ("INTERNAL_SERVICE_SECRET", SECRET),
        ("ABUSE_GUARD_ENABLED", "false"),
    ];
    let server = Running::new(rows, &settings).await;
    let failed = call(&server, ("POST /svc/bans", Some(SECRET)), BAN).await;
    assert_eq!(failed.status, 500);
    server.stop().await.remove().await;
}

/// The guard is on here: what `/svc` bans is refused by it from the next request on.
#[tokio::test]
async fn a_strike_and_guessing_ban_the_caller_here_at_once() {
    let strike = r#"{"ip": "127.0.0.1", "reason": "An invented reason."}"#;
    for (route, secret, times) in [
        ("POST /svc/strikes", SECRET, 1),
        ("GET /svc/bans", "wrong", 6),
    ] {
        let settings = [("INTERNAL_SERVICE_SECRET", SECRET), ("EXEMPT_IPS", "[]")];
        let server = Running::new("", &settings).await;
        let before = server.ask("GET /health", "", "").await;
        assert_eq!(before.status, 200);
        for _ in 0..times {
            call(&server, (route, Some(secret)), strike).await;
        }
        let after = server.ask("GET /health", "", "").await;
        assert_eq!(after.status, 429, "{route}");
        server.stop().await.remove().await;
    }
}
