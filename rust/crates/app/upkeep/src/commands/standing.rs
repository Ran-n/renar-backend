/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:03.551754
+ Revised: 	2026/12/25 20:06:23.745175
*/

//! `user-verify`, `user-unverify`, `user-verify-deny` and `user-premium`: what an account may show
//! beside its name.

use chrono::NaiveDate;
use renar_api_panel::{Grant, is_forever, quoted};
use renar_model_library::iso_date;
use renar_platform_database::panel::Verdict;

use super::arguments::{Given, Options};
use super::{Called, Command, Refusal, Said, number, wrong};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "user-verify",
        takes: "USERNAME",
        about: "Give an account the verified badge.",
        work: |called| Box::pin(judge(called, Verdict::Granted)),
    },
    Command {
        name: "user-unverify",
        takes: "USERNAME",
        about: "Take an account's verified badge away.",
        work: |called| Box::pin(judge(called, Verdict::Revoked)),
    },
    Command {
        name: "user-verify-deny",
        takes: "USERNAME",
        about: "Turn down an account's verification request.",
        work: |called| Box::pin(judge(called, Verdict::Denied)),
    },
    Command {
        name: "user-premium",
        takes: "USERNAME (--days DAYS | --until YYYY-MM-DD | --forever | --revoke)",
        about: "Give an account premium time, or take it away.",
        work: |called| Box::pin(premium(called)),
    },
];

async fn judge(called: Called, verdict: Verdict) -> Said {
    let (acting, user) = called.user().await?;
    acting.judge_verified(user.id.into(), verdict).await?;
    let (name, id) = (quoted(&user.username), user.id);
    Ok(match verdict {
        Verdict::Granted => format!("{name} (id {id}) is verified."),
        Verdict::Revoked => format!("{name} (id {id}) is no longer verified."),
        Verdict::Denied => format!("Turned down the verification request of {name} (id {id})."),
    })
}

const PREMIUM: Options = Options {
    switches: &["--forever", "--revoke"],
    values: &["--days", "--until"],
};

fn day(typed: &str) -> Result<NaiveDate, Refusal> {
    let why = || format!("argument --until: invalid fromisoformat value: '{typed}'");
    iso_date(typed).ok_or_else(|| wrong(why()))
}

/// How long to give; nothing when it is to be taken away. One of the four has to be there.
fn grant(given: &Given<'_>) -> Result<Option<Grant>, Refusal> {
    let options = ["--days", "--until", "--forever", "--revoke"];
    let there: Vec<_> = options.iter().filter(|name| given.has(name)).collect();
    match there.as_slice() {
        [] => {
            let options = options.join(" ");
            let why = format!("one of the arguments {options} is required");
            return Err(wrong(why));
        }
        [_] => {}
        [first, second, ..] => {
            let why = format!("argument {second}: not allowed with argument {first}");
            return Err(wrong(why));
        }
    }
    let days = given.value("--days");
    let days = days.map(|days| number("--days", Some(days))).transpose()?;
    let until = given.value("--until").map(day).transpose()?;
    Ok((!given.has("--revoke")).then(|| Grant {
        days,
        until,
        forever: given.has("--forever"),
    }))
}

async fn premium(called: Called) -> Said {
    let given = called.read(PREMIUM)?;
    let username = given.only("username")?;
    let grant = grant(&given)?;
    let acting = called.acting().await?;
    let user = acting.account_named(username).await?;
    let (name, id) = (quoted(&user.username), user.id);
    let Some(grant) = grant else {
        acting.revoke_premium(id.into()).await?;
        return Ok(format!("{name} (id {id}) has no premium."));
    };
    let until = acting.grant_premium(id.into(), &grant).await?;
    if is_forever(until) {
        return Ok(format!("{name} (id {id}) has premium forever."));
    }
    let until = until.format("%Y-%m-%d %H:%M");
    Ok(format!("{name} (id {id}) has premium until {until} UTC."))
}
