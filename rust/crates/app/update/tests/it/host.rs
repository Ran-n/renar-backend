/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.355515
+ Revised: 	2026/12/26 01:58:45.209034
*/

//! The real computer, as far as it goes without systemd.

use std::time::Duration;

use renar_fake_service::{Canned, FakeService};
use renar_update::{Control, Host, Machine};
use serde_json::json;

fn host(server: &FakeService) -> Host {
    let (_, place) = server.address().split_once("//").expect("an address");
    Host {
        control: Control::Program("no-such-program-of-the-tests".into()),
        listen: place.parse().expect("an address and a port"),
        patience: Duration::from_secs(1),
    }
}

#[tokio::test]
async fn a_server_is_well_when_it_says_the_right_version() {
    let answer = Canned::json(200, &json!({"status": "ok", "version": "1.1.0"}));
    let server = FakeService::start(move |_| answer.clone()).await;
    let host = host(&server.expect("a port"));
    host.answers("1.1.0")
        .await
        .expect_err("the port is closed again");
    let answer = Canned::json(200, &json!({"status": "ok", "version": "1.1.0"}));
    let server = FakeService::start(move |_| answer.clone()).await;
    let server = server.expect("a port");
    let host = self::host(&server);
    host.answers("1.1.0").await.expect("it does");
    let other = host.answers("1.2.0").await.expect_err("another version");
    assert!(other.0.contains("version 1.1.0 answers instead of 1.2.0"));
}

#[tokio::test]
async fn a_server_that_runs_must_be_where_it_is_looked_for() {
    let answer = Canned::json(200, &json!({"status": "ok", "version": "1.0.0"}));
    let server = FakeService::start(move |_| answer.clone()).await;
    let server = server.expect("a port");
    let mut host = host(&server);
    host.is_found("1.0.0").await.expect("it is there");
    let why = host.is_found("0.9.0").await.expect_err("another one").0;
    assert!(why.contains("SERVER_PORT"), "{why}");
    // On every interface: this computer itself is asked.
    host.listen.set_ip(std::net::Ipv4Addr::UNSPECIFIED.into());
    host.is_found("1.0.0").await.expect("it is there");
}

#[tokio::test]
async fn a_program_that_isnt_there_is_told() {
    let server = FakeService::start(|_| Canned::json(200, &json!({}))).await;
    let host = host(&server.expect("a port"));
    let why = host.stop().await.expect_err("there is no such program");
    assert!(why.0.contains("no-such-program-of-the-tests can't be run"));
    let nothing = std::env::temp_dir().join("renar-no-such-program");
    assert!(host.needs(&nothing).await.is_err());
    assert!(host.free_space(&std::env::temp_dir()).expect("room") > 0);
}
