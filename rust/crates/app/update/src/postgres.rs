/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.211240
+ Revised: 	2026/12/26 00:57:37.203127
*/

//! Keeping the database as it is, and putting it back, with `PostgreSQL`'s own programs.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use percent_encoding::percent_decode_str;
use renar_platform_database::{Database, SCHEMA_LOCK};
use renar_platform_settings::Secret;
use renar_platform_updates::put_in_place;
use tokio::process::Command;
use url::Url;

use crate::commands::run;
use crate::machine::{Done, Trouble};
use crate::places::remove;

/// How long one of the programs may take.
const LIMIT: Duration = Duration::from_hours(1);
const CLEAR: &str = include_str!("clear.sql");

/// `DATABASE_URL` can't be used here. It holds a password, so it isn't shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("DATABASE_URL isn't an address that PostgreSQL's own programs understand")]
pub struct NotAnAddress;

/// The server's database.
#[derive(Clone)]
pub struct Postgres {
    /// The same one, for statements.
    pub database: Database,
    address: String,
    password: Option<Secret>,
}

/// The address without its password: other accounts of the computer see the arguments of a
/// program, but not its environment.
fn parted(address: &Secret) -> Option<(String, Option<Secret>)> {
    let (_, rest) = address.expose().split_once("://")?;
    let mut url = Url::parse(&format!("postgresql://{rest}")).ok()?;
    let Some(password) = url.password() else {
        return Some((url.into(), None));
    };
    let password = percent_decode_str(password).decode_utf8().ok()?;
    let password = Secret::new(password.into_owned());
    url.set_password(None).ok()?;
    Some((url.into(), Some(password)))
}

/// Whether a line of a dump's list of contents is something the updater neither deletes nor owns:
/// the schema itself, what comes with extensions, and the rights to things yet to be made.
fn is_left_alone(line: &str) -> bool {
    const KINDS: [&str; 7] = [
        "SCHEMA ",
        "EXTENSION ",
        "DEFAULT ACL ",
        "ACL - SCHEMA ",
        "COMMENT - SCHEMA ",
        "COMMENT - EXTENSION ",
        "SECURITY LABEL - SCHEMA ",
    ];
    // "215; 1259 16402 TABLE public users renar"
    let kind = line.splitn(4, ' ').nth(3).unwrap_or_default();
    KINDS.iter().any(|left| kind.starts_with(left))
}

impl Postgres {
    /// The database at the address of the settings.
    ///
    /// # Errors
    ///
    /// When it can't be given to `PostgreSQL`'s programs.
    pub fn new(address: &Secret, database: Database) -> Result<Self, NotAnAddress> {
        let (address, password) = parted(address).ok_or(NotAnAddress)?;
        Ok(Self {
            database,
            address,
            password,
        })
    }

    fn program(&self, name: &str) -> Command {
        let mut program = Command::new(name);
        program.env("PGCONNECT_TIMEOUT", "10");
        if let Some(password) = &self.password {
            program.env("PGPASSWORD", password.expose());
        }
        program.arg("--no-password");
        program.arg(format!("--dbname={}", self.address));
        program
    }

    /// `pg_dump` of the server's schema. Another one in the same database isn't the updater's.
    async fn dumping(&self) -> Done<Command> {
        let schema = self.database.schema_name().await.map_err(Trouble::of)?;
        let mut dumping = self.program("pg_dump");
        let quoted = schema.replace('"', "\"\"");
        dumping.arg(format!("--schema=\"{quoted}\""));
        Ok(dumping)
    }

    /// Finds out whether a dump would work, while the server still runs.
    ///
    /// # Errors
    ///
    /// When it wouldn't, such as with a `pg_dump` older than the database.
    pub async fn try_dump(&self) -> Done {
        let mut dumping = self.dumping().await?;
        dumping.arg("--schema-only");
        run(dumping, LIMIT).await.map(drop)
    }

    /// Writes the database to a file, which is only there once it is whole and can be read.
    ///
    /// # Errors
    ///
    /// When it can't.
    pub async fn dump(&self, to: &Path) -> Done {
        let part = to.with_added_extension("part");
        let dumped = self.dump_to(&part).await;
        if dumped.is_err() {
            remove(&part);
        }
        dumped?;
        put_in_place(&part, to).map_err(Trouble::of)
    }

    async fn dump_to(&self, part: &Path) -> Done {
        let mut dumping = self.dumping().await?;
        dumping.arg("--format=custom").arg("--file").arg(part);
        run(dumping, LIMIT).await?;
        contents(part).await?;
        let written = File::options().write(true).open(part);
        let kept = written.and_then(|file| file.sync_all());
        kept.map_err(Trouble::of)
    }

    /// Makes the database what it was when this file was written: everything in the schema goes,
    /// and what the file holds comes, both or neither.
    ///
    /// # Errors
    ///
    /// When it can't; the database is as it was then.
    pub async fn restore(&self, from: &Path) -> Done {
        let beside = |end: &str| from.with_added_extension(end);
        let (list, script, clear) = (beside("list"), beside("sql"), beside("clear"));
        let restored = async {
            let wanted = contents(from).await?;
            let wanted = wanted.lines().filter(|line| !is_left_alone(line));
            let wanted: Vec<&str> = wanted.collect();
            std::fs::write(&list, wanted.join("\n")).map_err(Trouble::of)?;
            std::fs::write(&clear, CLEAR).map_err(Trouble::of)?;
            // To a file first: cut off in the middle, a pipe would look like the end of it.
            let mut writing = Command::new("pg_restore");
            writing.arg("--no-owner").arg("--use-list").arg(&list);
            writing.arg("--file").arg(&script).arg(from);
            run(writing, LIMIT).await?;
            self.replace((&clear, &script)).await
        };
        let restored = restored.await;
        for file in [&list, &script, &clear] {
            remove(file);
        }
        restored
    }

    async fn replace(&self, (clear, script): (&Path, &Path)) -> Done {
        let mut replacing = self.program("psql");
        replacing.args(["--no-psqlrc", "--quiet", "--single-transaction"]);
        // The rest of a message can quote a row.
        replacing.args(["--set=ON_ERROR_STOP=1", "--set=VERBOSITY=terse"]);
        replacing.arg(format!("--set=schema_lock={SCHEMA_LOCK}"));
        replacing.arg("--output").arg(nothing());
        replacing.arg("--file").arg(clear).arg("--file").arg(script);
        run(replacing, LIMIT).await.map(drop)
    }
}

/// Where what nobody reads goes.
const fn nothing() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

/// A dump's list of contents. Whoever can give it can read the dump.
async fn contents(dump: &Path) -> Done<String> {
    let mut listing = Command::new("pg_restore");
    listing.arg("--list").arg(dump);
    let listed = run(listing, LIMIT).await?;
    Ok(String::from_utf8_lossy(&listed).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_leaves_the_address() {
        let place = "127.0.0.1:5432/renar?options=-cx%3Dy";
        let address = format!("postgresql+psycopg://renar:{}@{place}", "a%2Fb%40c");
        let (address, password) = parted(&Secret::new(address)).expect("an address");
        let expected = "postgresql://renar@127.0.0.1:5432/renar?options=-cx%3Dy";
        assert_eq!(address, expected);
        assert_eq!(password.expect("a password").expose(), "a/b@c");
        let socket = Secret::new("postgresql:///renar?host=/run/postgresql".to_owned());
        let (address, password) = parted(&socket).expect("an address");
        assert_eq!(address, "postgresql:///renar?host=/run/postgresql");
        assert!(password.is_none());
        assert!(parted(&Secret::new("renar".to_owned())).is_none());
    }

    #[test]
    fn a_restore_leaves_the_schema_and_the_extensions_alone() {
        for line in [
            "6; 2615 2200 SCHEMA - public pg_database_owner",
            "4000; 0 0 COMMENT - SCHEMA public pg_database_owner",
            "4001; 0 0 ACL - SCHEMA public pg_database_owner",
            "2; 3079 16385 EXTENSION - pg_trgm ",
            "2200; 826 16700 DEFAULT ACL public DEFAULT PRIVILEGES FOR TABLES postgres",
        ] {
            assert!(is_left_alone(line), "{line}");
        }
        for line in [
            ";",
            "; Archive created at 2026-12-26 00:00:00",
            "215; 1259 16402 TABLE public users renar",
            "3990; 0 0 ACL public TABLE users renar",
            "3500; 0 16402 TABLE DATA public users renar",
        ] {
            assert!(!is_left_alone(line), "{line}");
        }
    }
}
