/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 18:13:07.421035
+ Revised: 	2026/12/27 18:13:07.421035
*/

//! Looking for a title in a library.

use renar_platform_database::library::Listed;

use super::PEOPLE;
use crate::{done, made};

/// Three films in the first library and one in nobody's, two of them with a name in another
/// language.
const NAMED: &str = r#"INSERT INTO titles (id, media_type, title, original_title, created_at,
        updated_at)
    VALUES (1, 'film', 'The Harbour', NULL, now(), now()),
        (2, 'film', 'Tides', 'O porto vello', now(), now()),
        (3, 'film', 'Fog', NULL, now(), now()), (4, 'film', 'Rain', NULL, now(), now());
    INSERT INTO tmdb_cache (title_id, kind, season, language, payload, fetched_at)
    VALUES (1, 'details', -1, 'gl', '{"title": "O porto"}', now()),
        (4, 'details', -1, 'gl', '{"title": "Porto con chuvia"}', now()),
        (3, 'credits', -1, 'gl', '{"title": "Porto"}', now()),
        (3, 'details', -1, 'gl', '{"name": "100% brétema"}', now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
        created_at, updated_at)
    SELECT n, 1, n, 'completed', 0, false, now(), now() FROM generate_series(1, 3) n;"#;

#[tokio::test]
async fn a_search_finds_the_library_s_own_titles_by_any_of_their_names() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    schema.run(NAMED).await;
    let mut work = database.begin().await.expect("a transaction");
    for (text, expected) in [
        ("PORTO", vec![2, 1]),
        ("harb", vec![1]),
        ("0%", vec![3]),
        ("1_0", vec![]),
        ("chuvia", vec![]),
        ("", vec![3, 2, 1]),
    ] {
        let listed = Listed {
            user: 1,
            search: Some(text.to_owned()),
            ..Listed::default()
        };
        let found = work.listed_entries(&listed, (10, 0)).await.expect("a page");
        let found: Vec<i32> = found.iter().map(|entry| entry.id).collect();
        assert_eq!(found, expected, "{text}");
        let next = work.watch_next(&listed, (10, 0)).await.expect("a page");
        assert_eq!(next, expected, "{text}, to watch next");
    }
    drop(work);
    done((schema, database)).await;
}
