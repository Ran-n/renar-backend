/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.336269
+ Revised: 	2026/12/28 08:29:11.547318
*/

//! Pictures: those in the archive, and those chosen at the film catalogue.

use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};

use image::{DynamicImage, ImageFormat, RgbImage};
use renar_fake_service::{Canned, FakeService};
use serde_json::{Value, json};

use super::{FULL, PLAIN, import, renar_with, server};
use crate::around::catalogues;
use crate::running::Running;

/// The seed has two pictures of its own.
const SEEDED: &str = "SELECT setval('images_id_seq', 10);";

const CHOSEN: &str = "https://image.tmdb.org/t/p/w500/alt1.jpg";
const HUNG: &str =
    "SELECT (SELECT count(*) FROM media_items WHERE custom_poster_image_id IS NOT NULL)
    || ' ' || (SELECT count(*) FROM media_items WHERE custom_backdrop_image_id IS NOT NULL)
    || ' ' || (SELECT count(*) FROM episode_custom_stills)";

fn jpeg(shade: u8) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    let picture = RgbImage::from_pixel(20, 30, image::Rgb([shade, 30, 30]));
    let written = DynamicImage::from(picture).write_to(&mut bytes, ImageFormat::Jpeg);
    written.expect("a picture");
    bytes.into_inner()
}

fn file(letter: char) -> String {
    format!("images/{}.jpg", letter.to_string().repeat(64))
}

fn heat(fields: &Value) -> Value {
    let mut row = json!({"source": "films", "ref": null, "title": "Heat", "status": "watching"});
    let fields = fields.as_object().expect("fields").clone();
    row.as_object_mut().expect("a row").extend(fields);
    row
}

#[tokio::test]
async fn the_pictures_of_an_archive_are_hung_up_where_their_owner_may_have_them() {
    let server = server(SEEDED).await;
    let (one, other) = (file('a'), file('b'));
    let stills = json!([{"season": 1, "episode": 1, "image": one},
        {"season": 1, "episode": 1, "image": other}, {"season": -1, "episode": 1, "image": one},
        {"season": 1, "episode": "2", "image": one}, {"season": 1, "episode": 3, "image": null}, 7]);
    let parts = json!({
        "profile": {"avatar": one, "background": one},
        "library": [heat(&json!({"poster": one, "backdrop": other, "episode_stills": stills})),
            {"source": "series", "ref": "9", "title": "Dark", "status": "watching",
                "episode_stills": stills}],
    });
    let (red, dark) = (jpeg(200), jpeg(1));
    let archive = renar_with(&parts, &[(one.as_str(), red.as_slice()), (&other, &dark)]);
    let done = import(&server, PLAIN, &archive).await;
    assert_eq!(
        (&done["pictures"], &done["pictures_skipped"]),
        (&json!(1), &json!(5))
    );
    // The other account is premium, and has an avatar and a background already.
    let done = import(&server, FULL, &archive).await;
    assert_eq!(
        (&done["pictures"], &done["pictures_skipped"]),
        (&json!(3), &Value::Null)
    );
    let schema = server.stop().await;
    assert_eq!(schema.lines(HUNG).await, ["1 1 1"]);
    let own = "SELECT (avatar_id IS NOT NULL) || ' ' || (background_id IS NOT NULL) FROM users
        WHERE id = 1";
    assert_eq!(schema.lines(own).await, ["true false"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_picture_that_isnt_there_or_isnt_one_costs_only_itself() {
    let server = server("").await;
    let (one, other) = (file('a'), file('b'));
    let parts = json!({"library": [heat(&json!({"poster": one, "backdrop": other}))]});
    let archive = renar_with(&parts, &[(&one, b"no picture")]);
    let done = import(&server, FULL, &archive).await;
    assert_eq!(done, json!({"library_entries": 1, "pictures_skipped": 2}));
    // A picture, but with more behind it than is ever read into memory.
    let huge = [jpeg(9), vec![0; 11 * 1024 * 1024]].concat();
    let done = import(&server, FULL, &renar_with(&parts, &[(&one, &huge)])).await;
    assert_eq!(done, json!({"library_skipped": 1, "pictures_skipped": 2}));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_chosen_picture_is_fetched_again_and_nothing_else_ever_is() {
    let films = FakeService::start(|asked| match asked.path.as_str() {
        "/w500/alt1.jpg" => Canned::new(200, "image/jpeg", jpeg(200)),
        _ => Canned::json(404, &json!({})),
    });
    let films = films.await.expect("a service");
    let outside = catalogues((films.address(), "http://127.0.0.1:9"));
    let server = Running::beside(outside, SEEDED).await;
    let odd = [
        json!("https://evil.example/t/p/w500/alt1.jpg"),
        json!("https://image.tmdb.org/t/p/w500/../../secret.jpg"),
        json!("file:///etc/passwd"),
        json!("images/../library.json"),
        json!("library.json"),
        json!(7),
        json!([file('a')]),
    ];
    for odd in odd {
        let parts = json!({"library": [heat(&json!({"poster": odd}))]});
        let done = import(&server, FULL, &renar_with(&parts, &[])).await;
        assert_eq!(done["pictures_skipped"], json!(1), "{odd}");
    }
    let fetched = films
        .received()
        .into_iter()
        .filter(|one| one.path.contains(".jpg"));
    assert_eq!(fetched.count(), 0);
    let lost = "https://image.tmdb.org/t/p/w780/gone.jpg";
    let parts = json!({"library": [heat(&json!({"poster": CHOSEN, "backdrop": lost}))]});
    let done = import(&server, FULL, &renar_with(&parts, &[])).await;
    assert_eq!(
        (&done["pictures"], &done["pictures_skipped"]),
        (&json!(1), &json!(1))
    );
    let schema = server.stop().await;
    let from =
        "SELECT source_url FROM images JOIN media_items ON custom_poster_image_id = images.id";
    assert_eq!(schema.lines(from).await, [CHOSEN]);
    schema.remove().await;
}

/// Once the catalogue can't be reached it isn't asked for the rest.
#[tokio::test]
async fn a_silent_catalogue_is_not_asked_for_every_picture() {
    let server = server("").await;
    let row = |number: usize| {
        let poster = format!("https://image.tmdb.org/t/p/w500/alt{number}.jpg");
        json!({"source": "films", "title": format!("Film {number}"), "status": "watching",
            "poster": poster})
    };
    let rows: Vec<Value> = (0..200).map(row).collect();
    let done = import(&server, FULL, &renar_with(&json!({"library": rows}), &[])).await;
    assert_eq!(
        done,
        json!({"library_entries": 200, "pictures_skipped": 200})
    );
    server.stop().await.remove().await;
}

fn poster(name: &str) -> String {
    format!("https://image.tmdb.org/t/p/w500/{name}.jpg")
}

/// A film for each of these posters.
fn films_with(posters: &[String]) -> Vec<u8> {
    let row = |poster: &String| {
        json!({"source": "films", "title": format!("Film {poster}"), "status": "watching",
            "poster": poster})
    };
    let rows: Vec<Value> = posters.iter().map(row).collect();
    renar_with(&json!({ "library": rows }), &[])
}

/// One picture fails for good and another at first; the rest are fetched all the same.
#[tokio::test]
async fn a_picture_that_fails_doesnt_end_the_others() {
    let tries = AtomicUsize::new(0);
    let films = FakeService::start(move |asked| match asked.path.as_str() {
        "/w500/bad.jpg" => Canned::json(500, &json!({})),
        "/w500/late.jpg" if tries.fetch_add(1, Ordering::Relaxed) == 0 => {
            Canned::json(503, &json!({}))
        }
        path if path.starts_with("/w500/") => Canned::new(200, "image/jpeg", jpeg(200)),
        _ => Canned::json(404, &json!({})),
    });
    let films = films.await.expect("a service");
    let outside = catalogues((films.address(), "http://127.0.0.1:9"));
    let server = Running::beside(outside, SEEDED).await;
    let mut names = vec!["bad".to_owned(), "late".to_owned()];
    names.extend((0..10).map(|number| format!("alt{number}")));
    let posters: Vec<String> = names.iter().map(|name| poster(name)).collect();
    let done = import(&server, FULL, &films_with(&posters)).await;
    assert_eq!(
        (&done["pictures"], &done["pictures_skipped"]),
        (&json!(11), &json!(1))
    );
    server.stop().await.remove().await;
}

/// It answers every question, but none of its pictures come: the import doesn't wait for each.
#[tokio::test]
async fn pictures_that_all_fail_are_given_up_soon() {
    let films = FakeService::start(|asked| match asked.path.as_str() {
        path if path.starts_with("/w500/") => Canned::json(500, &json!({})),
        _ => Canned::json(404, &json!({})),
    });
    let films = films.await.expect("a service");
    let outside = catalogues((films.address(), "http://127.0.0.1:9"));
    let server = Running::beside(outside, SEEDED).await;
    let posters: Vec<String> = (0..40).map(|number| poster(&number.to_string())).collect();
    let done = import(&server, FULL, &films_with(&posters)).await;
    assert_eq!(done["pictures_skipped"], json!(40));
    let asked = films.received().into_iter();
    let mut asked: Vec<String> = asked.map(|one| one.path).collect();
    asked.retain(|path| path.starts_with("/w500/"));
    asked.sort_unstable();
    asked.dedup();
    assert_eq!(asked.len(), 4, "those asked for at once: {asked:?}");
    server.stop().await.remove().await;
}
