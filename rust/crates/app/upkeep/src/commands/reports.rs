/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.663664
+ Revised: 	2026/12/26 01:26:07.931008
*/

//! `comment-delete`, `comment-dismiss`, `review-delete`, `review-dismiss`, `profile-dismiss` and
//! `decision-resend`: what somebody reported, and the letters about it.

use chrono::{TimeDelta, Utc};
use renar_api_panel::{Acting, Judge, Ruling, quoted};
use renar_platform_database::panel::{Decision, Outcome, Reason};

use super::arguments::{Given, Options};
use super::measures::{MEASURE, breach};
use super::{Called, Command, Refusal, Said, number, refused};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "comment-delete",
        takes: "ID --reason RULE [--details TEXT]",
        about: "Remove a comment and e-mail its author the reasons.",
        work: |called| Box::pin(delete_comment(called)),
    },
    Command {
        name: "comment-dismiss",
        takes: "ID [--details TEXT]",
        about: "Keep a reported comment and clear its reports.",
        work: |called| Box::pin(dismiss_comment(called)),
    },
    Command {
        name: "review-delete",
        takes: "ID --reason RULE [--details TEXT]",
        about: "Remove a review and e-mail its author the reasons.",
        work: |called| Box::pin(delete_review(called)),
    },
    Command {
        name: "review-dismiss",
        takes: "ID [--details TEXT]",
        about: "Keep a reported review and clear its reports.",
        work: |called| Box::pin(dismiss_review(called)),
    },
    Command {
        name: "profile-dismiss",
        takes: "USERNAME [--details TEXT]",
        about: "Clear the reports on an account's profile.",
        work: |called| Box::pin(dismiss_profile(called)),
    },
    Command {
        name: "decision-resend",
        takes: "ID",
        about: "Send a decision's statement of reasons again.",
        work: |called| Box::pin(resend(called)),
    },
];

const DISMISSAL: Options = Options {
    switches: &[],
    values: &["--details"],
};
/// How long the running server may take to send a letter, in minutes. A command can't see what the
/// server is sending.
const SENDING: i64 = 15;

fn no_breach(given: &Given<'_>) -> Ruling {
    Ruling {
        reason: Reason::NoBreach.name().to_owned(),
        details: given.value("--details").unwrap_or_default().to_owned(),
    }
}

fn id_of(given: &Given<'_>) -> Result<i64, Refusal> {
    let [id] = given.at_most()?;
    number("id", id)
}

/// Refuses a comment that isn't there.
async fn find_comment(called: &Called, id: i64) -> Result<(), Refusal> {
    let mut work = called.app.database.begin().await?;
    let found = work.hold_comment(id).await?.map(drop);
    found.ok_or_else(|| refused(format!("no comment has id {id}")))
}

/// Refuses a review that isn't there.
async fn find_review(called: &Called, id: i64) -> Result<(), Refusal> {
    let mut work = called.app.database.begin().await?;
    let found = work.hold_review(id).await?.map(drop);
    found.ok_or_else(|| refused(format!("no review has id {id}")))
}

/// The operator, who may take down what anybody wrote.
const fn operator<'a>(by: Acting<'a>, ruling: &'a Ruling) -> Judge<'a> {
    Judge {
        by,
        ruling,
        moderator: None,
    }
}

async fn delete_comment(called: Called) -> Said {
    let given = called.read(MEASURE)?;
    let (id, ruling) = (id_of(&given)?, breach(&given)?);
    let by = called.acting().await?;
    find_comment(&called, id).await?;
    let ruling = &ruling;
    let author = operator(by, ruling).remove_comment(id).await?;
    Ok(format!("Removed comment {id} (author id {author})."))
}

async fn dismiss_comment(called: Called) -> Said {
    let given = called.read(DISMISSAL)?;
    let (id, ruling) = (id_of(&given)?, &no_breach(&given));
    let by = called.acting().await?;
    find_comment(&called, id).await?;
    let told = operator(by, ruling).clear_comment(id).await?;
    Ok(format!("Dismissed {told} report(s) on comment {id}."))
}

async fn delete_review(called: Called) -> Said {
    let given = called.read(MEASURE)?;
    let (id, ruling) = (id_of(&given)?, breach(&given)?);
    let by = called.acting().await?;
    find_review(&called, id).await?;
    let ruling = &ruling;
    let author = operator(by, ruling).remove_review(id).await?;
    Ok(format!("Removed review {id} (author id {author})."))
}

async fn dismiss_review(called: Called) -> Said {
    let given = called.read(DISMISSAL)?;
    let (id, ruling) = (id_of(&given)?, &no_breach(&given));
    let by = called.acting().await?;
    find_review(&called, id).await?;
    let told = operator(by, ruling).clear_review(id).await?;
    Ok(format!("Dismissed {told} report(s) on review {id}."))
}

async fn dismiss_profile(called: Called) -> Said {
    let given = called.read(DISMISSAL)?;
    let (username, ruling) = (given.only("username")?, &no_breach(&given));
    let by = called.acting().await?;
    let user = by.account_named(username).await?;
    let told = operator(by, ruling).clear_profile(user.id.into()).await?;
    let (name, id) = (quoted(&user.username), user.id);
    Ok(format!(
        "Dismissed {told} report(s) on the profile of {name} (id {id})."
    ))
}

async fn decision(called: &Called, id: i64) -> Result<Option<Decision>, Refusal> {
    Ok(called.app.database.begin().await?.decision(id).await?)
}

async fn resend(called: Called) -> Said {
    let id = id_of(&called.read(Options::default())?)?;
    let is_on_its_way = |decision: &Decision| {
        let since = Utc::now() - decision.created_at;
        decision.email_status == Outcome::Pending && since < TimeDelta::minutes(SENDING)
    };
    if decision(&called, id)
        .await?
        .as_ref()
        .is_some_and(is_on_its_way)
    {
        return Err(refused(format!(
            "the server may still be sending it; try again in {SENDING} minutes"
        )));
    }
    called.acting().await?.resend(id).await?;
    // Only then is it known what became of the letter.
    called.app.settled().await;
    let decision = decision(&called, id).await?;
    let decision = decision.ok_or_else(|| refused("Decision not found"))?;
    let status = decision.email_status.name();
    Ok(format!(
        "Sent the statement of decision {id} again: {status}."
    ))
}
