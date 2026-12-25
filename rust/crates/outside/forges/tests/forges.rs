/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:31:53.067422
+ Revised: 	2026/12/25 18:31:53.067422
*/

//! The forges, against stand-ins on this PC.

use renar_fake_service::{Canned, FakeService};
use renar_outside_forges::{Forges, NoRelease, version_numbers};
use serde_json::{Value, json};

fn github(tag: &str) -> Value {
    json!({
        "tag_name": tag, "html_url": "https://github.example.org/o/r/releases/1", "body": "notes",
        "assets": [
            {"name": "a.tar.gz", "browser_download_url": "https://github.example.org/a"},
            {"name": "x"}, {"name": "", "browser_download_url": "https://github.example.org/b"},
            {"name": "plain", "browser_download_url": "http://github.example.org/a"},
            {"name": "script", "browser_download_url": "javascript:alert(1)"}, "nothing",
        ],
    })
}

fn gitlab(tag: &str) -> Value {
    json!({
        "tag_name": tag, "description": "other notes",
        "_links": {"self": "javascript:alert(1)"},
        "assets": {"links": [
            {"name": "a.tar.gz", "url": "https://gitlab.example.org/u/a",
                "direct_asset_url": "https://gitlab.example.org/d/a"},
            {"name": "b.b3", "url": "https://gitlab.example.org/u/b"},
            {"url": "https://gitlab.example.org/nameless"},
        ]},
    })
}

async fn forge(answer: Canned) -> FakeService {
    let start = FakeService::start(move |_| answer.clone()).await;
    start.expect("a port")
}

fn feeds(forges: &[&FakeService]) -> Vec<String> {
    let feed = |forge: &&FakeService| format!("{}/latest", forge.address());
    forges.iter().map(feed).collect()
}

#[tokio::test]
async fn of_two_that_agree_the_first_one_tells() {
    let one = forge(Canned::json(200, &github("v0.10.0"))).await;
    let other = forge(Canned::json(200, &gitlab("v0.10.0"))).await;
    let release = Forges::default().latest(&feeds(&[&one, &other])).await;
    let release = release.expect("a release");
    assert_eq!((release.version(), &*release.notes), ("0.10.0", "notes"));
    assert_eq!(
        release.page_url,
        "https://github.example.org/o/r/releases/1"
    );
    let names: Vec<_> = release.files.iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["a.tar.gz"], "only a safe address with a name");
    assert_eq!(release.is_newer_than("0.9.9"), Some(true));
    assert_eq!(release.is_newer_than("0.10.0"), Some(false));
    assert_eq!(release.is_newer_than("unknown"), None);
    assert_eq!(one.received()[0].header("accept"), "application/json");
}

#[tokio::test]
async fn one_that_fails_lets_the_other_decide() {
    let broken = [
        Canned::json(503, &json!({})),
        Canned::json(200, &json!({"tag_name": 3})),
        Canned::json(200, &json!([])),
        Canned::new(200, "text/html", "<p>"),
    ];
    for answer in broken {
        let one = forge(answer).await;
        let other = forge(Canned::json(200, &gitlab("v2.0.0"))).await;
        let release = Forges::default().latest(&feeds(&[&one, &other])).await;
        let release = release.expect("the other one's");
        assert_eq!(
            (release.tag.as_str(), release.page_url.as_str()),
            ("v2.0.0", "")
        );
        assert_eq!(
            release.file("a.tar.gz"),
            Some("https://gitlab.example.org/d/a")
        );
        assert_eq!(release.file("b.b3"), Some("https://gitlab.example.org/u/b"));
        assert_eq!(release.files.len(), 2);
    }
}

#[tokio::test]
async fn nothing_is_offered_when_none_answers_or_they_disagree() {
    let one = forge(Canned::json(404, &json!({}))).await;
    let mut asked = feeds(&[&one]);
    asked.push("http://127.0.0.1:9/latest".to_owned());
    let none = Forges::default().latest(&asked).await.expect_err("nobody");
    let text = none.to_string();
    assert!(matches!(none, NoRelease::Unanswered(_)));
    assert!(
        text.contains("HTTP 404") && text.contains("127.0.0.1:9: "),
        "{text}"
    );
    let one = forge(Canned::json(200, &github("v1.0.0"))).await;
    let other = forge(Canned::json(200, &gitlab("v1.0.1"))).await;
    let split = Forges::default().latest(&feeds(&[&one, &other])).await;
    let split = split.expect_err("two answers");
    assert!(matches!(split, NoRelease::Disagreeing(_)));
    assert!(split.to_string().contains("says v1.0.1"));
}

#[tokio::test]
async fn long_notes_are_cut() {
    let mut long = github("v1.0.0");
    long["body"] = json!("\u{e9}".repeat(4001));
    let one = forge(Canned::json(200, &long)).await;
    let release = Forges::default().latest(&feeds(&[&one])).await;
    let notes = release.expect("a release").short_notes();
    assert_eq!(notes.chars().count(), 4002);
    assert!(notes.ends_with("\n\u{2026}"));
}

#[test]
fn a_version_is_numbers_with_dots() {
    assert_eq!(version_numbers(" v1.20.3 "), Some(vec![1, 20, 3]));
    for wrong in ["", "v", "1..2", "1.x", "\u{b2}.1", "+1.2", "1.2-rc1"] {
        assert_eq!(version_numbers(wrong), None, "{wrong:?}");
    }
}
