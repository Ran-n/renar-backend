/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:25:11.405962
+ Revised: 	2026/12/29 19:45:26.897199
*/

//! `/admin/leaks`: the episodes that seem to have got out before their air date, which an admin opens or
//! refuses, and adding one by hand.

use askama::Template;
use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{ApiError, Fields, Route, Text, Whole};
use renar_platform_database::leaks::{Decider, EpisodeKey, ListedLeak};

use crate::acting::Acting;
use crate::html::{Frame, show_ok};
use crate::route::{Visit, button, form, page};
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::target::{not_there, refused};

/// What a number of a title, a season or an episode may be.
const NUMBER: Whole = Whole::between(1, i32::MAX as i64);
const UNPROCESSABLE: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

#[derive(Template)]
#[template(path = "site/leaks.html")]
struct LeaksPage<'a> {
    frame: Frame<'a>,
    waiting: Vec<ListedLeak>,
    open: Vec<ListedLeak>,
    /// Why nobody is asked, if so.
    silent: Option<String>,
}

pub fn routes() -> [Route; 4] {
    [
        page("/admin/leaks", read),
        form("/admin/leaks/add", add),
        button("/admin/leaks/{title_id}/{season}/{episode}/open", open),
        button("/admin/leaks/{title_id}/{season}/{episode}/refuse", refuse),
    ]
}

/// `Larkhollow S01E02`.
fn named(leak: &ListedLeak) -> String {
    let (title, season, number) = (&leak.title, leak.season, leak.number);
    format!("{title} S{season:02}E{number:02}")
}

async fn read(visit: Visit, admin: Admin) -> Shown {
    let leaks = visit.acting(&admin).leaks().await?;
    let (waiting, open) = leaks.into_iter().partition(|leak| leak.opened_at.is_none());
    show_ok(&LeaksPage {
        frame: Frame {
            root: visit.root(),
            title: "Leaks",
            icon: include_str!("../templates/icons/leaks.svg"),
        },
        waiting,
        open,
        silent: visit.app.leaks.as_ref().err().map(ToString::to_string),
    })
}

fn whole(fields: &mut Fields, name: &'static str) -> i32 {
    i32::try_from(fields.required(name, &NUMBER)).unwrap_or_default()
}

/// The episode of the address.
fn episode(visit: &Visit) -> Result<EpisodeKey, Stop> {
    let mut path = visit.call.path();
    let key = EpisodeKey {
        title_id: whole(&mut path, "title_id"),
        season: whole(&mut path, "season"),
        number: whole(&mut path, "episode"),
    };
    path.finish()?;
    Ok(key)
}

async fn open(visit: Visit, admin: Admin) -> Shown {
    let key = episode(&visit)?;
    visit.acting(&admin).open_leak(key).await?;
    Ok(visit.go_to("/leaks"))
}

async fn refuse(visit: Visit, admin: Admin) -> Shown {
    let key = episode(&visit)?;
    visit.acting(&admin).refuse_leak(key).await?;
    Ok(visit.go_to("/leaks"))
}

async fn add(mut visit: Visit, admin: Admin) -> Shown {
    let mut form = std::mem::replace(&mut visit.form, Fields::none());
    let series = form.required("series", &Text::any());
    let (season, number) = (whole(&mut form, "season"), whole(&mut form, "episode"));
    form.finish()?;
    let acting = visit.acting(&admin);
    let key = EpisodeKey {
        title_id: acting.series(&series).await?,
        season,
        number,
    };
    acting.open_leak(key).await?;
    Ok(visit.go_to("/leaks"))
}

impl Acting<'_> {
    /// The leaks that wait and then those that are open.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn leaks(self) -> Result<Vec<ListedLeak>, Stop> {
        let mut work = self.app.database.begin().await?;
        Ok(work.listed_leaks().await?)
    }

    /// The number of the series that is meant by its number or its name.
    ///
    /// # Errors
    ///
    /// When there is none, or more than one: their numbers are in the answer.
    pub async fn series(self, meant: &str) -> Result<i32, Stop> {
        let mut work = self.app.database.begin().await?;
        let found = work.series_named(meant.trim()).await?;
        match found.as_slice() {
            [] => Err(not_there("No series has this number or name")),
            [one] => Ok(one.id),
            many => {
                let many = many.iter().map(|one| {
                    let year = one
                        .year
                        .map_or("no year".to_owned(), |year| year.to_string());
                    format!("{} ({}, {year})", one.id, one.title)
                });
                let many = many.collect::<Vec<_>>().join(", ");
                let why = format!("Several series have this name. Give the number of one: {many}");
                Err(ApiError::Explained(StatusCode::CONFLICT, why).into())
            }
        }
    }

    /// Opens a leak, whether it was found or not: from now on the episode counts as out for whoever shows
    /// leaks. One that is open already stays as it is.
    ///
    /// # Errors
    ///
    /// When there is no such episode, or it has aired.
    pub async fn open_leak(self, episode: EpisodeKey) -> Result<(), Stop> {
        let mut work = self.app.database.begin().await?;
        let Some(day) = work.day_of(episode).await? else {
            return Err(not_there("That series has no such episode"));
        };
        if day.is_some_and(|day| day <= Utc::now().date_naive()) {
            return Err(refused(UNPROCESSABLE, "That episode has already aired"));
        }
        let by = Decider::Operator(self.who.id);
        if work.open_leak(episode, (None, by)).await? {
            work.commit().await?;
            self.log("opened", episode);
        }
        Ok(())
    }

    /// Refuses a leak that waits, or closes one that is open. What was watched stays; the badges it gave go.
    ///
    /// # Errors
    ///
    /// When there is no such leak.
    pub async fn refuse_leak(self, episode: EpisodeKey) -> Result<(), Stop> {
        let mut work = self.app.database.begin().await?;
        let by = Decider::Operator(self.who.id);
        if !work.refuse_leak(episode, by).await? {
            return Err(not_there("No such leak waits or is open"));
        }
        work.commit().await?;
        self.log("refused", episode);
        Ok(())
    }

    fn log(self, done: &str, episode: EpisodeKey) {
        let (title, season, number) = (episode.title_id, episode.season, episode.number);
        let who = self.who;
        tracing::info!("admin={who} {done} the leak of title {title} S{season:02}E{number:02}");
    }
}
