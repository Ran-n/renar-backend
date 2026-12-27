/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:04.357775
+ Revised: 	2026/12/27 02:03:32.272916
*/

//! The book catalogue's client, against a stand-in on this PC.

use renar_fake_service::{Canned, FakeService, Received};
use renar_model_titles::Author;
use renar_outside_http::NoPicture;
use renar_outside_open_library::{CoverSize, OpenLibrary, OpenLibraryError, Period};
use serde_json::{Value, json};

fn found() -> Value {
    json!({"key": "/works/OL1W", "title": " The Amber Tide ", "author_name": ["Ana", " ", "Bea"],
        "author_key": ["OL1A", "OL2A", "nonsense"], "first_publish_year": 1978, "cover_i": -1,
        "number_of_pages_median": 0})
}

fn edition() -> Value {
    json!({"key": "/books/OL1M", "isbn_13": ["978-1-000000-01-7", 5], "isbn_10": ["0-306-40615-2"],
        "number_of_pages": 336, "publishers": [" ", "Fixture Press"], "publish_date": "March 3, 1999 (1st)",
        "languages": [{"key": "/languages/glg"}], "covers": [-1, 7], "works": [{"key": "/works/OL1W"}]})
}

fn answer(asked: &Received) -> Canned {
    let body = match (asked.path.as_str(), asked.asked("q")) {
        ("/search.json", "nothing") => json!({"numFound": 0}),
        ("/search.json", "key:/works/OL3W") => json!({"docs": [found()]}),
        ("/search.json", _) => json!({"docs": [found(), {"title": "no id"}, 5]}),
        ("/trending/yearly.json", _) => json!({"works": [found()]}),
        ("/works/OL1W.json", _) => {
            json!({"title": "x", "description": {"value": " A town. "}, "subjects": ["Sea", " ", 3]})
        }
        ("/works/OL2W.json", _) => {
            json!({"type": {"key": "/type/redirect"}, "location": "/works/OL1W"})
        }
        ("/works/OL3W.json", _) => json!({"title": " ", "covers": [9]}),
        ("/works/OL1W/editions.json", _) => json!({"entries": [edition(), {"key": "/books/none"}]}),
        ("/isbn/9781000000016.json", _) => {
            return Canned::json(302, &json!({})).with("location", "/books/OL1M.json");
        }
        ("/books/OL1M.json", _) => edition(),
        ("/7-M.jpg", _) => return Canned::new(200, "image/jpeg", "bytes"),
        ("/8-L.jpg", _) => return Canned::json(403, &json!({})),
        _ => return Canned::json(404, &json!({})),
    };
    Canned::json(200, &body)
}

async fn library() -> (FakeService, OpenLibrary) {
    let service = FakeService::start(answer).await.expect("a port");
    let places = (service.address(), service.address());
    let library = OpenLibrary::at(places, "Renar/test".to_owned());
    (service, library)
}

#[tokio::test]
async fn a_book_is_read_from_its_record_and_from_a_search_for_it() {
    let (service, library) = library().await;
    let books = library.search("amber", "gl").await.expect("an answer");
    assert_eq!(books.len(), 1);
    let author = |name: &str, id: Option<&str>| Author {
        name: name.to_owned(),
        open_library_id: id.map(str::to_owned),
    };
    let book = &books[0];
    assert_eq!(
        (book.title.as_str(), book.year),
        ("The Amber Tide", Some(1978))
    );
    assert_eq!(
        book.authors,
        [author("Ana", Some("OL1A")), author("Bea", None)]
    );
    assert_eq!((book.page_count, book.cover_id), (None, None));
    let asked = &service.received()[0];
    assert_eq!(
        (asked.asked("lang"), asked.header("user-agent")),
        ("gl", "Renar/test")
    );
    assert_eq!(
        library
            .trending(Period::Year)
            .await
            .expect("an answer")
            .len(),
        1
    );
}

#[tokio::test]
async fn a_work_that_was_joined_to_another_answers_as_that_one() {
    let (_service, library) = library().await;
    let moved = library
        .work("OL2W", "en")
        .await
        .expect("the work it is now");
    assert_eq!(
        (moved.work_id.as_str(), moved.overview.as_deref()),
        ("OL1W", Some("A town."))
    );
    assert_eq!(moved.genres, ["Sea"]);
    let bare = library
        .work("OL3W", "en")
        .await
        .expect("a work the search doesn't find");
    assert_eq!(
        (bare.title.as_str(), bare.cover_id, bare.year),
        ("OL3W", Some(9), None)
    );
}

#[tokio::test]
async fn an_edition_is_read_and_an_isbn_leads_to_it() {
    let (service, library) = library().await;
    let editions = library.editions("OL1W").await.expect("an answer");
    let isbn = library
        .edition_by_isbn("9781000000016")
        .await
        .expect("an edition");
    assert_eq!(editions.as_slice(), std::slice::from_ref(&isbn));
    // The one of thirteen has a wrong last digit, so the one of ten counts.
    assert_eq!(isbn.isbn_13.as_deref(), Some("9780306406157"));
    assert_eq!(isbn.isbn_10.as_deref(), Some("0306406152"));
    assert_eq!((isbn.publish_year, isbn.cover_id), (Some(1999), Some(7)));
    assert_eq!(
        (isbn.publisher.as_deref(), isbn.language.as_deref()),
        (Some("Fixture Press"), Some("glg"))
    );
    assert_eq!(isbn.work_id.as_deref(), Some("OL1W"));
    assert!(!service.received().is_empty());
    library.editions("OL1W").await.expect("the ones kept");
    assert!(service.received().is_empty());
}

#[tokio::test]
async fn a_broken_answer_isnt_an_empty_one() {
    let (_service, library) = library().await;
    let unavailable = Err(OpenLibraryError::Unavailable);
    assert_eq!(library.search("nothing", "en").await, unavailable);
    assert_eq!(
        library.trending(Period::Day).await,
        Err(OpenLibraryError::NotFound)
    );
    assert_eq!(
        library.work("OL9W", "en").await,
        Err(OpenLibraryError::NotFound)
    );
    assert_eq!(
        library.cover(7, CoverSize::Medium).await.as_deref(),
        Ok(b"bytes".as_slice())
    );
    assert_eq!(
        library.cover(8, CoverSize::Large).await,
        Err(NoPicture::Refused)
    );
    assert_eq!(
        library.cover(9, CoverSize::Large).await,
        Err(NoPicture::Missing)
    );
}

#[tokio::test]
async fn a_list_fetched_ahead_is_at_hand_and_a_failure_leaves_the_kept_one() {
    let (service, library) = library().await;
    let ahead = library.renew_trending(Period::Year).await;
    assert_eq!(ahead, Ok(()));
    assert_eq!(service.received().len(), 1);
    let books = library.trending(Period::Year).await.expect("the kept list");
    assert_eq!((books.len(), service.received().len()), (1, 0));
    library
        .renew_trending(Period::Year)
        .await
        .expect("a new list");
    assert_eq!(service.received().len(), 1, "it asks again");
    drop(service);
    let gone = library.renew_trending(Period::Year).await;
    assert_eq!(gone, Err(OpenLibraryError::Unavailable));
    assert_eq!(library.trending(Period::Year).await, Ok(books));
}
