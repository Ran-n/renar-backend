/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.303751
+ Revised: 	2026/12/25 20:06:22.986437
*/

//! `user-list`: every account with what it holds.

use renar_platform_database::upkeep::AccountRow;

use super::arguments::Options;
use super::{Called, Command, Said};

pub const COMMANDS: &[Command] = &[Command {
    name: "user-list",
    takes: "[--unused]",
    about: "List every account with its activity.",
    work: |called| Box::pin(list(called)),
}];

const LIST: Options = Options {
    switches: &["--unused"],
    values: &[],
};

fn flags(row: &AccountRow) -> String {
    let marks = [
        row.role.as_deref(),
        (!row.email_confirmed).then_some("unconfirmed"),
        row.banned.then_some("banned"),
        row.is_leaving.then_some("deleting"),
    ];
    marks.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

fn line(row: &AccountRow, width: usize) -> String {
    let day = "%Y-%m-%d";
    let active = row.last_active_at;
    let active = active.map_or_else(|| "never".to_owned(), |at| at.format(day).to_string());
    let made = row.created_at.format(day);
    let line = format!(
        "{:>6}  {:<width$}  {made}  {active:<10}  {:>6} {:>7} {:>8} {:>5} {:>6}  {}",
        row.id,
        row.username,
        row.titles,
        row.reviews,
        row.comments,
        row.lists,
        row.logins,
        flags(row),
    );
    line.trim_end().to_owned()
}

async fn list(called: Called) -> Said {
    let given = called.read(LIST)?;
    let [] = given.at_most()?;
    let only_unused = given.has("--unused");
    let mut rows = called.app.database.accounts_held().await?;
    rows.retain(|row| !only_unused || row.is_unused());
    if rows.is_empty() {
        let none = if only_unused {
            "No unused account."
        } else {
            "No account."
        };
        return Ok(none.to_owned());
    }
    let widths = rows.iter().map(|row| row.username.chars().count());
    let width = widths.max().unwrap_or_default().max(8);
    let head = format!(
        "{:>6}  {:<width$}  created     active      titles reviews comments lists logins  flags",
        "id", "username"
    );
    let lines = rows.iter().map(|row| line(row, width));
    Ok(std::iter::once(head)
        .chain(lines)
        .collect::<Vec<_>>()
        .join("\n"))
}
