/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.247344
+ Revised: 	2026/12/29 17:07:24.343514
*/

//! What an export says of an account beside its library.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use renar_api_shared::ApiError;
use renar_model_titles::Kind;
use renar_platform_database::transfers::{NamedPicture, TitleName};
use renar_platform_database::{Account, Work};
use serde::Serialize;
use serde_json::Value;

use super::build::Uploaded;
use super::write::{iso, some_iso};
use crate::renar::source_of;

/// How every file names a title: what it is, its id at the catalogue, its name and its year.
/// The number it has on this server means nothing anywhere else.
#[derive(Debug, Serialize)]
pub struct TitleOut {
    source: &'static str,
    #[serde(rename = "ref")]
    id: Option<String>,
    /// A series' number at `TheTVDB`, by which one that has no `ref` is found again.
    #[serde(skip_serializing_if = "Option::is_none")]
    other_ref: Option<String>,
    title: String,
    year: Option<i32>,
}

impl From<TitleName> for TitleOut {
    fn from(title: TitleName) -> Self {
        let id = match title.kind {
            Kind::Book => title.work_id,
            Kind::Film | Kind::Series => title.tmdb_id.map(|number| number.to_string()),
        };
        let other = title.tvdb_id.filter(|_| title.kind == Kind::Series);
        Self {
            source: source_of(title.kind),
            id,
            other_ref: other.map(|number| number.to_string()),
            title: title.title,
            year: title.year,
        }
    }
}

#[derive(Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are the settings of an account"
)]
pub struct ProfileOut {
    username: String,
    email: String,
    email_confirmed: bool,
    pending_email: Option<String>,
    language: String,
    show_original_titles: bool,
    theme: String,
    home_hero_enabled: bool,
    home_on_launch: bool,
    home_progress_style: String,
    home_season_color: Option<String>,
    home_series_color: Option<String>,
    countdown_colors: Option<Value>,
    status_colors: Option<Value>,
    episode_label_style: String,
    shows_leaks: bool,
    ring_color: Option<String>,
    name_color: Option<String>,
    avatar: Option<String>,
    background: Option<String>,
    is_premium: bool,
    #[serde(serialize_with = "some_iso")]
    premium_until: Option<DateTime<Utc>>,
    #[serde(serialize_with = "some_iso")]
    tester_since: Option<DateTime<Utc>>,
    verified: bool,
    verification_requested: bool,
    total_watch_minutes: i64,
    #[serde(serialize_with = "some_iso")]
    terms_accepted_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "some_iso")]
    password_changed_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "some_iso")]
    deletion_requested_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "iso")]
    created_at: DateTime<Utc>,
    #[serde(serialize_with = "some_iso")]
    last_active_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "iso")]
    exported_at: DateTime<Utc>,
}

/// The account itself. None when it is gone.
#[expect(
    clippy::too_many_lines,
    reason = "a line for each thing there is to say"
)]
pub async fn profile(
    work: &mut Work,
    (account, uploaded): (&Account, &mut Uploaded),
) -> Result<Option<ProfileOut>, ApiError> {
    let Some(more) = work.exported_account(account.id).await? else {
        return Ok(None);
    };
    let account = account.clone();
    let now = Utc::now();
    let is_premium = account.is_premium(now);
    let mut name = |hash: Option<String>, source| {
        uploaded.name(hash.map(|hash| NamedPicture { hash, source }))
    };
    Ok(Some(ProfileOut {
        avatar: name(account.avatar_hash, more.avatar_source),
        background: name(account.background_hash, more.background_source),
        username: account.username,
        email: account.email,
        email_confirmed: account.email_confirmed,
        pending_email: account.pending_email,
        language: account.language,
        show_original_titles: account.show_original_titles,
        theme: account.theme,
        home_hero_enabled: account.home_hero_enabled,
        home_on_launch: account.home_on_launch,
        home_progress_style: account.home_progress_style,
        home_season_color: account.home_season_color,
        home_series_color: account.home_series_color,
        countdown_colors: account.countdown_colors,
        status_colors: account.status_colors,
        episode_label_style: account.episode_label_style,
        shows_leaks: account.shows_leaks,
        ring_color: account.ring_color,
        name_color: account.name_color,
        is_premium,
        premium_until: account.premium_until,
        tester_since: account.tester_since,
        verified: account.verified,
        verification_requested: account.verification_requested,
        total_watch_minutes: more.total_watch_minutes,
        terms_accepted_at: more.terms_accepted_at,
        password_changed_at: account.password_changed_at,
        deletion_requested_at: account.deletion_requested_at,
        created_at: account.created_at,
        last_active_at: account.last_active_at,
        exported_at: now,
    }))
}

#[derive(Serialize)]
pub struct ListOut {
    name: String,
    #[serde(serialize_with = "iso")]
    created_at: DateTime<Utc>,
    #[serde(serialize_with = "iso")]
    updated_at: DateTime<Utc>,
    items: Vec<TitleOut>,
}

/// The lists with their titles.
pub async fn lists(work: &mut Work, user: i32) -> Result<Vec<ListOut>, ApiError> {
    let mut items: HashMap<i32, Vec<TitleOut>> = HashMap::new();
    for item in work.exported_list_items(user).await? {
        items
            .entry(item.list_id)
            .or_default()
            .push(item.title.into());
    }
    let lists = work.exported_lists(user).await?.into_iter();
    let lists = lists.map(|list| ListOut {
        items: items.remove(&list.id).unwrap_or_default(),
        name: list.name,
        created_at: list.created_at,
        updated_at: list.updated_at,
    });
    Ok(lists.collect())
}

#[derive(Serialize)]
struct BadgeOut {
    badge: String,
    tier: i32,
    #[serde(serialize_with = "iso")]
    earned_at: DateTime<Utc>,
    showcase_position: Option<i32>,
    title: Option<TitleOut>,
}

#[derive(Serialize)]
struct StreakOut {
    last_day: NaiveDate,
    run_days: i32,
    longest: i32,
}

#[derive(Serialize)]
pub struct BadgesOut {
    badges: Vec<BadgeOut>,
    daily_streak: Option<StreakOut>,
}

/// The badges and the daily streak, for their owner to keep. No import reads them back.
pub async fn badges(work: &mut Work, user: i32) -> Result<BadgesOut, ApiError> {
    let badges = work.exported_badges(user).await?.into_iter();
    let badges = badges.map(|badge| BadgeOut {
        badge: badge.code,
        tier: badge.tier,
        earned_at: badge.earned_at,
        showcase_position: badge.showcase_position,
        title: badge.title.map(TitleOut::from),
    });
    let streak = work.exported_streak(user).await?;
    Ok(BadgesOut {
        badges: badges.collect(),
        daily_streak: streak.map(|streak| StreakOut {
            last_day: streak.last_day,
            run_days: streak.run_days,
            longest: streak.longest,
        }),
    })
}
