/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:34:03.384712
+ Revised: 	2026/12/26 20:20:29.343751
*/

//! `/admin/settings`: who may sign up, the guard's limits, the e-mail and the accounts' terms,
//! with the card about this server below them.

mod about;
mod checks;
mod fields;
mod hosts;

use askama::Template;
use axum::http::StatusCode;
use renar_api_shared::{ApiError, App, Fields, Flag, Problem, Route, Text, load_site_settings};
use renar_platform_database::Work;
use renar_platform_database::panel::StoredSettings;
use serde_json::Value;

use crate::acting::Acting;
use crate::html::{Frame, show, show_ok};
use crate::route::{Visit, form, page};
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use about::About;
use checks::{check_limits, fingerprint};
use fields::{NAMES, Submitted, bounds, checked};
use hosts::{checked_addresses, checked_hosts, entries};

pub use hosts::quoted;

const HOSTS: &str = "turnstile_dev_hostnames";
const ADDRESSES: &str = "exempt_ips";
const STALE: &str = "The settings changed after you opened the page. It now shows the current ones: make your change again.";
const CONFIRMATION: &str = "email_confirmation_enabled";

pub fn routes() -> [Route; 2] {
    [page("/admin/settings", read), form("/admin/settings", save)]
}

/// The settings, as the page shows them.
#[derive(Clone)]
struct Stored(StoredSettings);

/// A number that the form asks for.
struct NumberField {
    name: &'static str,
    value: i64,
    least: i64,
    most: i64,
}

impl Stored {
    fn is_on(&self, name: &str) -> bool {
        self.0.get(name).and_then(Value::as_bool).unwrap_or(false)
    }

    fn number(&self, name: &str) -> Option<i64> {
        self.0.get(name).and_then(Value::as_i64)
    }

    /// These with what somebody typed in their place. A list is typed as one text.
    fn with(&self, typed: Vec<(&'static str, Value)>) -> Self {
        let mut shown = self.0.clone();
        for (name, value) in typed {
            let value = match value.as_str() {
                Some(text) if [HOSTS, ADDRESSES].contains(&name) => entries(text).collect(),
                _ => value,
            };
            shown.insert(name.to_owned(), value);
        }
        Self(shown)
    }

    fn text(&self, name: &str) -> &str {
        self.0.get(name).and_then(Value::as_str).unwrap_or_default()
    }

    fn list(&self, name: &str) -> Vec<&str> {
        listed(&self.0, name).collect()
    }
}

fn listed<'a>(settings: &'a StoredSettings, name: &str) -> impl Iterator<Item = &'a str> {
    let list = settings.get(name).and_then(Value::as_array);
    list.into_iter().flatten().filter_map(Value::as_str)
}

#[derive(Template)]
#[template(path = "site/settings.html")]
struct SettingsPage<'a> {
    frame: Frame<'a>,
    /// What is stored.
    site: Stored,
    /// What the form has: the same, or what was typed when that was refused.
    shown: Stored,
    /// The [`fingerprint`] of what is stored.
    loaded: String,
    is_saved: bool,
    /// Why nothing was saved.
    refusal: Option<String>,
    has_turnstile_keys: bool,
    has_mail_key: bool,
    about: About,
}

impl<'a> SettingsPage<'a> {
    fn of(visit: &'a Visit, stored: StoredSettings) -> Self {
        let settings = &visit.app.settings;
        let keys = &settings.turnstile;
        let loaded = fingerprint(&stored);
        let site = Stored(stored);
        Self {
            frame: Frame {
                root: visit.root(),
                title: "Site Settings",
                icon: "&#x2699;",
            },
            shown: site.clone(),
            site,
            loaded,
            is_saved: false,
            refusal: None,
            has_turnstile_keys: !keys.site_key.is_empty() && !keys.secret_key.expose().is_empty(),
            has_mail_key: !settings.brevo_api_key.expose().is_empty(),
            about: About::of(visit.app.version),
        }
    }

    fn number(&self, name: &'static str) -> NumberField {
        let (least, most) = bounds(name);
        // A browser sends no form with a number below its least, however old that number is.
        let least = self.site.number(name).unwrap_or(least).min(least);
        NumberField {
            name,
            value: self.shown.number(name).unwrap_or(least),
            least,
            most,
        }
    }
}

/// The stored settings, held. A database without them gets them first.
pub async fn hold(app: &App) -> Result<(Work, StoredSettings), Stop> {
    app.database.site_settings(&app.settings.seeds).await?;
    let mut work = app.database.begin().await?;
    let stored = work.hold_settings().await?;
    Ok((work, stored))
}

/// Keeps what was changed, and has this server follow it from its next request on.
pub async fn keep(app: &App, work: Work) -> Result<(), Stop> {
    work.commit().await?;
    // It stays in the database, so a failure here only means that it is followed in a moment.
    drop(load_site_settings(app).await);
    Ok(())
}

async fn read(visit: Visit, _admin: Admin) -> Shown {
    let mut query = visit.call.query();
    let is_saved = query.or("saved", &Flag, false);
    query.finish()?;
    let (work, stored) = hold(&visit.app).await?;
    drop(work);
    show_ok(&SettingsPage {
        is_saved,
        ..SettingsPage::of(&visit, stored)
    })
}

fn explained(why: String) -> Stop {
    ApiError::Explained(StatusCode::UNPROCESSABLE_ENTITY, why).into()
}

/// What of these isn't stored yet, in their order.
fn changes(
    mut values: Vec<(&'static str, Value)>,
    stored: &StoredSettings,
) -> Result<Vec<(&'static str, Value)>, Stop> {
    for (name, checked) in [
        (HOSTS, checked_hosts as fn(&str, &[&str]) -> _),
        (ADDRESSES, checked_addresses),
    ] {
        let known: Vec<&str> = listed(stored, name).collect();
        for (_, value) in values.iter_mut().filter(|(given, _)| *given == name) {
            let entries = checked(value.as_str().unwrap_or_default(), &known);
            *value = Value::from(entries.map_err(explained)?);
        }
    }
    values.retain(|(name, value)| stored.get(*name) != Some(value));
    Ok(values)
}

async fn save(mut visit: Visit, admin: Admin) -> Shown {
    let form = std::mem::replace(&mut visit.form, Fields::none());
    let mut form = form.quoting_all();
    let loaded = form.or("loaded", &Text::any(), String::new());
    let submitted = Submitted::read(&mut form);
    Fields::finish(form)?;
    let (work, stored) = hold(&visit.app).await?;
    // Compared while they are held, so of two pages saved at once one counts. The same page sent
    // twice changes nothing the second time.
    let is_new = || !changes(submitted.0.clone(), &stored).is_ok_and(|changed| changed.is_empty());
    if fingerprint(&stored) != loaded && is_new() {
        drop(work);
        // Without what was typed: sent again, the rest of it would undo the other change.
        let page = SettingsPage {
            refusal: Some(STALE.to_owned()),
            ..SettingsPage::of(&visit, stored)
        };
        return show(StatusCode::CONFLICT, &page);
    }
    let held = (work, stored.clone());
    let saved = visit.acting(&admin).store(held, submitted.0.clone()).await;
    let Err(Stop::Error(ApiError::Explained(status, why))) = saved else {
        return saved.map(|()| visit.go_to("/settings?saved=1"));
    };
    let page = SettingsPage::of(&visit, stored);
    let page = SettingsPage {
        shown: page.site.with(submitted.0),
        refusal: Some(why),
        ..page
    };
    show(status, &page)
}

impl Acting<'_> {
    /// Every setting of the form with what is stored, in the form's order. A list is a list.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn settings(self) -> Result<Vec<(&'static str, Value)>, Stop> {
        let (work, mut stored) = hold(self.app).await?;
        drop(work);
        let value = |name| (name, stored.remove(name).unwrap_or_default());
        Ok(NAMES.map(value).into())
    }

    /// Stores one setting as somebody typed it, with the checks of the form.
    ///
    /// # Errors
    ///
    /// When there is none of this name, or it can't be that.
    pub async fn change_setting(self, name: &str, typed: &str) -> Result<(), Stop> {
        let Some((name, value)) = checked(name, typed) else {
            let name = quoted(name);
            return Err(explained(format!("no site setting is called {name}")));
        };
        let refused = |problems: Vec<Problem>| {
            let why = problems.first().map_or("", Problem::message);
            explained(format!("{name}: {why}"))
        };
        self.change_settings(vec![(name, value.map_err(refused)?)])
            .await
    }

    /// Stores these settings of the site, which this server follows from its next request on. A list
    /// is one text with commas. Numbers and texts are stored as they are: whoever calls this has
    /// checked them.
    ///
    /// # Errors
    ///
    /// When a list has an entry that can't be used, or a limit is too low.
    pub async fn change_settings(self, values: Vec<(&'static str, Value)>) -> Result<(), Stop> {
        let held = hold(self.app).await?;
        self.store(held, values).await
    }

    async fn store(
        self,
        (mut work, stored): (Work, StoredSettings),
        values: Vec<(&'static str, Value)>,
    ) -> Result<(), Stop> {
        let changed = changes(values, &stored)?;
        check_limits(&changed, &stored).map_err(explained)?;
        let is_confirmation_off = changed
            .iter()
            .any(|(name, value)| *name == CONFIRMATION && *value == Value::Bool(false));
        let mut confirmed = 0;
        if is_confirmation_off {
            confirmed = work.confirm_all_addresses().await?;
        }
        let new = changed
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()));
        work.store_settings(new.collect()).await?;
        keep(self.app, work).await?;
        let who = self.who;
        if confirmed > 0 {
            tracing::info!(
                "admin={who} disabled email confirmation: bulk-confirmed {confirmed} accounts"
            );
        }
        for (name, new) in changed {
            let old = stored.get(name).unwrap_or(&Value::Null);
            tracing::info!("admin={who} changed site setting {name}: {old} -> {new}");
        }
        Ok(())
    }
}
