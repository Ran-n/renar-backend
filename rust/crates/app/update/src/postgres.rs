/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.211240
+ Revised: 	2026/12/28 11:39:54.226769
*/

//! Keeping the database as it is, and putting it back, with `PostgreSQL`'s own programs.
//!
//! They run as an [`Account`] that can't open the updater's files, so they get them open, as what
//! they read and write.

use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use renar_platform_database::{Database, SCHEMA_LOCK};
use renar_platform_settings::Secret;
use renar_platform_updates::{Readers, create_private, put_in_place, replace};
use tokio::process::Command;

use crate::account::Account;
use crate::address::parted;
use crate::commands::{Streams, run_between};
use crate::machine::{Done, Trouble};
use crate::places::remove;

pub use crate::address::NotAnAddress;

/// How long one of the programs may take.
const LIMIT: Duration = Duration::from_hours(1);
const CLEAR: &str = include_str!("clear.sql");
/// What `psql` must understand and `pg_restore` must write: from here on, no name in the database
/// can become a command of `psql` (CVE-2025-8714 and CVE-2025-8715).
const RESTRICT: &str = "\\restrict ";
/// Does nothing, in a `psql` that knows the command.
const PROBE: &str = "\\restrict renar\nSELECT 1;\n\\unrestrict renar\n";
const TOO_OLD: &str = "is too old to restore a database safely (CVE-2025-8714): install \
    PostgreSQL's client programs in version 17.6, 16.10, 15.14 or a later one";

/// The server's database.
#[derive(Clone)]
pub struct Postgres {
    /// The same one, for statements.
    pub database: Database,
    /// Who runs its programs.
    pub account: Account,
    /// How long somebody else may hold the schema.
    pub patience: Duration,
    address: String,
    password: Option<Secret>,
}

/// The files a restore needs besides the dump.
struct Workings {
    /// What of the dump is wanted. Whoever runs `pg_restore` opens it by its name, so everyone may
    /// read it; it names tables, and holds nothing of them.
    list: PathBuf,
    /// The statements.
    script: PathBuf,
}

impl Drop for Workings {
    fn drop(&mut self) {
        remove(&self.list);
        remove(&self.script);
    }
}

/// Whether a program needs this variable of the updater's: its own settings, but nothing of the
/// server's, whose keys are in there too.
fn is_passed_on(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("PG") || ["PATH", "SYSTEMROOT", "TEMP"].contains(&name.as_str())
}

/// Whether nothing but comments comes before `psql` is told to take no commands from the script.
fn is_restricted(script: impl BufRead) -> std::io::Result<bool> {
    for line in script.lines() {
        let line = line?;
        if !line.is_empty() && !line.starts_with("--") {
            return Ok(line.starts_with(RESTRICT));
        }
    }
    Ok(false)
}

fn is_file_restricted(script: &Path) -> std::io::Result<bool> {
    let mut script = File::open(script)?;
    script.seek(SeekFrom::Start(CLEAR.len() as u64))?;
    is_restricted(BufReader::new(script))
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
    /// The database at the address of the settings, whose programs this account runs.
    ///
    /// # Errors
    ///
    /// When it can't be given to `PostgreSQL`'s programs.
    pub fn new(
        address: &Secret,
        database: Database,
        account: Account,
    ) -> Result<Self, NotAnAddress> {
        let (address, password) = parted(address, database.sslmode())?;
        Ok(Self {
            database,
            account,
            patience: Duration::from_mins(1),
            address,
            password,
        })
    }

    fn program(&self, name: &str) -> Done<Command> {
        let mut program = Command::new(name);
        self.account.hand(&mut program)?;
        program.env_clear();
        let kept = std::env::vars_os().filter(|(name, _)| name.to_str().is_some_and(is_passed_on));
        program.envs(kept);
        Ok(program)
    }

    /// One that speaks with the database.
    fn client(&self, name: &str) -> Done<Command> {
        let mut client = self.program(name)?;
        client.env("PGCONNECT_TIMEOUT", "10");
        if let Some(password) = &self.password {
            client.env("PGPASSWORD", password.expose());
        }
        client.arg("--no-password");
        client.arg(format!("--dbname={}", self.address));
        Ok(client)
    }

    /// `pg_dump` of the server's schema to a file. Another schema in the same database isn't the
    /// updater's.
    async fn dump_to(&self, to: &Path, more: &[&str]) -> Done {
        let schema = self.database.schema_name().await.map_err(Trouble::of)?;
        let mut dumping = self.client("pg_dump")?;
        let quoted = schema.replace('"', "\"\"");
        dumping.arg(format!("--schema=\"{quoted}\""));
        dumping.args(["--format=custom", "--lock-wait-timeout=60s"]);
        dumping.args(more);
        let file = create_private(to).map_err(Trouble::of)?;
        let output = file.try_clone().map_err(Trouble::of)?.into();
        let input = Stdio::null();
        run_between(dumping, Streams { input, output }, LIMIT).await?;
        self.contents(to).await?;
        file.sync_all().map_err(Trouble::of)
    }

    /// Finds out whether a dump and a restore would work, while the server still runs. `beside` is
    /// where the dump would be, and `list` as for [`Postgres::restore`].
    ///
    /// # Errors
    ///
    /// When they wouldn't, such as with a `pg_dump` older than the database, or with programs that
    /// can be made to run commands by what is in the dump.
    pub async fn rehearse(&self, beside: &Path, list: &Path) -> Done {
        let dump = beside.with_added_extension("rehearsal");
        let rehearsed = async {
            self.dump_to(&dump, &["--schema-only"]).await?;
            let workings = self.script(&dump, list).await?;
            let mut probe = create_private(&workings.script).map_err(Trouble::of)?;
            probe.write_all(PROBE.as_bytes()).map_err(Trouble::of)?;
            let tried = self.play(&workings.script).await;
            tried.map_err(|why| Trouble(format!("{why}: maybe it {TOO_OLD}")))
        };
        let rehearsed = rehearsed.await;
        remove(&dump);
        rehearsed
    }

    /// Writes the database to a file, which is only there once it is whole and can be read.
    ///
    /// # Errors
    ///
    /// When it can't.
    pub async fn dump(&self, to: &Path) -> Done {
        let part = to.with_added_extension("part");
        let dumped = self.dump_to(&part, &[]).await;
        if dumped.is_err() {
            remove(&part);
        }
        dumped?;
        put_in_place(&part, to).map_err(Trouble::of)
    }

    /// Makes the database what it was when this file was written: everything in the schema goes,
    /// and what the file holds comes, both or neither. `list` is a place in a folder that everyone
    /// may read and only the updater may write.
    ///
    /// # Errors
    ///
    /// When it can't; the database is as it was then.
    pub async fn restore(&self, from: &Path, list: &Path) -> Done {
        let workings = self.script(from, list).await?;
        self.play(&workings.script).await
    }

    /// Writes the statements that restore a dump. To a file first: cut off in the middle, a pipe
    /// would look like the end of it.
    async fn script(&self, dump: &Path, list: &Path) -> Done<Workings> {
        let workings = Workings {
            list: list.to_owned(),
            script: dump.with_added_extension("sql"),
        };
        let wanted = self.contents(dump).await?;
        let wanted = wanted.lines().filter(|line| !is_left_alone(line));
        let wanted: Vec<&str> = wanted.collect();
        let wanted = wanted.join("\n");
        replace(list, wanted.as_bytes(), Readers::Everyone).map_err(Trouble::of)?;
        let mut script = create_private(&workings.script).map_err(Trouble::of)?;
        script.write_all(CLEAR.as_bytes()).map_err(Trouble::of)?;
        let mut writing = self.program("pg_restore")?;
        writing.args(["--format=custom", "--no-owner", "--file=-", "--use-list"]);
        writing.arg(list);
        let input = File::open(dump).map_err(Trouble::of)?.into();
        let output = script.into();
        run_between(writing, Streams { input, output }, LIMIT).await?;
        if is_file_restricted(&workings.script).map_err(Trouble::of)? {
            return Ok(workings);
        }
        Err(Trouble(format!("pg_restore {TOO_OLD}")))
    }

    /// Has the database do what a script says, all of it or nothing.
    async fn play(&self, script: &Path) -> Done {
        let mut playing = self.client("psql")?;
        playing.args(["--no-psqlrc", "--quiet", "--single-transaction"]);
        // The rest of a message can quote a row.
        playing.args(["--set=ON_ERROR_STOP=1", "--set=VERBOSITY=terse"]);
        playing.arg(format!("--set=schema_lock={SCHEMA_LOCK}"));
        playing.arg("--file=-");
        let input = File::open(script).map_err(Trouble::of)?.into();
        let output = Stdio::null();
        run_between(playing, Streams { input, output }, LIMIT)
            .await
            .map(drop)
    }

    /// A dump's list of contents. Whoever can give it can read the dump.
    async fn contents(&self, dump: &Path) -> Done<String> {
        let mut listing = self.program("pg_restore")?;
        listing.args(["--format=custom", "--list"]);
        let input = File::open(dump).map_err(Trouble::of)?.into();
        let output = Stdio::piped();
        let listed = run_between(listing, Streams { input, output }, LIMIT).await?;
        Ok(String::from_utf8_lossy(&listed).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the programs are given for an address of the server's.
    fn given(address: &str) -> String {
        let address = Secret::new(address.to_owned());
        let limits = renar_platform_settings::DatabaseLimits {
            connections: 1,
            connect_s: 1,
            statement_s: 1,
            idle_transaction_s: 1,
        };
        let database = Database::new(&address, limits).expect("an address");
        let postgres = Postgres::new(&address, database, Account::Own);
        postgres.expect("an address").address
    }

    #[tokio::test]
    async fn the_programs_use_tls_when_the_server_does() {
        let (near, far) = (
            "postgresql://127.0.0.1/renar",
            "postgresql://192.0.2.1/renar",
        );
        for (address, meant) in [
            (near.to_owned(), format!("{near}?sslmode=disable")),
            (far.to_owned(), format!("{far}?sslmode=prefer")),
            (
                format!("{near}?hostaddr=192.0.2.1"),
                format!("{near}?hostaddr=192.0.2.1&sslmode=prefer"),
            ),
            (
                format!("{near}?ssl-mode=Require&sslrootcert=/a%20b.pem"),
                format!("{near}?sslrootcert=/a%20b.pem&sslmode=require"),
            ),
            (
                format!("{far}?sslmode=require&password=x&sslmode=verify-full"),
                format!("{far}?sslmode=verify-full"),
            ),
        ] {
            assert_eq!(given(&address), meant, "{address}");
        }
    }

    #[test]
    fn a_script_counts_only_when_it_is_restricted_from_the_start() {
        let good = "--\n-- PostgreSQL database dump\n--\n\n\\restrict aB3\n\nSELECT 1;\n";
        assert!(is_restricted(good.as_bytes()).expect("a text"));
        for bad in [
            "",
            "--\n-- Name: x\n\nSELECT 1;\n\\restrict aB3\n",
            "-- Name: x\n\\! id\n\\restrict aB3\n",
            " \\restrict aB3\n",
            "\\restricted aB3\n",
        ] {
            assert!(!is_restricted(bad.as_bytes()).expect("a text"), "{bad}");
        }
    }

    #[test]
    fn the_servers_secrets_arent_passed_on() {
        for name in ["PATH", "Path", "PGSSLMODE", "SystemRoot"] {
            assert!(is_passed_on(name), "{name}");
        }
        for name in ["SECRET_KEY", "DATABASE_URL", "ADMIN_API_TOKEN"] {
            assert!(!is_passed_on(name), "{name}");
        }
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
