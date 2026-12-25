/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:03.256444
+ Revised: 	2026/12/25 16:38:38.701421
*/

use renar_model_titles::{Facts, Kind, NextEpisode, credited, fields};
use serde_json::{Map, Value, json};

fn read(kind: Kind, details: &Value) -> Facts {
    Facts::read(kind, details.as_object().expect("an object"))
}

#[test]
fn a_films_facts_are_kept() {
    let details = json!({
        "overview": " About the sea. ", "tagline": "", "original_title": "A marea",
        "external_ids": {"imdb_id": "tt0000001", "wikidata_id": "Q1", "tvdb_id": 0},
        "poster_path": "/a.jpg", "backdrop_path": "", "vote_count": 12,
        "genres": [{"name": "Drama"}, {"name": " "}, 7], "release_date": "2001-03-04",
        "runtime": 101, "original_language": "gl",
        "production_countries": [{"iso_3166_1": "es"}, {"iso_3166_1": "ESP"}, {"iso_3166_1": "ES"}],
        "production_companies": [{"id": 1, "name": " One "}, {"id": 1, "name": "Two"}, {"id": 2, "name": ""},
            {"id": true, "name": "Three"}, {"id": 4}],
        "status": "Released", "number_of_episodes": 5,
    });
    let facts = read(Kind::Film, &details);
    let expected = Facts {
        overview: Some("About the sea.".to_owned()),
        original_title: Some("A marea".to_owned()),
        imdb_id: Some("tt0000001".to_owned()),
        wikidata_id: Some("Q1".to_owned()),
        poster_url: Some("https://image.tmdb.org/t/p/w500/a.jpg".to_owned()),
        votes: Some(12),
        genres: vec!["Drama".to_owned()],
        year: Some(2001),
        runtime: Some(101),
        release_date: chrono::NaiveDate::from_ymd_opt(2001, 3, 4),
        language: Some("gl".to_owned()),
        countries: vec!["ES".to_owned()],
        companies: vec![(1, "One".to_owned()), (2, "?".to_owned())],
        ..Facts::default()
    };
    assert_eq!(facts, expected);
}

#[test]
fn a_series_has_episodes_and_a_next_one() {
    let details = json!({
        "original_name": "Larkhollow", "first_air_date": "2001-13-04", "episode_run_time": [44, 45, 0, "x"],
        "number_of_episodes": 0, "number_of_seasons": 501, "status": "Returning Series",
        "origin_country": ["pt", 5, "P1"], "networks": [{"id": 9, "name": "Nine"}],
        "next_episode_to_air": {"air_date": "2030-01-02", "season_number": 2, "episode_number": 3, "name": "Next"},
    });
    let facts = read(Kind::Series, &details);
    // The mean of 44 and 45 is halfway, which Python rounds to the even one.
    assert_eq!((facts.runtime, facts.year), (Some(44), None));
    assert_eq!(
        (facts.countries, facts.networks.len()),
        (vec!["PT".to_owned()], 1)
    );
    let show = facts.show.expect("a series");
    assert_eq!((show.total_episodes, show.total_seasons), (None, None));
    assert_eq!(show.status.as_deref(), Some("Returning Series"));
    let next = NextEpisode {
        air_date: chrono::NaiveDate::from_ymd_opt(2030, 1, 2),
        season: Some(2),
        number: Some(3),
        name: Some("Next".to_owned()),
    };
    assert_eq!(show.next, next);
}

#[test]
fn an_answer_of_the_wrong_shape_has_no_facts() {
    let odd = json!({"overview": 5, "genres": "x", "external_ids": [], "episode_run_time": 3, "networks": {}});
    let facts = read(Kind::Series, &odd);
    assert_eq!(
        (facts.overview, facts.genres.len(), facts.runtime),
        (None, 0, None)
    );
    assert_eq!(fields::count(Some(&json!(2_147_483_648_i64))), None);
    assert_eq!(fields::minutes(Some(&json!(0.4))), None);
    assert_eq!(fields::minutes(Some(&json!(62.5))), Some(62));
}

#[test]
fn someone_is_credited_once_and_only_with_a_name() {
    let cast = json!([
        {"id": 1, "name": "Ana", "character": " Sea "}, {"id": 1, "name": "Ana", "character": "Other"},
        {"id": 2, "name": " "}, {"id": "3", "name": "Bea"}, {"id": 4, "name": "Cai", "profile_path": "/c.jpg"},
    ]);
    let cast: Vec<&Map<String, Value>> = fields::objects(Some(&cast)).collect();
    let people = credited(cast.iter().copied(), 20);
    let named: Vec<_> = people
        .iter()
        .map(|one| (one.tmdb_id, one.name.as_str()))
        .collect();
    assert_eq!(named, [(1, "Ana"), (4, "Cai")]);
    assert_eq!(people[0].character.as_deref(), Some("Sea"));
    assert_eq!(credited(cast, 1).len(), 1);
}
