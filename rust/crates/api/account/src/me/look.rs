/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.377016
+ Revised: 	2026/12/29 17:07:22.226832
*/

//! How an account looks and how it set the app up. Colours of a lapsed premium are still there:
//! the app shows its owner what was chosen.

use renar_platform_database::Account;
use serde::Serialize;
use serde_json::Value;

use super::picture;

#[derive(Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are the answer's own fields"
)]
pub struct Look<'a> {
    ring_color: Option<&'a str>,
    name_color: Option<&'a str>,
    background: Option<String>,
    theme: &'a str,
    show_original_titles: bool,
    home_hero_enabled: bool,
    home_on_launch: bool,
    home_progress_style: &'a str,
    home_season_color: Option<&'a str>,
    home_series_color: Option<&'a str>,
    countdown_colors: Option<&'a Value>,
    status_colors: Option<&'a Value>,
    episode_label_style: &'a str,
    has_seen_welcome: bool,
    shows_leaks: bool,
    authenticator_enabled: bool,
}

impl<'a> Look<'a> {
    /// The look of an account.
    pub fn of(account: &'a Account) -> Self {
        Self {
            ring_color: account.ring_color.as_deref(),
            name_color: account.name_color.as_deref(),
            background: picture(account.background_hash.as_ref()),
            theme: &account.theme,
            show_original_titles: account.show_original_titles,
            home_hero_enabled: account.home_hero_enabled,
            home_on_launch: account.home_on_launch,
            home_progress_style: &account.home_progress_style,
            home_season_color: account.home_season_color.as_deref(),
            home_series_color: account.home_series_color.as_deref(),
            countdown_colors: account.countdown_colors.as_ref(),
            status_colors: account.status_colors.as_ref(),
            episode_label_style: &account.episode_label_style,
            has_seen_welcome: account.has_seen_welcome,
            shows_leaks: account.shows_leaks,
            authenticator_enabled: account.authenticator_enabled,
        }
    }
}
