/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:28:36.462260
+ Revised: 	2026/12/29 19:45:27.214804
*/

//! Asking through a proxy only.

use std::time::Duration;

use renar_fake_service::{Canned, FakeProxy, FakeService};
use renar_outside_http::{BadProxy, Client, Extras, Unanswered};

const WAIT: Duration = Duration::from_secs(5);

async fn service() -> FakeService {
    let answer = |_: &_| Canned::new(302, "text/plain", "x").with("location", "http://else.test/");
    FakeService::start(answer).await.expect("a port")
}

#[tokio::test]
async fn the_proxy_gets_the_name_and_a_redirect_is_not_followed() {
    let service = service().await;
    let proxy = FakeProxy::start(&[("known.test", service.address())]).await;
    let proxy = proxy.expect("a port");
    let client = Client::through(proxy.address(), WAIT).expect("a proxy");
    let reply = client.get("http://known.test/x", Extras::default()).await;
    assert_eq!(reply.expect("an answer").status, 302);
    assert_eq!(proxy.reached(), ["known.test"]);
    let none = client.get("http://unknown.test/x", Extras::default()).await;
    assert!(none.is_err());
    assert_eq!(proxy.reached(), ["unknown.test"]);
}

/// What would answer directly isn't reached when the proxy is gone.
#[tokio::test]
async fn without_the_proxy_there_is_no_answer() {
    let service = service().await;
    let client = Client::through("socks5h://127.0.0.1:9", WAIT).expect("a proxy");
    let reply = client.get(service.address(), Extras::default()).await;
    assert!(matches!(reply, Err(Unanswered::NotReached(_))), "{reply:?}");
    assert!(service.received().is_empty());
}

#[test]
fn another_kind_of_proxy_is_refused() {
    for other in [
        "",
        "127.0.0.1:9050",
        "socks5://127.0.0.1:9050",
        "http://127.0.0.1:1",
    ] {
        let refused = Client::through(other, WAIT);
        assert_eq!(refused.err(), Some(BadProxy::Kind), "{other}");
    }
    let odd = Client::through("socks5h://proxy.example:no-port", WAIT);
    assert_eq!(odd.err(), Some(BadProxy::Address));
}
