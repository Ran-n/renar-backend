/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:36.365045
+ Revised: 	2026/12/28 04:43:51.266767
*/

//! `/admin/legal-notices`: how many accounts are still to be told that the legal texts changed,
//! what they will read, and the button that tells them.

mod message;
mod run;

use askama::Template;
use axum::http::StatusCode;
use chrono::{Days, NaiveDate, Utc};
use renar_api_shared::{Fields, Route, Text};

use crate::acting::Acting;
use crate::html::{Frame, show};
use crate::route::{Visit, form, page};
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::usage::about;
use message::{LANGUAGES, Message};
use run::{LastRun, run_now, start};

/// The day the texts are from.
const DATED: NaiveDate = NaiveDate::from_ymd_opt(2026, 11, 23).expect("a day");
/// They apply to an account so long after it was told.
const NOTICE: Days = Days::new(30);

struct Preview {
    language: &'static str,
    message: Message,
}

#[derive(Template)]
#[template(path = "site/legal.html")]
struct LegalPage<'a> {
    frame: Frame<'a>,
    note: &'static str,
    last_run: String,
    dated: NaiveDate,
    to_tell: String,
    due: i64,
    days: u64,
    previews: Vec<Preview>,
}

impl LegalPage<'_> {
    fn left(&self) -> String {
        format!("{} to tell", self.to_tell)
    }
}

pub fn routes() -> [Route; 2] {
    [
        page("/admin/legal-notices", read),
        form("/admin/legal-notices/send", send),
    ]
}

async fn page_with(visit: &Visit, (status, note): (StatusCode, &'static str)) -> Shown {
    let counted = visit.app.database.begin().await?.count_untold(DATED).await;
    let untold = counted?;
    let applies_on = Utc::now().date_naive() + NOTICE;
    let preview = |language| Preview {
        language,
        message: Message::new(language, "username", applies_on),
    };
    let page = LegalPage {
        frame: Frame {
            root: visit.root(),
            title: "Legal notices",
            icon: "&#x2696;&#xFE0F;",
        },
        note,
        last_run: visit.app.memory::<LastRun>().told(),
        dated: DATED,
        to_tell: about(&untold.accounts, &untold.is_estimate),
        due: untold.mails,
        days: 30,
        previews: LANGUAGES.into_iter().map(preview).collect(),
    };
    show(status, &page)
}

async fn read(visit: Visit, _admin: Admin) -> Shown {
    page_with(&visit, (StatusCode::OK, "")).await
}

async fn send(mut visit: Visit, admin: Admin) -> Shown {
    let mut form = std::mem::replace(&mut visit.form, Fields::none());
    let is_confirmed = form.or("confirm", &Text::any(), String::new()) == "yes";
    form.finish()?;
    if !is_confirmed {
        let note = "Tick the box to confirm the text was approved.";
        return page_with(&visit, (StatusCode::UNPROCESSABLE_ENTITY, note)).await;
    }
    visit.acting(&admin).tell_everyone();
    Ok(visit.go_to("/legal-notices"))
}

impl Acting<'_> {
    /// Starts telling every account of the new legal texts that wasn't told yet. It goes on by
    /// itself, and how it went is on the page.
    pub fn tell_everyone(self) {
        tracing::warn!("admin {} started sending the legal notices", self.who);
        start(self.app);
    }

    /// The same, but it is done when this ends, which gives how it went in words.
    ///
    /// # Errors
    ///
    /// When the database fails. Whoever was told before that stays told.
    pub async fn tell_everyone_now(self) -> Result<String, Stop> {
        tracing::warn!("admin {} started sending the legal notices", self.who);
        Ok(run_now(self.app).await?.told())
    }
}
