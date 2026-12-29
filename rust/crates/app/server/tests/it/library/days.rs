/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:21:26.080033
+ Revised: 	2026/12/29 18:33:55.434735
*/

//! When an episode is out for whoever watches it.

use chrono::{TimeDelta, Utc};

use super::{TITLES, read, token};
use crate::around::nobody;
use crate::running::Running;

/// An episode is out once its day has begun for whoever watches it, and no sooner.
#[tokio::test]
async fn an_episode_is_out_on_its_day_where_its_viewer_is() {
    let server = Running::beside(nobody(), TITLES).await;
    let series = r#"{"media_type": "tv_show", "title_id": 1, "status": "watching"}"#;
    let added = server.ask("POST /media", &token(1), series).await;
    let path = format!("/media/{}/episodes/1/3", read(&added.body)["id"]);
    let there = Utc::now() + TimeDelta::hours(14);
    for (days, offset, status) in [(0, "840", 200), (1, "840", 422), (30, "99999", 422)] {
        let day = (there + TimeDelta::days(days)).date_naive();
        let out = format!("UPDATE episodes SET air_date = '{day}' WHERE episode_number = 3");
        server.schema.run(&out).await;
        let body = r#"{"watched": true}"#;
        let call = format!("PUT {path}");
        let answer = server.ask_there(&call, (&token(1), offset), body).await;
        assert_eq!(answer.status, status, "{days} days on, {offset}");
        // One that is marked can be marked again, whatever its day is by then.
        let undo = server.ask(&call, &token(1), r#"{"watched": false}"#).await;
        assert_eq!(undo.status, 200);
    }
    server.stop().await.remove().await;
}

/// The third episode came out today where its viewer is, which may be tomorrow in UTC. The series ended.
#[tokio::test]
async fn a_series_is_finished_with_the_last_episode_out_where_its_viewer_is() {
    let there = (Utc::now() + TimeDelta::hours(14)).date_naive();
    let ended = format!(
        "{TITLES}UPDATE titles SET show_status = 'Ended';
        UPDATE episodes SET air_date = '{there}' WHERE episode_number = 3;"
    );
    let server = Running::beside(nobody(), &ended).await;
    let series = r#"{"media_type": "tv_show", "title_id": 1, "status": "watching"}"#;
    let added = server.ask("POST /media", &token(1), series).await;
    assert_eq!(added.status, 201);
    for (episode, is_last, status) in [
        (1, false, "watching"),
        (2, false, "watching"),
        (3, true, "completed"),
    ] {
        let call = format!("PUT /media/1/episodes/1/{episode}");
        let body = r#"{"watched": true}"#;
        let marked = server.ask_there(&call, (&token(1), "840"), body).await;
        let marked = read(&marked.body);
        assert_eq!(marked["season_completed"], is_last, "{episode}: {marked}");
        server.settled().await;
        let entry = server.ask("GET /media/1", &token(1), "").await;
        assert_eq!(read(&entry.body)["status"], status, "{episode}");
    }
    server.stop().await.remove().await;
}
