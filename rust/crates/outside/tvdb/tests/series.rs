/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:05.287707
+ Revised: 	2026/12/25 16:38:40.791805
*/

//! `TheTVDB`'s client, against a stand-in on this PC.

use std::sync::atomic::{AtomicUsize, Ordering};

use renar_fake_service::{Canned, FakeService, Received};
use renar_outside_tvdb::{Tvdb, series_id};
use renar_platform_settings::Secret;
use serde_json::json;

fn record(asked: &Received) -> Canned {
    let record = match asked.path.as_str() {
        "/series/7/extended" => json!({
            "name": " Larkhollow ", "aliases": [{"name": "Lark"}, "Hollow", "Lark", 5], "year": "2001",
            "image": "https://artworks.thetvdb.com/x.jpg", "status": {"name": "Ended"}, "averageRuntime": 44,
        }),
        "/series/7/episodes/default" => json!({"episodes": [
            {"seasonNumber": 1, "number": 2, "name": "Salt", "aired": "2001-01-21", "runtime": 0},
            {"seasonNumber": -1, "number": 2}, {"number": 3},
        ]}),
        _ => json!([]),
    };
    Canned::json(200, &json!({ "data": record }))
}

/// Gives a new token each time, and takes only the second.
async fn service() -> FakeService {
    let given = AtomicUsize::new(0);
    let answer = move |asked: &Received| {
        if asked.path == "/login" {
            let turn = given.fetch_add(1, Ordering::Relaxed) + 1;
            return Canned::json(200, &json!({"data": {"token": format!("t{turn}")}}));
        }
        if asked.header("authorization") == "Bearer t2" {
            record(asked)
        } else {
            Canned::json(401, &json!({}))
        }
    };
    FakeService::start(answer).await.expect("a port")
}

fn client(service: &FakeService, key: &str) -> Tvdb {
    let places = (service.address(), service.address());
    Tvdb::at(places, Secret::new(key.to_owned()))
}

#[tokio::test]
async fn a_refused_session_is_begun_again_once() {
    let service = service().await;
    let tvdb = client(&service, "key");
    let series = tvdb.series(7).await.expect("a series");
    assert_eq!(series.names, [" Larkhollow ", "Lark", "Hollow"]);
    assert_eq!(
        (series.name.as_deref(), series.year),
        (Some("Larkhollow"), Some(2001))
    );
    assert_eq!(
        (series.status.as_deref(), series.runtime),
        (Some("Ended"), Some(44))
    );
    let paths: Vec<_> = service
        .received()
        .into_iter()
        .map(|asked| asked.path)
        .collect();
    let extended = "/series/7/extended";
    assert_eq!(paths, ["/login", extended, "/login", extended]);
    let episodes = tvdb.episodes(7).await;
    assert_eq!(
        (episodes.len(), episodes[0].number, episodes[0].runtime),
        (1, 2, None)
    );
    assert_eq!(tvdb.series(8).await, None);
}

#[tokio::test]
async fn without_a_key_or_a_session_it_has_nothing() {
    let service = FakeService::start(|_| Canned::json(400, &json!({})))
        .await
        .expect("a port");
    assert_eq!(client(&service, "").series(7).await, None);
    assert!(service.received().is_empty());
    let tvdb = client(&service, "key");
    assert_eq!(tvdb.series(7).await, None);
    assert_eq!(tvdb.series(7).await, None);
    // The second one didn't sign in again: it is too soon.
    assert_eq!(service.received().len(), 1);
}

#[test]
fn a_number_from_a_file_is_only_a_number() {
    assert_eq!(series_id("0081189"), Some(81189));
    for odd in ["", "0", "-1", "+1", "1/../2", "99999999999", "2147483648"] {
        assert_eq!(series_id(odd), None, "{odd}");
    }
}
