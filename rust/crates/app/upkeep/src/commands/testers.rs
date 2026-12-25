/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.400344
+ Revised: 	2026/12/25 18:37:27.400344
*/

//! `tester-list`. The addresses are shown, never logged.

use renar_platform_database::upkeep::Tester;

use super::{Called, Said};

pub async fn list(called: Called) -> Said {
    let [] = called.at_most()?;
    let testers = called.app.database.testers().await?;
    if testers.is_empty() {
        return Ok("No testers yet. Add one with: tester-add <e-mail>".to_owned());
    }
    let line = |tester| match tester {
        Tester::Joined(email, name, since) => {
            format!("{email}  {name}  since {}", since.format("%Y-%m-%d"))
        }
        Tester::Waiting(email, since) => {
            format!("{email}  waiting since {}", since.format("%Y-%m-%d"))
        }
    };
    let lines: Vec<String> = testers.into_iter().map(line).collect();
    Ok(lines.join("\n"))
}
