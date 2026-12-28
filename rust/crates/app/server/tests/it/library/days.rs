/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:21:26.080033
+ Revised: 	2026/12/28 04:21:26.080033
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
        let request = format!(
            "PUT {path} HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\nAuthorization: Bearer \
             {}\r\nX-UTC-Offset: {offset}\r\nContent-Type: application/json\r\nContent-Length: \
             {}\r\n\r\n{body}",
            token(1),
            body.len()
        );
        let answer = server.send(request.as_bytes()).await;
        assert_eq!(answer.status, status, "{days} days on, {offset}");
    }
    server.stop().await.remove().await;
}
