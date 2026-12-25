/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.347757
+ Revised: 	2026/12/25 20:06:23.035243
*/

//! `user-create`, `user-password`, `user-edit`, `user-delete`, `user-cancel-deletion` and
//! `user-reset-onboarding`: an account, its name, its address and its password.

use renar_api_panel::{Edit, quoted};

use super::arguments::Options;
use super::console::MAKE_PASSWORD;
use super::measures::{MEASURE, ruling};
use super::{Called, Command, Said, needed, wrong};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "user-create",
        takes: "USERNAME EMAIL [--generate-password]",
        about: "Make an account, as the server's operator.",
        work: |called| Box::pin(create(called)),
    },
    Command {
        name: "user-password",
        takes: "USERNAME [--generate-password]",
        about: "Set a new password for an account.",
        work: |called| Box::pin(password(called)),
    },
    Command {
        name: "user-edit",
        takes: "USERNAME [--username NAME] [--email EMAIL] [--reason RULE] [--details TEXT]",
        about: "Change an account's username or e-mail address.",
        work: |called| Box::pin(edit(called)),
    },
    Command {
        name: "user-delete",
        takes: "USERNAME [--reason RULE] [--details TEXT] [--yes]",
        about: "Delete an account and all its data.",
        work: |called| Box::pin(delete(called)),
    },
    Command {
        name: "user-cancel-deletion",
        takes: "USERNAME",
        about: "Stop an account's pending deletion.",
        work: |called| Box::pin(cancel_deletion(called)),
    },
    Command {
        name: "user-reset-onboarding",
        takes: "USERNAME",
        about: "Show an account the welcome screens again.",
        work: |called| Box::pin(reset_onboarding(called)),
    },
];

const PASSWORD: Options = Options {
    switches: &[MAKE_PASSWORD],
    values: &[],
};
const EDIT: Options = Options {
    switches: &[],
    values: &["--username", "--email", "--reason", "--details"],
};
const DELETE: Options = Options {
    switches: &["--yes"],
    ..MEASURE
};

async fn create(called: Called) -> Said {
    let given = called.read(PASSWORD)?;
    let [username, email] = given.at_most()?;
    let (username, email) = (needed("username", username)?, needed("email", email)?);
    let password = called.console.password(&given)?;
    let acting = called.acting().await?;
    let made = acting.create_account((username, email), &password.text);
    let (id, name) = made.await?;
    let done = format!("Created account {} (id {id}).", quoted(&name));
    Ok(password.told(done))
}

async fn password(called: Called) -> Said {
    let given = called.read(PASSWORD)?;
    let username = given.only("username")?;
    let acting = called.acting().await?;
    let user = acting.account_named(username).await?;
    let password = called.console.password(&given)?;
    acting
        .set_password(user.id.into(), password.text.clone())
        .await?;
    let name = quoted(&user.username);
    let done = format!("Set a new password for {name} (id {}).", user.id);
    Ok(password.told(done))
}

async fn edit(called: Called) -> Said {
    let given = called.read(EDIT)?;
    let username = given.only("username")?;
    let edit = Edit {
        username: given.value("--username").map(str::to_owned),
        email: given.value("--email").map(str::to_owned),
        ruling: ruling(&given)?,
    };
    if edit.username.is_none() && edit.email.is_none() {
        return Err(wrong("give --username, --email or both"));
    }
    let acting = called.acting().await?;
    let id = acting.account_named(username).await?.id;
    acting.edit_account(id.into(), &edit).await?;
    let now = called.app.database.begin().await?.account(id).await?;
    // Only somebody who deleted it in between leaves nothing to show.
    let now = now.map(|user| format!(" is now {} <{}>", quoted(&user.username), user.email));
    Ok(format!("Account id {id}{}.", now.unwrap_or_default()))
}

async fn delete(called: Called) -> Said {
    let given = called.read(DELETE)?;
    let username = given.only("username")?;
    let ruling = ruling(&given)?;
    let acting = called.acting().await?;
    let user = acting.account_named(username).await?;
    if !given.has("--yes") {
        called.console.confirm(&user.username, "username")?;
    }
    acting.delete_account(user.id.into(), &ruling).await?;
    let (name, id) = (quoted(&user.username), user.id);
    Ok(format!(
        "Deleted account {name} (id {id}) and all its data."
    ))
}

async fn cancel_deletion(called: Called) -> Said {
    let (acting, user) = called.user().await?;
    acting.keep_account(user.id.into()).await?;
    let (name, id) = (quoted(&user.username), user.id);
    Ok(format!("{name} (id {id}) is no longer to be deleted."))
}

async fn reset_onboarding(called: Called) -> Said {
    let (acting, user) = called.user().await?;
    acting.repeat_welcome(user.id.into()).await?;
    let (name, id) = (quoted(&user.username), user.id);
    Ok(format!(
        "{name} (id {id}) sees the welcome screens at the next start."
    ))
}
