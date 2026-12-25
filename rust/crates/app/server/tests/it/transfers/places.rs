/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.367260
+ Revised: 	2026/12/25 19:45:13.800052
*/

//! Where something was watched: services are everyone's, so a file only names them by number.

use renar_fake_service::{Canned, FakeService};
use serde_json::{Value, json};

use super::{PLAIN, import, renar, server};
use crate::around::catalogues;
use crate::running::Running;

const LISTED: i32 = 8802;
const UNLISTED: i32 = 8803;
/// One of Renar's own, which no catalogue has.
const OWN: i32 = 1_000_005;
const PLACES: &str = "SELECT concat_ws('|', coalesce(screen::text, '-'), provider_id)
    FROM episode_watches ORDER BY episode";

/// Five episodes, watched at each service, on a screen nobody knows, and at a service that is no
/// number.
fn file() -> Vec<u8> {
    let places = [
        json!({"screen": "tv", "provider_id": LISTED, "provider_name": "From the file"}),
        json!({"screen": "tv", "provider_id": UNLISTED, "provider_name": "Nobody lists me"}),
        json!({"screen": "moon", "provider_id": OWN}),
        json!({"screen": "cinema"}),
        json!({"screen": "phone", "provider_id": "one"}),
    ];
    let watches = places.into_iter().zip(1..).map(|(mut watch, episode)| {
        watch["season"] = json!(1);
        watch["episode"] = json!(episode);
        watch["watched_at"] = json!("2016-05-05T10:00:00+00:00");
        watch
    });
    let watches: Vec<Value> = watches.collect();
    renar(
        &json!({"library": [{"source": "series", "ref": "555", "title": "Dark",
        "status": "watching", "episode_watches": watches}]}),
    )
}

#[tokio::test]
async fn a_service_is_added_under_the_catalogues_name_and_only_if_it_lists_it() {
    let catalogue = FakeService::start(|asked| match asked.path.as_str() {
        "/watch/providers/movie" | "/watch/providers/tv" => {
            let listed = json!({"provider_id": LISTED, "provider_name": "Listed",
                "logo_path": "/l.png", "display_priority": 1});
            Canned::json(200, &json!({"results": [listed]}))
        }
        _ => Canned::json(404, &json!({})),
    });
    let catalogue = catalogue.await.expect("a service");
    let outside = catalogues((catalogue.address(), "http://127.0.0.1:9"));
    let server = Running::beside(outside, "").await;
    import(&server, PLAIN, &file()).await;
    let schema = server.stop().await;
    let own = format!("-|{OWN}");
    let places = ["tv|8802", "tv", own.as_str(), "cinema", "phone"];
    assert_eq!(schema.lines(PLACES).await, places);
    let named = format!("SELECT name FROM streaming_providers WHERE id IN ({LISTED}, {UNLISTED})");
    assert_eq!(schema.lines(&named).await, ["Listed"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_silent_catalogue_costs_the_service_and_not_the_watch() {
    let server = server("").await;
    import(&server, PLAIN, &file()).await;
    let schema = server.stop().await;
    let own = format!("-|{OWN}");
    let places = ["tv", "tv", own.as_str(), "cinema", "phone"];
    assert_eq!(schema.lines(PLACES).await, places);
    schema.remove().await;
}
