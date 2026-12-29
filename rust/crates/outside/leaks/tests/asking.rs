/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:28:36.506575
+ Revised: 	2026/12/29 17:16:36.599966
*/

//! Asking stand-ins of both services through a stand-in of the proxy.

use std::time::Duration;

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use renar_fake_service::{Canned, FakeProxy, FakeService, Received};
use renar_model_library::{Sign, Verdict, Witness, judge};
use renar_outside_leaks::{Found, Leaks, NotSetUp, Wanted};
use renar_platform_settings::{LeakSettings, Secret};
use serde_json::{Value, json};

const SUBTITLES: &str = "http://subtitles.test/api/v1";
const RELEASES: &str = "http://releases.test/v2";
const NOW: Duration = Duration::ZERO;
const SEASON: Wanted<'static> = Wanted {
    imdb_id: "tt0012345",
    title: "Larkhollow: Year One",
    season: 2,
    episodes: &[3, 4],
};

/// With xREL.
fn settings(proxy: &str, key: &str) -> LeakSettings {
    LeakSettings {
        proxy_url: Secret::new(proxy.to_owned()),
        opensubtitles_api_key: Secret::new(key.to_owned()),
        xrel_enabled: true,
    }
}

struct Around {
    subtitles: FakeService,
    releases: FakeService,
    proxy: FakeProxy,
}

impl Around {
    async fn new(
        subtitles: impl Fn(&Received) -> Canned + Send + Sync + 'static,
        releases: impl Fn(&Received) -> Canned + Send + Sync + 'static,
    ) -> Self {
        let subtitles = FakeService::start(subtitles).await.expect("a port");
        let releases = FakeService::start(releases).await.expect("a port");
        let leads = [
            ("subtitles.test", subtitles.address()),
            ("releases.test", releases.address()),
        ];
        let proxy = FakeProxy::start(&leads).await.expect("a port");
        Self {
            subtitles,
            releases,
            proxy,
        }
    }

    fn leaks(&self, gap: Duration) -> Leaks {
        let settings = settings(self.proxy.address(), "a-key");
        let to = ((SUBTITLES, RELEASES), (gap, gap));
        Leaks::at(to, &settings, "Renar/tests".to_owned()).expect("it is set up")
    }
}

fn at(day: u32) -> DateTime<Utc> {
    let written = format!("2026-12-{day:02}T10:00:00Z");
    written.parse().expect("a moment")
}

/// Its date is the time in Madrid, though it says UTC.
fn upload(episode: i32, day: u32, by: &Value) -> Value {
    json!({"attributes": {
        "upload_date": at(day) + TimeDelta::hours(1), "uploader": {"uploader_id": by, "name": "made-up"},
        "release": "made-up", "feature_details": {"season_number": 2, "episode_number": episode},
    }})
}

fn page(pages: i32, uploads: &[Value]) -> Canned {
    Canned::json(200, &json!({"total_pages": pages, "data": uploads}))
}

fn release(episode: i32, day: u32, imdb: &str) -> Value {
    json!({"time": at(day).timestamp(), "pub_time": at(day).timestamp(), "dirname": "made-up",
        "tv_season": 2, "tv_episode": episode, "ext_info": {"uris": [format!("imdb:{imdb}")]}})
}

fn sign(by: Witness, day: u32) -> Sign {
    Sign { by, at: at(day) }
}

#[tokio::test]
async fn a_season_is_asked_for_at_once_and_read() {
    let uploads = [
        upload(3, 5, &json!(7)),
        upload(4, 6, &Value::Null),
        json!({"attributes": {"upload_date": "soon"}}),
        json!(null),
    ];
    let listed = json!({
        "results": [release(3, 4, "tt0012345"), release(3, 1, "tt0099999")],
        "p2p_results": [release(4, 3, "tt0012345"), {"tv_season": 2}],
    });
    let around = Around::new(
        move |_| page(1, &uploads),
        move |_| Canned::json(200, &listed),
    );
    let around = around.await;
    let found = around.leaks(NOW).signs(SEASON).await;
    let signs = vec![
        (3, sign(Witness::Uploader(7), 5)),
        (4, sign(Witness::Anonymous, 6)),
        (3, sign(Witness::Releases, 4)),
        (4, sign(Witness::Releases, 3)),
    ];
    let is_whole = true;
    assert_eq!(found, Found { signs, is_whole });
}

#[tokio::test]
async fn a_season_takes_one_request_each() {
    let around = Around::new(|_| page(1, &[]), |_| Canned::json(200, &json!({})));
    let around = around.await;
    let found = around.leaks(NOW).signs(SEASON).await;
    assert!(found.is_whole && found.signs.is_empty());
    let asked = around.subtitles.received();
    assert_eq!(asked.len(), 1);
    let one = &asked[0];
    assert_eq!(one.path, "/api/v1/subtitles");
    assert_eq!(one.header("api-key"), "a-key");
    assert_eq!(one.header("user-agent"), "Renar/tests");
    let said = [
        "parent_imdb_id",
        "season_number",
        "episode_number",
        "order_by",
        "order_direction",
    ];
    let said = said.map(|name| one.asked(name));
    assert_eq!(said, ["12345", "2", "", "upload_date", "asc"]);
    let asked = around.releases.received();
    assert_eq!(asked.len(), 1);
    let one = &asked[0];
    assert_eq!(one.path, "/v2/search/releases.json");
    let said = ["q", "scene", "p2p", "limit"].map(|name| one.asked(name));
    assert_eq!(said, ["Larkhollow Year One S02", "1", "1", "100"]);
    // The key is for one of them only.
    assert_eq!(one.header("api-key"), "");
    let mut reached = around.proxy.reached();
    reached.sort_unstable();
    assert_eq!(
        reached,
        ["releases.test", "subtitles.test"],
        "by their names"
    );
}

#[tokio::test]
async fn what_doesnt_fit_in_one_answer_is_asked_an_episode_at_a_time() {
    let subtitles = |asked: &Received| match asked.asked("episode_number") {
        "" => page(9, &[upload(1, 1, &json!(1))]),
        "3" => page(9, &[upload(3, 5, &json!(7)), upload(8, 5, &json!(8))]),
        _ => page(1, &[]),
    };
    let releases = |asked: &Received| {
        let many = vec![release(1, 1, "tt0012345"); 100];
        let one = [release(4, 2, "tt0012345")];
        let is_season = asked.asked("q").ends_with("S02");
        let list = if is_season { &many[..] } else { &one };
        Canned::json(200, &json!({"results": list}))
    };
    let around = Around::new(subtitles, releases).await;
    let found = around.leaks(NOW).signs(SEASON).await;
    assert!(found.is_whole);
    let of = |number| {
        let signs = found.signs.iter().filter(move |(of, _)| *of == number);
        signs.map(|(_, sign)| sign.by).collect::<Vec<_>>()
    };
    assert_eq!(of(3), [Witness::Uploader(7)]);
    assert_eq!(of(4), [Witness::Releases; 2]);
    assert!(of(8).is_empty(), "it wasn't asked for");
    let asked = around.subtitles.received();
    let numbers: Vec<&str> = asked
        .iter()
        .map(|one| one.asked("episode_number"))
        .collect();
    assert_eq!(numbers, ["", "3", "4"]);
    let asked = around.releases.received();
    let words: Vec<&str> = asked.iter().map(|one| one.asked("q")).collect();
    let name = "Larkhollow Year One S02";
    assert_eq!(words, [name, &format!("{name}E03"), &format!("{name}E04")]);
}

#[tokio::test]
async fn who_had_too_many_requests_is_left_alone() {
    let refusing = |_: &Received| Canned::json(429, &json!({})).with("retry-after", "600");
    let around = Around::new(refusing, |_| Canned::json(200, &json!({}))).await;
    let leaks = around.leaks(NOW);
    for _ in 0..3 {
        let found = leaks.signs(SEASON).await;
        assert!(!found.is_whole);
        assert!(!leaks.are_resting(), "the other one goes on");
    }
    assert_eq!(around.subtitles.received().len(), 1);
    assert_eq!(around.releases.received().len(), 3);
}

#[tokio::test]
async fn it_asks_again_once_the_time_it_was_given_is_over() {
    let short = |_: &Received| Canned::json(429, &json!({})).with("retry-after", "1");
    let around = Around::new(short, short).await;
    let leaks = around.leaks(NOW);
    leaks.signs(SEASON).await;
    assert!(leaks.are_resting());
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(!leaks.are_resting());
    leaks.signs(SEASON).await;
    assert_eq!(around.subtitles.received().len(), 2);
}

#[tokio::test]
async fn there_is_a_pause_between_two_requests() {
    let empty = |_: &Received| Canned::json(200, &json!({}));
    let around = Around::new(empty, empty).await;
    let leaks = around.leaks(Duration::from_millis(300));
    let began = std::time::Instant::now();
    leaks.signs(SEASON).await;
    leaks.signs(SEASON).await;
    assert!(began.elapsed() >= Duration::from_millis(300));
}

/// The services answer on this PC, and still nobody asks them but through the proxy.
#[tokio::test]
async fn nothing_goes_past_a_proxy_that_is_away() {
    let empty = |_: &Received| Canned::json(200, &json!({}));
    let around = Around::new(empty, empty).await;
    let to = (around.subtitles.address(), around.releases.address());
    let settings = settings("socks5h://127.0.0.1:9", "a-key");
    let leaks = Leaks::at((to, (NOW, NOW)), &settings, "Renar/tests".to_owned());
    let leaks = leaks.expect("it is set up");
    assert_eq!(leaks.signs(SEASON).await, Found::default());
    assert!(leaks.are_resting());
    assert!(around.subtitles.received().is_empty() && around.releases.received().is_empty());
}

#[test]
fn it_isnt_there_without_a_proxy_or_with_nobody_to_ask() {
    let made = |settings: &LeakSettings| Leaks::new(settings, String::new()).err();
    let without_xrel = |key| LeakSettings {
        xrel_enabled: false,
        ..settings("socks5h://127.0.0.1:9", key)
    };
    assert_eq!(made(&settings("", "a-key")), Some(NotSetUp::NoProxy));
    assert_eq!(made(&without_xrel("")), Some(NotSetUp::NoSource));
    let direct = made(&settings("http://127.0.0.1:9", "a-key"));
    assert!(matches!(direct, Some(NotSetUp::BadProxy(_))));
    assert_eq!(made(&without_xrel("a-key")), None);
    assert_eq!(made(&settings("socks5h://127.0.0.1:9", "")), None);
}

/// Uploads of one episode, each with its date as written there and the number of who made it.
fn uploaded(all: &[(&str, Value)]) -> Vec<Value> {
    let one = |(at, by): &(&str, Value)| {
        json!({"attributes": {"upload_date": at, "uploader": {"uploader_id": by},
            "feature_details": {"season_number": 2, "episode_number": 3}}})
    };
    all.iter().map(one).collect()
}

/// What the server makes of them with `OpenSubtitles` alone, for an episode of 10 January 2027.
async fn verdict(all: &[(&str, Value)]) -> Verdict {
    let uploads = uploaded(all);
    let nobody = |_: &Received| Canned::json(500, &json!({}));
    let around = Around::new(move |_| page(1, &uploads), nobody).await;
    let settings = LeakSettings {
        xrel_enabled: false,
        ..settings(around.proxy.address(), "a-key")
    };
    let to = ((SUBTITLES, RELEASES), (NOW, NOW));
    let leaks = Leaks::at(to, &settings, "Renar/tests".to_owned()).expect("it is set up");
    let wanted = Wanted {
        episodes: &[3],
        ..SEASON
    };
    let found = leaks.signs(wanted).await;
    assert!(found.is_whole && around.releases.received().is_empty());
    let signs: Vec<Sign> = found.signs.iter().map(|(_, sign)| *sign).collect();
    judge(&signs, NaiveDate::from_ymd_opt(2027, 1, 10).expect("a day"))
}

fn moment(written: &str) -> DateTime<Utc> {
    written.parse().expect("a moment")
}

/// 3282 stands for everybody without an account, and so does nobody at all.
#[tokio::test]
async fn subtitles_alone_open_what_two_uploaders_have() {
    let early = "2027-01-06T12:00:00Z";
    let first = moment("2027-01-06T11:00:00Z");
    for (other, expected) in [
        (json!(3282), Verdict::Leaked(first)),
        (json!(null), Verdict::Leaked(first)),
        (json!(41), Verdict::Leaked(first)),
        (json!(40), Verdict::Suspected(first)),
    ] {
        let all = [(early, json!(40)), ("2027-01-07T12:00:00Z", other.clone())];
        assert_eq!(verdict(&all).await, expected, "{other}");
    }
}

#[tokio::test]
async fn uploads_without_an_account_alone_wait_for_an_admin() {
    let all = [
        ("2027-01-05T08:00:00Z", json!(3282)),
        ("2027-01-05T09:00:00Z", json!(3282)),
        ("2027-01-06T10:00:00Z", json!(null)),
        ("2027-01-06T11:00:00Z", json!(3282)),
    ];
    let first = moment("2027-01-05T07:00:00Z");
    assert_eq!(verdict(&all).await, Verdict::Suspected(first));
}

/// Subtitles of something else are dated years before, and the first real ones come with the release.
#[tokio::test]
async fn what_is_dated_years_before_says_nothing() {
    let junk = [
        ("2019-03-02T10:00:00Z", json!(50)),
        ("2023-08-14T10:00:00Z", json!(3282)),
    ];
    let on_time = ("2027-01-10T04:00:00Z", json!(51));
    let all = [junk[0].clone(), junk[1].clone(), on_time];
    assert_eq!(verdict(&all).await, Verdict::Nothing);
    let one_early = ("2027-01-07T04:00:00Z", json!(51));
    let all = [junk[0].clone(), junk[1].clone(), one_early];
    let first = moment("2027-01-07T03:00:00Z");
    assert_eq!(verdict(&all).await, Verdict::Suspected(first));
}

/// 00:30 in Madrid on the day before is still two days before in UTC, so it is more than 24 hours early.
#[tokio::test]
async fn the_24_hours_go_by_the_real_moment() {
    let just_early = [("2027-01-09T00:30:00Z", json!(40))];
    let first = moment("2027-01-08T23:30:00Z");
    assert_eq!(verdict(&just_early).await, Verdict::Suspected(first));
    let too_late = [("2027-01-09T01:00:00Z", json!(40))];
    assert_eq!(verdict(&too_late).await, Verdict::Nothing);
}
