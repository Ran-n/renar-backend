/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:05.760940
+ Revised: 	2026/12/25 16:38:46.403807
*/

//! Wikidata's client, against a stand-in on this PC.

use renar_fake_service::{Canned, FakeService, Received};
use renar_model_titles::{Closeness, Kind};
use renar_outside_wikidata::{Wikidata, WikidataUnavailable, is_item};
use serde_json::{Value, json};

fn cell(value: &str) -> Value {
    json!({ "type": "literal", "value": value })
}

fn answer(asked: &Received) -> Canned {
    let query = asked.asked("query");
    let rows = if query.contains(r#"wdt:P648 "OL1W""#) {
        json!([
            {"movie": cell("12"), "match": cell("whole")}, {"movie": cell("12"), "match": cell("direct")},
            {"tv": cell("12"), "match": cell("part")}, {"movie": cell("+7"), "match": cell("direct")},
            {"movie": cell("13"), "match": cell("near")}, 5,
        ])
    } else if query.contains("wd:Q42 wdt:P144 ?book") {
        json!([{"work": cell("OL1W"), "match": cell("part")}, {"work": cell("OL0W"), "match": cell("part")}])
    } else if query.contains("wd:Q200") {
        let rows =
            (1..=200).map(|id| json!({"work": cell(&format!("OL{id}W")), "match": cell("direct")}));
        rows.collect()
    } else {
        return Canned::json(200, &json!({"results": 5}));
    };
    Canned::json(200, &json!({"results": {"bindings": rows}}))
}

async fn wikidata() -> (FakeService, Wikidata) {
    let service = FakeService::start(answer).await.expect("a port");
    let wikidata = Wikidata::at(service.address(), "Renar/test".to_owned());
    (service, wikidata)
}

#[tokio::test]
async fn each_title_is_named_once_by_its_closest_link() {
    let (service, wikidata) = wikidata().await;
    let links = wikidata.screens_of_book("OL1W").await.expect("an answer");
    let expected = [
        ((Kind::Film, 12), Closeness::Direct),
        ((Kind::Series, 12), Closeness::Part),
    ];
    assert_eq!(
        (links.found.as_slice(), links.is_cut),
        (expected.as_slice(), false)
    );
    wikidata
        .screens_of_book("OL1W")
        .await
        .expect("the one kept");
    assert_eq!(service.received().len(), 1);
    let books = wikidata.books_of_screen("Q42").await.expect("an answer");
    assert_eq!(books.found, [("OL1W".to_owned(), Closeness::Part)]);
}

#[tokio::test]
async fn a_full_answer_is_a_cut_one_and_a_broken_one_an_outage() {
    let (_service, wikidata) = wikidata().await;
    assert!(
        wikidata
            .books_of_screen("Q200")
            .await
            .expect("an answer")
            .is_cut
    );
    assert_eq!(
        wikidata.books_of_screen("Q7").await,
        Err(WikidataUnavailable)
    );
}

#[tokio::test]
async fn only_an_id_gets_into_a_question() {
    let (service, wikidata) = wikidata().await;
    let injected = "OL1W\" . ?a ?b ?c . #";
    assert_eq!(
        wikidata.screens_of_book(injected).await,
        Err(WikidataUnavailable)
    );
    assert_eq!(
        wikidata.books_of_screen("Q1 . ?a").await,
        Err(WikidataUnavailable)
    );
    assert!(service.received().is_empty());
    assert!(is_item("Q1") && !is_item("Q0") && !is_item("P1"));
}
