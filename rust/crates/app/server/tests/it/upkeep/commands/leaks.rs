/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:32:24.662820
+ Revised: 	2026/12/29 16:32:24.662820
*/

//! The commands about the episodes that got out before their air date.

use super::super::bench::Bench;
use super::{NOBODY_THERE, misused, refused, run, told};
use crate::around::nobody;

const ROWS: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'tv_show', 'The Amber Tide', now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        VALUES (1, 1, 1, '2020-01-01', now()), (1, 1, 2, '2900-01-02', now());";
const STATE: &str =
    "SELECT concat_ws(' ', opened_at IS NOT NULL, refused_at IS NOT NULL, decided_by)
    FROM episode_leaks";

#[tokio::test]
async fn a_leak_is_opened_listed_and_refused() {
    let bench = Bench::new(nobody(), ROWS).await;
    let none = Ok("No leak waits or is open.".to_owned());
    assert_eq!(run(&bench, "leak-list").await, none);
    let open = ["leak-open", "the amber tide", "1", "2"];
    let said = told(&bench.app, NOBODY_THERE, &open).await;
    assert_eq!(said, Ok("Title 1 S01E02 is open.".to_owned()));
    bench.has(STATE, &["t f"]).await;
    let list = run(&bench, "leak-list").await.expect("a list");
    assert!(
        list.starts_with("open  1 S01E02  The Amber Tide  airs 2900-01-02  first seen "),
        "{list}"
    );
    let said = run(&bench, "leak-refuse 1 1 2").await;
    assert_eq!(said, Ok("Title 1 S01E02 is refused.".to_owned()));
    bench.has(STATE, &["t t"]).await;
    // The operator may change their mind, and the server by itself doesn't.
    assert!(run(&bench, "leak-open 1 1 2").await.is_ok());
    bench.has(STATE, &["t f"]).await;
    bench.end().await;
}

#[tokio::test]
async fn what_cant_be_is_refused() {
    let bench = Bench::new(nobody(), ROWS).await;
    for (line, why) in [
        ("leak-open 9 1 2", "No series has this number or name"),
        ("leak-open 1 1 9", "That series has no such episode"),
        ("leak-open 1 1 1", "That episode has already aired"),
        ("leak-refuse 1 1 2", "No such leak waits or is open"),
    ] {
        assert_eq!(run(&bench, line).await, refused(why), "{line}");
    }
    misused(&bench, &["leak-open 1 1", "leak-open 1 1 x", "leak-list x"]).await;
    bench.has(STATE, &[]).await;
    bench.end().await;
}
