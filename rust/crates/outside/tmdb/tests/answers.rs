/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:04.643216
+ Revised: 	2026/12/28 04:21:24.774752
*/

//! The film catalogue's client, against a stand-in on this PC.

use renar_fake_service::{Canned, FakeService, Received};
use renar_outside_http::NoPicture;
use renar_outside_tmdb::{Tmdb, TmdbError};
use renar_platform_settings::Secret;
use serde_json::json;

fn answer(asked: &Received) -> Canned {
    match asked.path.as_str() {
        "/movie/1" => Canned::json(200, &json!({"id": 1})),
        path if path.starts_with("/heavy/") => {
            Canned::json(200, &json!({"text": "a".repeat(4 * 1024 * 1024)}))
        }
        "/list" => Canned::json(200, &json!([1])),
        "/broken" => Canned::new(200, "text/html", "<p>sorry</p>"),
        "/locked" => Canned::json(401, &json!({})),
        "/w500/a.jpg" => Canned::new(200, "image/jpeg", "bytes"),
        "/w500/closed.jpg" => Canned::json(403, &json!({})),
        _ => Canned::json(404, &json!({"status_code": 34})),
    }
}

async fn at(key: &str) -> (FakeService, Tmdb) {
    let service = FakeService::start(answer).await.expect("a port");
    let places = (service.address(), service.address());
    let tmdb = Tmdb::at(places, Secret::new(key.to_owned()));
    (service, tmdb)
}

#[tokio::test]
async fn an_answer_is_asked_for_once() {
    let (service, tmdb) = at("short").await;
    let get = |query: &'static [(&str, &str)]| tmdb.get("/movie/1", query);
    let first = get(&[("a", "1"), ("b", "2")]).await.expect("an answer");
    let again = get(&[("b", "2"), ("a", "1")]).await.expect("an answer");
    assert_eq!((first["id"].as_i64(), &first), (Some(1), &again));
    let asked = service.received();
    assert_eq!((asked.len(), asked[0].asked("api_key")), (1, "short"));
    get(&[]).await.expect("another query is another question");
    tmdb.get_anew("/movie/1", &[]).await.expect("an answer");
    assert_eq!(service.received().len(), 2);
}

#[tokio::test]
async fn heavy_answers_dont_all_stay_in_memory() {
    let (service, tmdb) = at("short").await;
    for number in 0..9 {
        let path = format!("/heavy/{number}");
        tmdb.get(&path, &[]).await.expect("an answer");
    }
    tmdb.get("/heavy/8", &[]).await.expect("it is kept");
    assert_eq!(service.received().len(), 9);
    tmdb.get("/heavy/0", &[]).await.expect("it made room");
    assert_eq!(service.received().len(), 1);
}

#[tokio::test]
async fn a_signed_key_goes_in_a_header() {
    let (service, tmdb) = at("eyJ.a.b").await;
    tmdb.get("/movie/1", &[]).await.expect("an answer");
    let asked = &service.received()[0];
    assert_eq!(asked.header("authorization"), "Bearer eyJ.a.b");
    assert_eq!(asked.asked("api_key"), "");
}

#[tokio::test]
async fn a_failure_is_told_apart_from_a_missing_title() {
    let (_service, tmdb) = at("short").await;
    for (path, why) in [
        ("/movie/2", TmdbError::NotFound),
        ("/list", TmdbError::Unavailable),
        ("/broken", TmdbError::Unavailable),
        ("/locked", TmdbError::Unavailable),
    ] {
        assert_eq!(tmdb.get(path, &[]).await, Err(why), "{path}");
    }
    let (service, unset) = at("").await;
    assert_eq!(
        unset.get("/movie/1", &[]).await,
        Err(TmdbError::NotConfigured)
    );
    assert!(service.received().is_empty());
}

#[tokio::test]
async fn a_picture_that_isnt_there_is_missing_and_one_refused_isnt() {
    let (_service, tmdb) = at("short").await;
    let picture = tmdb.picture("w500", "/a.jpg").await;
    assert_eq!(picture.as_deref(), Ok(b"bytes".as_slice()));
    assert_eq!(
        tmdb.picture("w500", "/b.jpg").await,
        Err(NoPicture::Missing)
    );
    assert_eq!(
        tmdb.picture("w500", "/closed.jpg").await,
        Err(NoPicture::Refused)
    );
    let nowhere = Tmdb::at(
        ("http://127.0.0.1:9", "http://127.0.0.1:9"),
        Secret::default(),
    );
    assert_eq!(
        nowhere.picture("w500", "/a.jpg").await,
        Err(NoPicture::NotReached)
    );
}
