/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.616026
+ Revised: 	2026/12/25 20:06:23.241789
*/

//! `user-ban`, `user-unban`, `user-review-whitelist` and `user-review-unwhitelist`: moderation of a
//! whole account.

use renar_api_panel::{BREACHES, Ruling, quoted};
use renar_platform_database::panel::Reason;

use super::arguments::{Given, Options, choice};
use super::{Called, Command, Refusal, Said, needed};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "user-ban",
        takes: "USERNAME --reason RULE [--details TEXT]",
        about: "Suspend an account and e-mail it the reasons.",
        work: |called| Box::pin(ban(called)),
    },
    Command {
        name: "user-unban",
        takes: "USERNAME",
        about: "Lift an account's suspension.",
        work: |called| Box::pin(unban(called)),
    },
    Command {
        name: "user-review-whitelist",
        takes: "USERNAME",
        about: "Let an account post reviews.",
        work: |called| Box::pin(allow_reviews(called)),
    },
    Command {
        name: "user-review-unwhitelist",
        takes: "USERNAME [--reason RULE] [--details TEXT]",
        about: "Take an account's right to post reviews away.",
        work: |called| Box::pin(forbid_reviews(called)),
    },
];

/// What a moderation measure takes.
pub const MEASURE: Options = Options {
    switches: &[],
    values: &["--reason", "--details"],
};

/// The rule that was broken and the facts. Without a rule it is routine work, not a measure.
pub fn ruling(given: &Given<'_>) -> Result<Ruling, Refusal> {
    let breaches = BREACHES.map(Reason::name);
    let reason = given.value("--reason");
    let reason = reason.map(|reason| choice("--reason", reason, &breaches));
    Ok(Ruling {
        reason: reason.transpose()?.unwrap_or_default().to_owned(),
        details: given.value("--details").unwrap_or_default().to_owned(),
    })
}

/// The same for what is always a measure.
pub fn breach(given: &Given<'_>) -> Result<Ruling, Refusal> {
    needed("--reason", given.value("--reason"))?;
    ruling(given)
}

async fn ban(called: Called) -> Said {
    let given = called.read(MEASURE)?;
    let username = given.only("username")?;
    let ruling = breach(&given)?;
    let acting = called.acting().await?;
    let user = acting.account_named(username).await?;
    acting.ban(user.id.into(), &ruling).await?;
    Ok(format!(
        "Banned {} (id {}).",
        quoted(&user.username),
        user.id
    ))
}

async fn unban(called: Called) -> Said {
    let (acting, user) = called.user().await?;
    acting.unban(user.id.into()).await?;
    let name = quoted(&user.username);
    Ok(format!("Unbanned {name} (id {}).", user.id))
}

async fn allow_reviews(called: Called) -> Said {
    let (acting, user) = called.user().await?;
    acting.allow_reviews(user.id.into()).await?;
    let name = quoted(&user.username);
    Ok(format!("{name} (id {}) may post reviews.", user.id))
}

async fn forbid_reviews(called: Called) -> Said {
    let given = called.read(MEASURE)?;
    let username = given.only("username")?;
    let ruling = ruling(&given)?;
    let acting = called.acting().await?;
    let user = acting.account_named(username).await?;
    acting.forbid_reviews(user.id.into(), &ruling).await?;
    let name = quoted(&user.username);
    Ok(format!(
        "{name} (id {}) may no longer post reviews.",
        user.id
    ))
}
