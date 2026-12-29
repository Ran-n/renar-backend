/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:32:24.411249
+ Revised: 	2026/12/29 19:45:27.070858
*/

//! The page of the episodes that got out before their air date.

use super::accounts::{refused, went_to};
use super::browser::{Browser, server, text};

const PAGE: &str = "/admin/leaks";
/// Two series with one name and another, whose second episode waits and whose third is open.
const ROWS: &str = "INSERT INTO titles (id, media_type, title, year, created_at, updated_at)
    VALUES (1, 'tv_show', 'Larkhollow <i>', 2020, now(), now()), (2, 'tv_show', 'Twins', 1999, now(), now()),
        (3, 'tv_show', 'twins', NULL, now(), now()), (4, 'film', 'A film', 2020, now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
    VALUES (1, 1, 1, '2020-01-01', now()), (1, 1, 2, '2900-01-02', now()), (1, 1, 3, '2900-01-03', now()),
        (1, 1, 4, NULL, now()), (2, 1, 1, '2900-01-01', now());
    INSERT INTO episode_leaks (title_id, season, episode_number, first_seen_at, opened_at)
    VALUES (1, 1, 2, now(), NULL), (1, 1, 3, now(), now());";
const STATES: &str = "SELECT concat_ws(' ', title_id, season || 'x' || episode_number,
        opened_at IS NOT NULL, refused_at IS NOT NULL, decided_by IS NOT NULL)
    FROM episode_leaks ORDER BY title_id, season, episode_number";

#[tokio::test]
async fn a_leak_is_opened_closed_and_opened_again() {
    let server = server(ROWS).await;
    let browser = Browser::admin(&server).await;
    let shown = text(&browser.get(PAGE).await);
    assert!(shown.contains("Larkhollow &lt;i&gt; S01E02") && !shown.contains("Larkhollow <i>"));
    assert!(shown.contains("LEAKS_PROXY_URL isn&#x27;t set"), "{shown}");
    for (page, expected) in [
        ("/1/1/2/open", ["1 1x2 t f t", "1 1x3 t f f"]),
        ("/1/1/3/refuse", ["1 1x2 t f t", "1 1x3 t t t"]),
        ("/1/1/3/open", ["1 1x2 t f t", "1 1x3 t f t"]),
    ] {
        went_to(&browser.post(&format!("{PAGE}{page}"), "").await, PAGE);
        assert_eq!(server.schema.lines(STATES).await, expected, "{page}");
    }
    let none = browser.post(&format!("{PAGE}/1/1/4/refuse"), "").await;
    refused(&none, 404, "No such leak waits or is open");
    let shown = text(&browser.get(PAGE).await);
    assert!(shown.contains("Nothing waits") && shown.contains("seed_"));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn one_is_added_by_hand() {
    let server = server(ROWS).await;
    let browser = Browser::admin(&server).await;
    let add = format!("{PAGE}/add");
    for (form, status, why) in [
        ("series=none&season=1&episode=1", 404, "No series has this"),
        ("series=4&season=1&episode=1", 404, "No series has this"),
        (
            "series=TWINS&season=1&episode=1",
            409,
            "2 (Twins, 1999), 3 (twins, no year)",
        ),
        ("series=1&season=1&episode=9", 404, "no such episode"),
        ("series=1&season=1&episode=1", 422, "already aired"),
        ("series=1&season=x&episode=1", 422, "valid integer"),
    ] {
        let answer = browser.post(&add, form).await;
        let told = text(&answer);
        assert!(
            answer.status == status && told.contains(why),
            "{form}: {told}"
        );
    }
    for form in ["series=1&season=1&episode=4", "series=2&season=1&episode=1"] {
        went_to(&browser.post(&add, form).await, PAGE);
    }
    let expected = ["1 1x2 f f f", "1 1x3 t f f", "1 1x4 t f t", "2 1x1 t f t"];
    assert_eq!(server.schema.lines(STATES).await, expected);
    server.stop().await.remove().await;
}

/// What aired is no leak any more, whatever was decided about it.
#[tokio::test]
async fn what_aired_is_not_listed() {
    let server = server(ROWS).await;
    let browser = Browser::admin(&server).await;
    let today =
        "UPDATE episodes SET air_date = (now() AT TIME ZONE 'UTC')::date WHERE episode_number = ";
    for (number, gone, left) in [(2, "S01E02", "S01E03"), (3, "S01E03", "Nothing waits")] {
        server.schema.run(&format!("{today}{number}")).await;
        let shown = text(&browser.get(PAGE).await);
        assert!(!shown.contains(gone) && shown.contains(left), "{shown}");
    }
    server.stop().await.remove().await;
}

/// Some series are called like the number of another.
#[tokio::test]
async fn a_number_is_an_id_before_it_is_a_name() {
    let named = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (24, 'tv_show', '2', now(), now()), (25, 'tv_show', '1923', now(), now());
        INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        VALUES (25, 1, 1, '2900-01-01', now());";
    let server = server(&format!("{ROWS}{named}")).await;
    let browser = Browser::admin(&server).await;
    for series in ["2", "1923"] {
        let form = format!("series={series}&season=1&episode=1");
        went_to(&browser.post(&format!("{PAGE}/add"), &form).await, PAGE);
    }
    let expected = ["1 1x2 f f f", "1 1x3 t f f", "2 1x1 t f t", "25 1x1 t f t"];
    assert_eq!(server.schema.lines(STATES).await, expected);
    server.stop().await.remove().await;
}
