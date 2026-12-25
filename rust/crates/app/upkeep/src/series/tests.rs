/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:28.067813
+ Revised: 	2026/12/25 18:37:28.067813
*/

use std::sync::Arc;

use chrono::NaiveDate;
use renar_model_titles::Kind;
use serde_json::{Value, json};

use super::*;

fn title() -> Title {
    Title {
        id: 1,
        kind: Kind::Series,
        tmdb_id: Some(5),
        tvdb_id: None,
        work_id: None,
        wikidata_id: None,
        title: "Stored".to_owned(),
        original_title: None,
        year: None,
        poster_url: None,
        backdrop_url: None,
        runtime_minutes: None,
        total_episodes: None,
        total_seasons: None,
        page_count: None,
        overview: None,
        tagline: None,
        show_status: None,
        release_date: None,
        tmdb_vote_count: None,
        adaptations_checked_at: None,
    }
}

fn told(last: &Value) -> Payload {
    let told = json!({ "name": "Larkhollow", "last_episode_to_air": last });
    Arc::new(told.as_object().cloned().unwrap_or_default())
}

fn days_ago(days: i64) -> NaiveDate {
    Utc::now().date_naive() - TimeDelta::days(days)
}

#[test]
fn an_episode_of_the_last_week_is_news() {
    for (days, is_news) in [(-1, false), (0, true), (7, true), (8, false)] {
        let day = days_ago(days);
        let last = json!({"season_number": 2, "episode_number": 3, "air_date": day, "name": ""});
        let aired = recent(&title(), &told(&last));
        assert_eq!(aired.is_some(), is_news, "{days}");
        if let Some(aired) = aired {
            assert_eq!(aired.title, "New episode: Larkhollow");
            let body = format!("S02E03 \u{b7} Episode 3 \u{b7} aired {day}");
            assert_eq!(aired.body, body);
        }
    }
}

#[test]
fn an_episode_without_its_day_or_number_is_none() {
    let day = days_ago(1);
    for last in [
        json!(null),
        json!({"season_number": 1, "episode_number": 1, "air_date": "soon"}),
        json!({"season_number": 1, "episode_number": 1, "air_date": ""}),
        json!({"season_number": 1, "air_date": day}),
        json!({"episode_number": 1, "air_date": day}),
    ] {
        assert_eq!(recent(&title(), &told(&last)), None, "{last}");
    }
}
