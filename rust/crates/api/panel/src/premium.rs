/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:34:03.304201
+ Revised: 	2026/12/25 20:06:19.485541
*/

//! `/admin/premium`: a switch for each thing that a premium account gets, for the whole site.

use askama::Template;
use axum::http::StatusCode;
use renar_api_shared::{Fields, Route, Text};
use serde_json::Value;

use crate::acting::{Acting, Switch};
use crate::html::{Frame, show_ok};
use crate::route::{Visit, form, page};
use crate::session::Admin;
use crate::settings::{hold, keep};
use crate::stop::{Shown, Stop};
use crate::target::refused;

const CROWN: &str = include_str!("../templates/icons/crown.svg");

/// One thing that a premium account gets.
struct Perk {
    /// Its name in the form.
    key: &'static str,
    /// The setting that switches it.
    column: &'static str,
    label: &'static str,
    about: &'static str,
    /// The inside of its picture, as HTML.
    icon: &'static str,
}

const PERKS: [(&str, [Perk; 3]); 3] = [
    (
        "Profile & identity",
        [
            Perk {
                key: "style",
                column: "premium_style_enabled",
                label: "Profile style",
                about: "Ring/username color picker and per-status Library accent colors (PATCH /premium/style).",
                icon: r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3.2" fill="currentColor" stroke="none"/>"#,
            },
            Perk {
                key: "verification",
                column: "premium_verification_enabled",
                label: "Verification requests",
                about: "Letting premium users request the verified badge (POST /premium/verification-request).",
                icon: r#"<circle cx="12" cy="12" r="9"/><path d="m8.5 12.5 2.4 2.4 4.6-4.8"/>"#,
            },
            Perk {
                key: "background",
                column: "premium_background_enabled",
                label: "Profile background image",
                about: "Uploading a custom profile background image.",
                icon: r#"<rect x="3" y="4.5" width="18" height="15" rx="2"/><circle cx="8.5" cy="10" r="1.5"/><path d="m4 17.5 5-5 4 4 3-3 4 4"/>"#,
            },
        ],
    ),
    (
        "Appearance & personalization",
        [
            Perk {
                key: "themes",
                column: "premium_themes_enabled",
                label: "Paid themes",
                about: "Every theme except the free gruvbox default.",
                icon: r#"<rect x="3" y="3" width="8" height="8" rx="1.6"/><rect x="13" y="3" width="8" height="8" rx="1.6"/><rect x="8" y="13" width="8" height="8" rx="1.6"/>"#,
            },
            Perk {
                key: "progress_style",
                column: "premium_progress_style_enabled",
                label: "Paid progress styles",
                about: r#"Home screen progress indicator styles other than the free "rings"."#,
                icon: r#"<path d="M21 12a9 9 0 1 1-6.219-8.56"/>"#,
            },
            Perk {
                key: "episode_label",
                column: "premium_episode_label_enabled",
                label: "Paid episode label styles",
                about: r#"Episode label formats other than the free "cross" (1×05) style."#,
                icon: r#"<path d="M6 3.5h12v17l-6-4-6 4v-17z"/>"#,
            },
        ],
    ),
    (
        "Stats & competition",
        [
            Perk {
                key: "ranking",
                column: "premium_ranking_enabled",
                label: "Leaderboard ranking",
                about: "Where a premium user stands against everyone else (GET /stats/ranking).",
                icon: r#"<path d="M8 20V10M16 20V4M4 20h16" stroke-linecap="round"/>"#,
            },
            Perk {
                key: "badge_progress",
                column: "premium_badge_progress_enabled",
                label: "Badge progress",
                about: "How close every next badge tier is (GET /badges/progress).",
                icon: r#"<path d="M3 12h18M3 8h11v8H3z" stroke-linejoin="round"/>"#,
            },
            Perk {
                key: "badge_showcase",
                column: "premium_badge_showcase_enabled",
                label: "Badge showcase",
                about: "Choosing which badges come first on the profile (PUT /badges/showcase).",
                icon: r#"<circle cx="12" cy="9" r="5.5"/><path d="M8.5 13.5L7 21l5-3 5 3-1.5-7.5" stroke-linejoin="round"/>"#,
            },
        ],
    ),
];

struct Card {
    perk: &'static Perk,
    is_on: bool,
}

struct Section {
    title: &'static str,
    cards: Vec<Card>,
}

#[derive(Template)]
#[template(path = "site/premium.html")]
struct PremiumPage<'a> {
    frame: Frame<'a>,
    sections: Vec<Section>,
    on: usize,
    total: usize,
    colour: &'static str,
}

pub fn routes() -> [Route; 2] {
    [
        page("/admin/premium", read),
        form("/admin/premium/toggle", switch),
    ]
}

async fn read(visit: Visit, _admin: Admin) -> Shown {
    let (work, stored) = hold(&visit.app).await?;
    drop(work);
    let card = |perk: &'static Perk| Card {
        perk,
        is_on: stored.get(perk.column) == Some(&Value::Bool(true)),
    };
    let section = |(title, perks): &'static (&'static str, [Perk; 3])| Section {
        title,
        cards: perks.iter().map(card).collect(),
    };
    let sections: Vec<Section> = PERKS.iter().map(section).collect();
    let cards = || sections.iter().flat_map(|section| &section.cards);
    let (on, total) = (cards().filter(|card| card.is_on).count(), cards().count());
    show_ok(&PremiumPage {
        frame: Frame {
            root: visit.root(),
            title: "Premium Features",
            icon: CROWN,
        },
        colour: match on {
            0 => "--red",
            on if on == total => "--green",
            _ => "--accent",
        },
        sections,
        on,
        total,
    })
}

async fn switch(mut visit: Visit, admin: Admin) -> Shown {
    let mut form = std::mem::replace(&mut visit.form, Fields::none());
    let key = form.required("feature", &Text::any());
    let to = Switch::sent(&form.required("value", &Text::any()));
    form.finish()?;
    visit.acting(&admin).switch_perk(&key, to).await?;
    Ok(visit.go_to("/premium"))
}

impl Acting<'_> {
    /// Every perk by its name, and whether those with premium have it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn perks(self) -> Result<Vec<(&'static str, bool)>, Stop> {
        let (work, stored) = hold(self.app).await?;
        drop(work);
        let state = |perk: &Perk| {
            (
                perk.key,
                stored.get(perk.column) == Some(&Value::Bool(true)),
            )
        };
        let perks = PERKS.iter().flat_map(|(_, perks)| perks);
        Ok(perks.map(state).collect())
    }

    /// Gives a perk to everyone who has premium, or to nobody.
    ///
    /// # Errors
    ///
    /// When there is none of this name.
    pub async fn switch_perk(self, key: &str, to: Switch) -> Result<(), Stop> {
        let mut perks = PERKS.iter().flat_map(|(_, perks)| perks);
        let Some(perk) = perks.find(|perk| perk.key == key) else {
            let status = StatusCode::UNPROCESSABLE_ENTITY;
            return Err(refused(status, "Unknown premium feature"));
        };
        let (mut work, _) = hold(self.app).await?;
        let changed = [(perk.column.to_owned(), Value::Bool(to.is_on()))];
        work.store_settings(changed.into_iter().collect()).await?;
        keep(self.app, work).await?;
        let (who, is_on) = (self.who, to.is_on());
        tracing::info!("admin={who} set premium feature {key} enabled={is_on}");
        Ok(())
    }
}
