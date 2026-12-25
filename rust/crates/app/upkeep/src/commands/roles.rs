/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.705736
+ Revised: 	2026/12/25 20:06:23.338771
*/

//! `admin-grant`, `admin-revoke`, `admin-list` and `admin-reset-totp`: who has a role in the panel.
//! The first admin can be made in no other way.

use renar_platform_database::panel::PanelRole;

use super::arguments::{Options, choice};
use super::{Called, Command, Said, needed, wrong};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "admin-grant",
        takes: "USERNAME (admin|moderator)",
        about: "Give an account a role in the admin panel.",
        work: |called| Box::pin(grant(called)),
    },
    Command {
        name: "admin-revoke",
        takes: "USERNAME",
        about: "Take an account's admin panel role away.",
        work: |called| Box::pin(revoke(called)),
    },
    Command {
        name: "admin-list",
        takes: "",
        about: "List the accounts with an admin panel role.",
        work: |called| Box::pin(list(called)),
    },
    Command {
        name: "admin-reset-totp",
        takes: "USERNAME",
        about: "Clear an account's authenticator (a lost phone), with a role or not.",
        work: |called| Box::pin(reset_authenticator(called)),
    },
];

async fn grant(called: Called) -> Said {
    let [username, role] = called.at_most()?;
    let (username, role) = (needed("username", username)?, needed("role", role)?);
    let roles: Vec<_> = PanelRole::ALL.iter().map(|role| role.name()).collect();
    let role = PanelRole::named(choice("role", role, &roles)?);
    let role = role.ok_or_else(|| wrong("argument role: invalid choice"))?;
    Ok(called.acting().await?.grant_role(username, role).await?)
}

async fn revoke(called: Called) -> Said {
    let username = called.read(Options::default())?.only("username")?;
    Ok(called.acting().await?.revoke_role(username).await?)
}

async fn reset_authenticator(called: Called) -> Said {
    let username = called.read(Options::default())?.only("username")?;
    let acting = called.acting().await?;
    Ok(acting.reset_authenticator(username).await?)
}

async fn list(called: Called) -> Said {
    let [] = called.at_most()?;
    let mut work = called.app.database.begin().await?;
    let holders = work.everyone_with_a_role().await?;
    if holders.is_empty() {
        let none = "No account has an admin role. Grant one with: admin-grant <username> admin";
        return Ok(none.to_owned());
    }
    let widths = holders.iter().map(|(name, ..)| name.chars().count());
    let width = widths.max().unwrap_or_default();
    let line = |(name, role, since): &(String, String, chrono::DateTime<chrono::Utc>)| {
        let since = since.format("%Y-%m-%d %H:%M");
        format!("{name:<width$}  {role:<9}  since {since} UTC")
    };
    Ok(holders.iter().map(line).collect::<Vec<_>>().join("\n"))
}
