/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.793157
+ Revised: 	2026/12/29 17:07:22.398139
*/

//! What the body of a profile change may ask for.

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{ApiError, Email, Fields, Flag, Nested, Number, Text, Upload};
use renar_platform_database::{Account, Perks, Preferences};
use renar_platform_pictures::{AVATAR, BACKGROUND, Crop, Fit};

use crate::owner::Proof;

/// The most characters of an uploaded picture.
const LONGEST_UPLOAD: usize = 8_000_000;
/// Rounding in the app may put a crop's edge this far outside.
const EDGE_SLACK: f64 = 1e-9;
/// The free choice comes first in each list.
const THEMES: [&str; 17] = [
    "gruvbox",
    "gruvbox_hard",
    "gruvbox_light",
    "midnight",
    "light",
    "nord",
    "dracula",
    "solarized_light",
    "solarized_dark",
    "catppuccin",
    "monokai",
    "one_dark",
    "everforest",
    "everforest_light",
    "catppuccin_latte",
    "ayu_dark",
    "ayu_light",
];
const PROGRESS_STYLES: [&str; 3] = ["rings", "capsule", "chips"];
const EPISODE_LABELS: [&str; 4] = ["cross", "standard", "literal", "verbose"];

/// See the module.
pub struct Wishes {
    pub username: Option<String>,
    pub email: Option<String>,
    /// The owner's proof, for another address.
    pub proof: Proof,
    /// Whether the body has the address and nothing else.
    pub is_only_email: bool,
    pub avatar: Option<Upload>,
    pub background: Option<Upload>,
    pub preferences: Preferences,
    /// Whether other open sessions must be told.
    pub is_shown_elsewhere: bool,
}

fn crop(fields: &mut Fields) -> Crop {
    let (place, size) = (Number::between(0.0, 1.0), Number::over(0.0, 1.0));
    let crop = Crop {
        x: fields.required("x", &place),
        y: fields.required("y", &place),
        w: fields.required("w", &size),
        h: fields.required("h", &size),
    };
    let edge = 1.0 + EDGE_SLACK;
    if fields.is_sound() && (crop.x + crop.w > edge || crop.y + crop.h > edge) {
        fields.refuse("the crop box must lie inside the image (x + w <= 1 and y + h <= 1)");
    }
    crop
}

fn check(known: &[&str], given: &str, problem: &str) -> Result<(), String> {
    if known.contains(&given) {
        Ok(())
    } else {
        Err(problem.to_owned())
    }
}

fn theme() -> Text {
    Text::any().then(|given| check(&THEMES, given, "Unknown theme"))
}

fn progress_style() -> Text {
    Text::any().then(|given| check(&PROGRESS_STYLES, given, "Unknown progress style"))
}

fn episode_label() -> Text {
    Text::any().then(|given| check(&EPISODE_LABELS, given, "Unknown episode label style"))
}

fn language() -> Text {
    let is_code = |given: &str| {
        (2..=10).contains(&given.len()) && given.bytes().all(|byte| byte.is_ascii_lowercase())
    };
    Text::any().long(2, 10).like("^[a-z]{2,10}$", is_code)
}

fn upload((base64, crop): (Option<String>, Option<Crop>), fit: Fit) -> Option<Upload> {
    base64.map(|base64| Upload { base64, crop, fit })
}

/// Whether other open sessions of the account show any of this.
fn is_shown_elsewhere(chosen: &Preferences) -> bool {
    let texts = [
        &chosen.language,
        &chosen.theme,
        &chosen.home_progress_style,
        &chosen.episode_label_style,
    ];
    let flags = [
        chosen.show_original_titles,
        chosen.home_hero_enabled,
        chosen.shows_leaks,
    ];
    texts.iter().any(|text| text.is_some()) || flags.iter().any(Option::is_some)
}

impl Wishes {
    /// Reads a body.
    ///
    /// # Errors
    ///
    /// Everything that is wrong with it.
    pub fn read(mut fields: Fields) -> Result<Self, ApiError> {
        let picture = Text::any().at_most(LONGEST_UPLOAD);
        let username = fields.optional("username", &Text::trimmed().nullable().long(3, 50));
        let email = fields.optional("email", &Email);
        let language = fields.optional("language", &language());
        let avatar = fields.optional("avatar_b64", &picture);
        let background = fields.optional("background_b64", &picture);
        let avatar_crop = fields.optional("avatar_crop", &Nested(crop));
        let background_crop = fields.optional("background_crop", &Nested(crop));
        let preferences = Preferences {
            language,
            theme: fields.optional("theme", &theme()),
            show_original_titles: fields.optional("show_original_titles", &Flag),
            home_hero_enabled: fields.optional("home_hero_enabled", &Flag),
            home_on_launch: fields.optional("home_on_launch", &Flag),
            home_progress_style: fields.optional("home_progress_style", &progress_style()),
            episode_label_style: fields.optional("episode_label_style", &episode_label()),
            has_seen_welcome: fields.optional("has_seen_welcome", &Flag),
            shows_leaks: fields.optional("shows_leaks", &Flag),
        };
        let proof = Proof::read(&mut fields);
        let is_only_email = fields.present() == ["email"];
        let is_shown_elsewhere =
            is_shown_elsewhere(&preferences) || avatar.is_some() || background.is_some();
        fields.finish()?;
        Ok(Self {
            username,
            email,
            proof,
            is_only_email,
            avatar: upload((avatar, avatar_crop), AVATAR),
            background: upload((background, background_crop), BACKGROUND),
            preferences,
            is_shown_elsewhere,
        })
    }

    /// Refuses what only a premium account may choose.
    ///
    /// # Errors
    ///
    /// The first such choice.
    pub fn require_premium(&self, account: &Account, perks: &Perks) -> Result<(), ApiError> {
        let is_premium = account.is_premium(Utc::now());
        let has_banner = self
            .background
            .as_ref()
            .is_some_and(|upload| !upload.base64.is_empty());
        let chosen = &self.preferences;
        let costs = |choice: &Option<String>, free: &str| {
            choice.as_deref().is_some_and(|choice| choice != free)
        };
        let asked = [
            (
                has_banner,
                perks.background,
                "Premium required for background image",
            ),
            (
                costs(&chosen.theme, THEMES[0]),
                perks.themes,
                "Premium required for this theme",
            ),
            (
                costs(&chosen.home_progress_style, PROGRESS_STYLES[0]),
                perks.progress_style,
                "Premium required for this progress style",
            ),
            (
                costs(&chosen.episode_label_style, EPISODE_LABELS[0]),
                perks.episode_label,
                "Premium required for this episode label style",
            ),
        ];
        let refused = asked
            .into_iter()
            .find(|(is_asked, is_on, _)| *is_asked && !(is_premium && *is_on));
        refused.map_or(Ok(()), |(_, _, reason)| {
            Err(ApiError::Refused(StatusCode::FORBIDDEN, reason))
        })
    }
}
