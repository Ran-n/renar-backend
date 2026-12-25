/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:27:26.026619
+ Revised: 	2026/12/26 00:37:16.447889
*/

//! Whether the server's account owns what a migration may change. The same check as
//! `alembic/preflight.py`: a restored database once left functions with another owner, and the
//! next migration broke halfway.

use sqlx::PgConnection;

use super::SchemaError;
use crate::{Database, Failure};

const FOREIGN: &str = include_str!("foreign.sql");

/// Something another account owns.
#[derive(Debug, sqlx::FromRow)]
struct Foreign {
    kind: String,
    name: String,
    owner: String,
}

fn told(foreign: &[Foreign], account: &str) -> String {
    let count = foreign.len();
    let list = foreign.iter().map(|one| {
        let Foreign { kind, name, owner } = one;
        format!("  {kind} {name} (owner {owner})\n")
    });
    let list: String = list.collect();
    let fixes = foreign.iter().map(|one| {
        let Foreign { kind, name, .. } = one;
        format!("\n  ALTER {kind} {name} OWNER TO \"{account}\";")
    });
    let fixes: String = fixes.collect();
    format!(
        "{count} object(s) aren't owned by '{account}', so a migration that changes them would \
         fail. Nothing was migrated.\n{list}As a superuser, run:{fixes}"
    )
}

/// Refuses when a table, function, type or anything else of the schema is another account's.
pub(super) async fn check(work: &mut PgConnection) -> Result<(), SchemaError> {
    let account: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(&mut *work)
        .await?;
    let foreign: Vec<Foreign> = sqlx::query_as(FOREIGN)
        .bind(&account)
        .fetch_all(work)
        .await?;
    if foreign.is_empty() {
        return Ok(());
    }
    Err(SchemaError::Foreign(told(&foreign, &account)))
}

impl Database {
    /// Makes sure a migration could change everything there is. Nothing is changed.
    ///
    /// # Errors
    ///
    /// [`SchemaError::Foreign`], which says how to put it right.
    pub async fn check_ownership(&self) -> Result<(), SchemaError> {
        let mut work = self.begin_chore().await?;
        check(&mut work).await?;
        Ok(work.commit().await.map_err(Failure::from)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_question_alembic_asks() {
        let preflight = include_str!("../../../../../../alembic/preflight.py");
        let statement = |file: &'static str, begin: &str, end: &str| {
            let lines = file.lines().skip_while(move |line| *line != begin).skip(1);
            let lines: Vec<_> = lines.take_while(|line| *line != end).collect();
            lines.join("\n").replace("{owner}", "$1")
        };
        let asked = statement(preflight, "FOREIGN_OBJECTS_SQL = \"\"\"", "\"\"\"");
        assert!(asked.starts_with("SELECT o.kind"));
        assert!(FOREIGN.replace("\r\n", "\n").trim_end().ends_with(&asked));
    }

    #[test]
    fn it_says_how_to_put_it_right() {
        let one = Foreign {
            kind: "FUNCTION".to_owned(),
            name: "public.f()".to_owned(),
            owner: "postgres".to_owned(),
        };
        let told = told(&[one], "renar");
        assert!(told.contains("  FUNCTION public.f() (owner postgres)\n"));
        assert!(told.ends_with("run:\n  ALTER FUNCTION public.f() OWNER TO \"renar\";"));
    }
}
