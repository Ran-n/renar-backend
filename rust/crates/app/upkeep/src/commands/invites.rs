/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.536589
+ Revised: 	2026/12/26 20:20:29.791929
*/

//! `invite-create`, `invite-list`, `invite-revoke`, `invite-restore`, `invite-restore-expiry`,
//! `invite-reset-uses` and `invite-delete`. A code is shown, never logged: whoever has it can sign
//! up.

use std::cmp::Reverse;

use renar_api_panel::{invite_until, invite_uses};
use renar_platform_database::Invite;
use renar_platform_database::panel::InviteChange;

use super::arguments::Options;
use super::{Called, Command, Refusal, Said, refused};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "invite-create",
        takes: "[--max-uses USES] [--expires WHEN]",
        about: "Make a registration invite code.",
        work: |called| Box::pin(create(called)),
    },
    Command {
        name: "invite-list",
        takes: "",
        about: "List the registration invite codes.",
        work: |called| Box::pin(list(called)),
    },
    Command {
        name: "invite-revoke",
        takes: "CODE",
        about: "Stop an invite code from working.",
        work: |called| Box::pin(change(called, InviteChange::Revoke)),
    },
    Command {
        name: "invite-restore",
        takes: "CODE",
        about: "Undo the revoke of an invite code.",
        work: |called| Box::pin(change(called, InviteChange::Restore)),
    },
    Command {
        name: "invite-restore-expiry",
        takes: "CODE [--expires WHEN]",
        about: "Give an expired invite code a new expiry and no uses.",
        work: |called| Box::pin(renew(called)),
    },
    Command {
        name: "invite-reset-uses",
        takes: "CODE",
        about: "Set an invite code's use count back to 0.",
        work: |called| Box::pin(change(called, InviteChange::ResetUses)),
    },
    Command {
        name: "invite-delete",
        takes: "CODE [--yes]",
        about: "Remove an invite code for good.",
        work: |called| Box::pin(delete(called)),
    },
];

const CREATE: Options = Options {
    switches: &[],
    values: &["--max-uses", "--expires"],
};
const RENEW: Options = Options {
    switches: &[],
    values: &["--expires"],
};
const DELETE: Options = Options {
    switches: &["--yes"],
    values: &[],
};

/// How long the codes were that could begin with a dash.
const OLD_CODE: usize = 14;

fn is_old_code(word: &str) -> bool {
    let is_sign = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
    word.starts_with('-') && word.len() == OLD_CODE && word.bytes().all(is_sign)
}

/// The same call with an old code that begins with a dash behind `--`, so that it isn't read as an
/// option.
fn with_old_code(mut called: Called) -> Called {
    if called.arguments.iter().any(|word| word == "--") {
        return called;
    }
    let words = std::mem::take(&mut called.arguments).into_iter();
    let (codes, mut words): (Vec<_>, Vec<_>) = words.partition(|word| is_old_code(word));
    words.push("--".to_owned());
    words.extend(codes);
    called.arguments = words;
    called
}

fn described(code: &str, invite: &Invite) -> String {
    let most = invite.max_uses;
    let most = most.map_or_else(|| "unlimited".to_owned(), |most| most.to_string());
    let until = invite.expires_at.map_or_else(
        || "never".to_owned(),
        |until| format!("{} UTC", until.format("%Y-%m-%d %H:%M")),
    );
    let state = if invite.revoked { "revoked" } else { "active" };
    let (id, uses) = (invite.id, invite.uses);
    format!("{code}  id {id}  {state}  uses {uses}/{most}  expires {until}")
}

async fn invite(called: &Called, code: &str) -> Result<Invite, Refusal> {
    let mut work = called.app.database.begin().await?;
    let found = work.lock_invite(code).await?;
    found.ok_or_else(|| refused("no invite code is that one"))
}

async fn create(called: Called) -> Said {
    let given = called.read(CREATE)?;
    let [] = given.at_most()?;
    let uses = invite_uses(given.value("--max-uses"))?;
    let until = invite_until(given.value("--expires"))?;
    let code = called.acting().await?.add_invite(uses, until).await?;
    Ok(described(&code, &invite(&called, &code).await?))
}

async fn list(called: Called) -> Said {
    let [] = called.at_most()?;
    let mut invites = called.app.database.begin().await?.invites().await?;
    if invites.is_empty() {
        return Ok("No invite codes yet. Make one with: invite-create".to_owned());
    }
    invites.sort_by_key(|invite| Reverse((invite.created_at, invite.id)));
    let lines = invites.into_iter().map(|listed| {
        let invite = Invite {
            id: listed.id,
            max_uses: listed.max_uses,
            uses: listed.uses,
            expires_at: listed.expires_at,
            revoked: listed.revoked,
        };
        described(&listed.code, &invite)
    });
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

/// Changes a code and shows what it is now.
async fn changed(called: &Called, code: &str, change: InviteChange) -> Said {
    let id = invite(called, code).await?.id;
    let acting = called.acting().await?;
    acting.change_invite(id.into(), change).await?;
    Ok(described(code, &invite(called, code).await?))
}

async fn change(called: Called, change: InviteChange) -> Said {
    let called = with_old_code(called);
    let code = called.read(Options::default())?.only("code")?;
    changed(&called, code, change).await
}

async fn renew(called: Called) -> Said {
    let called = with_old_code(called);
    let given = called.read(RENEW)?;
    let code = given.only("code")?;
    // A code that isn't there is told before a day that can't be read.
    invite(&called, code).await?;
    let until = invite_until(given.value("--expires"))?;
    changed(&called, code, InviteChange::Renew(until)).await
}

async fn delete(called: Called) -> Said {
    let called = with_old_code(called);
    let given = called.read(DELETE)?;
    let code = given.only("code")?;
    let id = invite(&called, code).await?.id;
    if !given.has("--yes") {
        called.console.confirm(code, "code")?;
    }
    let acting = called.acting().await?;
    acting
        .change_invite(id.into(), InviteChange::Delete)
        .await?;
    Ok(format!("Deleted invite code id {id}."))
}
