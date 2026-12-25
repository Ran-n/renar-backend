/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:03.410283
+ Revised: 	2026/12/25 18:28:59.709950
*/

use renar_model_titles::{
    Author, Edition, Kind, WorkPart, clean_isbn10, distinct_authors, distinct_genres,
    guessed_edition, in_order, is_open_library_id, likeness, mark_of, normal_isbn, own_service,
    title_key, without_spaces, without_year,
};
use serde_json::json;

use crate::same;

#[test]
fn isbns_are_read_as_python_reads_them() {
    same("isbns", |typed| {
        json!([normal_isbn(typed), clean_isbn10(typed)])
    });
}

#[test]
fn a_title_goes_by_the_key_python_gives_it() {
    same("keys", |title| json!(title_key(title)));
}

#[test]
fn an_id_of_open_library_says_what_it_names() {
    let parts = [WorkPart::Work, WorkPart::Author, WorkPart::Edition];
    same("library_ids", |id| {
        json!(parts.map(|part| is_open_library_id(id, part)))
    });
    // `ids.py` takes at most sixteen digits.
    let long = [16, 17].map(|count| format!("OL{}W", "1".repeat(count)));
    let fits = long.map(|id| is_open_library_id(&id, WorkPart::Work));
    assert_eq!(fits, [true, false]);
}

#[test]
fn a_kind_has_the_name_of_the_place_it_is_named_in() {
    assert_eq!(Kind::of_stored("tv_show"), Some(Kind::Series));
    assert_eq!(Kind::of_stored("series"), None);
    assert_eq!(
        (Kind::Series.name(), Kind::Series.stored()),
        ("series", "tv_show")
    );
    assert_eq!(
        (Kind::Film.at_tmdb(), Kind::Book.at_tmdb()),
        (Some("movie"), None)
    );
}

#[test]
fn the_apps_own_places_have_marks() {
    assert_eq!(mark_of(1_000_002, "Disc"), Some("disc"));
    assert_eq!(
        (mark_of(538, "PLEX"), mark_of(8, "Netflix")),
        (Some("plex"), None)
    );
    assert!(own_service(1_000_009).is_none());
}

fn edition(id: &str, language: &str, (year, pages): (i32, i32)) -> Edition {
    Edition {
        edition_id: id.to_owned(),
        work_id: None,
        isbn_13: None,
        isbn_10: None,
        page_count: (pages > 0).then_some(pages),
        publisher: None,
        publish_year: (year > 0).then_some(year),
        language: Some(language.to_owned()),
        cover_id: None,
    }
}

#[test]
fn the_newest_edition_in_the_readers_language_is_guessed() {
    let mut editions = vec![
        edition("OL1M", "eng", (2001, 300)),
        edition("OL2M", "glg", (1999, 310)),
        edition("OL3M", "glg", (2005, 0)),
        edition("OL4M", "rum", (2020, 320)),
        edition("OL5M", "glg", (1999, 330)),
    ];
    let guess = |editions: &[Edition], language| {
        guessed_edition(editions, language).map(|edition| edition.edition_id.clone())
    };
    assert_eq!(guess(&editions, Some("gl")).as_deref(), Some("OL2M"));
    editions[4].cover_id = Some(7);
    assert_eq!(guess(&editions, Some("gl")).as_deref(), Some("OL5M"));
    assert_eq!(guess(&editions, Some("es")).as_deref(), Some("OL1M"));
    assert_eq!(guess(&editions, None).as_deref(), Some("OL1M"));
    assert_eq!(guess(&editions[1..], Some("es")), None);
    let order: Vec<_> = in_order(editions, "gl")
        .into_iter()
        .map(|edition| edition.edition_id)
        .collect();
    assert_eq!(order, ["OL3M", "OL2M", "OL5M", "OL4M", "OL1M"]);
}

#[test]
fn a_name_is_kept_once_however_it_is_spaced() {
    let texts = |names: &[&str]| {
        names
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>()
    };
    let genres = distinct_genres(&texts(&[" Drama ", "", "Drama", "drama"]));
    assert_eq!(genres, ["Drama", "drama"]);
    let author = |name: &str, id: Option<&str>| Author {
        name: name.to_owned(),
        open_library_id: id.map(str::to_owned),
    };
    let authors = distinct_authors(&[
        author(" Ana \t B ", None),
        author("Ana B", None),
        author("Ana B", Some("OL1A")),
        author("Another name", Some("OL1A")),
        author("e\u{301}", None),
        author(" ", None),
    ]);
    let kept = [
        author("Ana B", None),
        author("Ana B", Some("OL1A")),
        author("é", None),
    ];
    assert_eq!(authors, kept);
}

#[test]
fn a_name_of_another_app_is_taken_apart_as_python_does() {
    same("years", |name| json!(without_year(name)));
    same("spaces", |name| json!(without_spaces(name)));
}

#[test]
fn two_names_are_as_alike_as_python_finds_them() {
    same("alike", |pair| {
        let (one, other) = pair.split_once('|').expect("a pair");
        json!(likeness(one, other))
    });
}
