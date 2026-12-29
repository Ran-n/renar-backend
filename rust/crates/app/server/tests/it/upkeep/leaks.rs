/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:32:24.557896
+ Revised: 	2026/12/29 19:45:27.145071
*/

//! Looking for episodes that got out before their air date, from stand-ins behind a stand-in of the proxy.

use std::time::Duration;

use renar_api_shared::{Outside, load_chosen_tasks};
use renar_fake_service::{Canned, FakeProxy, FakeService, Received};
use renar_outside_leaks::{Leaks, NotSetUp};
use renar_platform_settings::{LeakSettings, Secret};
use renar_upkeep::tasks;
use serde_json::{Value, json};

use super::bench::{Bench, Catalogue};
use crate::around::{catalogues, nobody};
use crate::panel::heard::Heard;

/// Ana shows leaks and follows series 1 and 2, of which the second is dropped. Bea follows the third without
/// showing them. Series 1 has episodes that air tomorrow, in 3, 4, 5 and 70 days, and a special.
const ROWS: &str = "UPDATE users SET shows_leaks = true WHERE id = 1;
    INSERT INTO titles (id, media_type, title, imdb_id, created_at, updated_at)
    SELECT n, 'tv_show', 'Larkhollow ' || n, 'tt000000' || n, now(), now() FROM generate_series(1, 3) AS n;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at)
    VALUES (1, 1, 1, 'watching', 0, false, now(), now()), (2, 1, 2, 'dropped', 0, false, now(), now()),
        (3, 2, 3, 'watching', 0, false, now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
    SELECT t, s, e, (now() AT TIME ZONE 'UTC')::date + days, now() FROM generate_series(1, 3) AS t,
        (VALUES (1, 1, 1), (1, 2, 3), (1, 3, 4), (1, 4, 5), (1, 5, 70), (0, 1, 3)) AS one (s, e, days);";
const LEAKS: &str = "SELECT concat_ws(' ', title_id, season || 'x' || episode_number,
        CASE WHEN refused_at IS NOT NULL THEN 'refused' WHEN opened_at IS NOT NULL THEN 'open'
            ELSE 'waiting' END, decided_by IS NULL)
    FROM episode_leaks ORDER BY title_id, season, episode_number";

/// Two uploaders have the second episode, one the third, and nobody the fourth.
fn uploads(_: &Received) -> Canned {
    let at = chrono::Utc::now().to_rfc3339();
    let one = |episode: i32, by: i32| {
        json!({"attributes": {"upload_date": at, "release": "Hidden.Name",
            "uploader": {"uploader_id": by, "name": "hidden-person"},
            "feature_details": {"season_number": 1, "episode_number": episode}}})
    };
    let data = [
        one(1, 7),
        one(1, 8),
        one(2, 7),
        one(2, 8),
        one(3, 7),
        one(5, 7),
        one(5, 8),
    ];
    Canned::json(200, &json!({"total_pages": 1, "data": data}))
}

struct Around {
    service: FakeService,
    proxy: FakeProxy,
}

impl Around {
    async fn new(answer: impl Fn(&Received) -> Canned + Send + Sync + 'static) -> Self {
        let service = FakeService::start(answer).await.expect("a port");
        let leads = [("subtitles.test", service.address())];
        let proxy = FakeProxy::start(&leads).await.expect("a port");
        Self { service, proxy }
    }

    fn outside(&self) -> Outside {
        let settings = LeakSettings {
            proxy_url: Secret::new(self.proxy.address().to_owned()),
            opensubtitles_api_key: Secret::new("a-key".to_owned()),
            xrel_enabled: false,
        };
        let gaps = (Duration::ZERO, Duration::ZERO);
        let to = (("http://subtitles.test", "http://releases.test"), gaps);
        Outside {
            leaks: Leaks::at(to, &settings, "Renar/tests".to_owned()),
            ..nobody()
        }
    }
}

#[tokio::test]
async fn what_two_agree_on_is_opened_and_the_rest_waits() {
    let around = Around::new(uploads).await;
    let bench = Bench::new(around.outside(), ROWS).await;
    let (heard, _guard) = Heard::listen();
    let turn = bench.turn("leak_check").await;
    let expected = "ok: 1 seasons asked about, 1 leaks opened, 1 left for an admin";
    assert_eq!(turn, expected);
    // Not the one of tomorrow, nor the one of 70 days from now, nor the special.
    let leaks = ["1 1x2 open t", "1 1x3 waiting t"];
    bench.has(LEAKS, &leaks).await;
    let asked = around.service.received();
    assert_eq!(asked.len(), 1, "one request for the season");
    assert_eq!(asked[0].asked("parent_imdb_id"), "1");
    assert_eq!(heard.with("the leak of title 1 S01E02 was opened").len(), 1);
    heard.keeps(&["Hidden.Name", "hidden-person"]);
    // It was asked just now.
    let again = "ok: 0 seasons asked about, 0 leaks opened, 0 left for an admin";
    assert_eq!(bench.turn("leak_check").await, again);
    assert!(around.service.received().is_empty());
    // No notification, now or ever, tells of it.
    bench
        .has("SELECT count(*)::text FROM notifications", &["0"])
        .await;
    bench.end().await;
}

#[tokio::test]
async fn what_an_admin_refused_isnt_opened_again() {
    let around = Around::new(uploads).await;
    let refused =
        "INSERT INTO episode_leaks (title_id, season, episode_number, first_seen_at, refused_at)
        VALUES (1, 1, 2, now(), now());";
    let bench = Bench::new(around.outside(), &format!("{ROWS}{refused}")).await;
    let turn = bench.turn("leak_check").await;
    let expected = "ok: 1 seasons asked about, 0 leaks opened, 1 left for an admin";
    assert_eq!(turn, expected);
    bench
        .has(LEAKS, &["1 1x2 refused t", "1 1x3 waiting t"])
        .await;
    bench.end().await;
}

#[tokio::test]
async fn nobody_is_asked_for_whoever_doesnt_show_them() {
    let around = Around::new(uploads).await;
    let off = "UPDATE users SET shows_leaks = false;";
    let bench = Bench::new(around.outside(), &format!("{ROWS}{off}")).await;
    let turn = bench.turn("leak_check").await;
    let expected = "ok: 0 seasons asked about, 0 leaks opened, 0 left for an admin";
    assert_eq!(turn, expected);
    assert!(around.proxy.reached().is_empty());
    bench.end().await;
}

#[tokio::test]
async fn who_had_too_many_requests_is_asked_later() {
    let busy = |_: &Received| Canned::json(429, &json!({})).with("retry-after", "600");
    let around = Around::new(busy).await;
    // A second series to ask about.
    let more = "UPDATE media_items SET status = 'watching';";
    let bench = Bench::new(around.outside(), &format!("{ROWS}{more}")).await;
    for turn in 0..2 {
        bench.turn("leak_check").await;
        let asked = around.service.received().len();
        assert_eq!(asked, usize::from(turn == 0), "{turn}");
    }
    bench.has(LEAKS, &[]).await;
    bench.end().await;
}

#[tokio::test]
async fn without_a_proxy_it_says_so_once_and_asks_nobody() {
    let outside = nobody();
    assert_eq!(outside.leaks.as_ref().err(), Some(&NotSetUp::NoProxy));
    let bench = Bench::new(outside, ROWS).await;
    let (heard, _guard) = Heard::listen();
    let read = load_chosen_tasks(&bench.app).await;
    read.expect("what is chosen");
    let task = tasks().into_iter().find(|task| task.key() == "leak_check");
    let kept = tokio::spawn(task.expect("the task").keep(bench.app.clone()));
    let why = "leak_check done: nobody was asked: LEAKS_PROXY_URL isn't set";
    let said = async {
        while heard.with(why).is_empty() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let said = tokio::time::timeout(Duration::from_mins(1), said).await;
    said.expect("it says why");
    // A run that comes is one line more, even if it fails.
    tokio::time::pause();
    for _ in 0..30 {
        tokio::time::advance(Duration::from_hours(1)).await;
        tokio::task::yield_now().await;
    }
    tokio::time::resume();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(heard.with("leak_check").len(), 1);
    kept.abort();
    bench.has(LEAKS, &[]).await;
    bench.end().await;
}

fn series() -> Value {
    json!({
        "id": 5, "name": "Larkhollow", "status": "Returning Series", "number_of_seasons": 1,
        "seasons": [{"season_number": 1, "episode_count": 1}],
        "last_episode_to_air": {"season_number": 1, "episode_number": 1, "name": "Salt",
            "air_date": chrono::Utc::now().date_naive()},
    })
}

/// Four accounts follow a series whose episode airs today and leaked three days ago. The first saw it then.
const AIRING: &str = "UPDATE users SET shows_leaks = true WHERE id < 3;
    INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
        VALUES (1, 'tv_show', 5, 'Larkhollow', now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        VALUES (1, 1, 1, (now() AT TIME ZONE 'UTC')::date, now());
    INSERT INTO episode_leaks (title_id, season, episode_number, first_seen_at, opened_at)
        VALUES (1, 1, 1, now() - interval '3 days', now() - interval '3 days');
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at) SELECT n, n, 1, 'watching', 0, false, now(), now() FROM generate_series(1, 3) AS n;
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
        VALUES (1, 1, 1, now() - interval '2 days');";

#[tokio::test]
async fn whoever_saw_it_early_isnt_told_on_the_day_and_the_others_are() {
    let season = json!({"season_number": 1, "episodes": [{"season_number": 1, "episode_number": 1,
        "name": "Salt", "air_date": chrono::Utc::now().date_naive()}]});
    let films = Catalogue::new(&[("/tv/5", series()), ("/tv/5/season/1", season)]).await;
    let bench = Bench::new(catalogues((films.address(), films.address())), AIRING).await;
    assert_eq!(bench.turn("episode_check").await, "ok: 2 new notifications");
    let told = "SELECT user_id::text FROM notifications ORDER BY user_id";
    bench.has(told, &["2", "3"]).await;
    bench.end().await;
}
