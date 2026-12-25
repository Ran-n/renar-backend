/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:03.931544
+ Revised: 	2026/12/25 16:38:39.536120
*/

//! When a service is asked again, against a stand-in of this PC.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use renar_fake_service::{Canned, FakeService};
use renar_outside_http::{Client, Extras, Redirects, Unanswered};

/// Answers with these statuses in turn, the last one for ever.
async fn answering(statuses: &'static [u16]) -> FakeService {
    let asked = AtomicUsize::new(0);
    let answer = move |_: &_| {
        let turn = asked.fetch_add(1, Ordering::Relaxed);
        let status = statuses[turn.min(statuses.len() - 1)];
        Canned::new(status, "text/plain", "x").with("retry-after", "0")
    };
    FakeService::start(answer).await.expect("a port")
}

fn client() -> Client {
    Client::new(Duration::from_secs(5), Redirects::Given)
}

async fn status_and_tries(statuses: &'static [u16]) -> (u16, usize) {
    let service = answering(statuses).await;
    let what = ("a service", service.address(), "/x");
    let reply = client().get_insisting(what, Extras::default()).await;
    (reply.expect("an answer").status, service.received().len())
}

#[tokio::test]
async fn only_what_may_pass_is_asked_again() {
    assert_eq!(status_and_tries(&[200]).await, (200, 1));
    assert_eq!(status_and_tries(&[404]).await, (404, 1));
    assert_eq!(status_and_tries(&[429, 503, 200]).await, (200, 3));
    assert_eq!(status_and_tries(&[500]).await, (500, 3));
}

#[tokio::test]
async fn a_body_past_the_limit_isnt_read() {
    let service = FakeService::start(|_| Canned::new(200, "text/plain", "x".repeat(100)))
        .await
        .expect("a port");
    let ask = |most| {
        let client = client().at_most(most);
        let address = service.address().to_owned();
        async move { client.get(&address, Extras::default()).await }
    };
    assert_eq!(ask(100).await.expect("an answer").body.len(), 100);
    assert_eq!(
        ask(99).await.expect_err("too much"),
        Unanswered::TooLarge(99)
    );
}

#[tokio::test]
async fn a_service_that_isnt_there_is_told_apart() {
    let lost = client().get("http://127.0.0.1:9/", Extras::default()).await;
    assert!(matches!(lost, Err(Unanswered::NotReached(_))), "{lost:?}");
}
