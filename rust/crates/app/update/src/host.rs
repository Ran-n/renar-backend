/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.044367
+ Revised: 	2026/12/26 00:47:28.247713
*/

//! The computer the server runs on.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use renar_outside_http::{Client, Extras};
use tokio::process::Command;
use tokio::time::{Instant, sleep};

use crate::commands::run;
use crate::machine::{Done, Machine, Needs, Trouble};

/// How long the server may take to stop or to be started.
const CONTROL: Duration = Duration::from_mins(2);
/// How long a program may take to say what it needs.
const QUESTION: Duration = Duration::from_mins(1);
/// How long the database may take to be changed.
const MIGRATION: Duration = Duration::from_hours(1);
/// How long a server that was started usually has to answer.
pub const PATIENCE: Duration = Duration::from_mins(2);
/// How long one question to it may take, and the pause before the next.
const ONE_TRY: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_secs(1);

/// What starts and stops the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    /// systemd, which knows it by this name.
    Service(String),
    /// A program of the operator's, called with `start` or `stop`. It has to wait until that is
    /// done.
    Program(PathBuf),
}

/// See the module.
#[derive(Debug, Clone)]
pub struct Host {
    /// What starts and stops the server.
    pub control: Control,
    /// The port it answers at, on this computer.
    pub port: u16,
    /// How long it has to answer after its start.
    pub patience: Duration,
}

impl Control {
    fn command(&self, what: &str) -> Command {
        match self {
            Self::Service(name) => {
                let mut command = Command::new("systemctl");
                command.args(["--no-ask-password", what, name]);
                command
            }
            Self::Program(program) => {
                let mut command = Command::new(program);
                command.arg(what);
                command
            }
        }
    }
}

/// Runs the server's own program with one word.
async fn ask(program: &Path, word: &str, limit: Duration) -> Done<Vec<u8>> {
    let mut command = Command::new(program);
    command.arg(word);
    run(command, limit).await
}

/// The version that whatever answers at this address says it is.
async fn version_at(client: &Client, address: &str) -> Done<String> {
    let reply = client.get(address, Extras::default()).await;
    let reply = reply.map_err(Trouble::of)?;
    let said = reply.json();
    let version = said.as_ref().and_then(|said| said["version"].as_str());
    version.map(str::to_owned).ok_or_else(|| {
        let status = reply.status;
        Trouble(format!("it answers {status} without a version"))
    })
}

impl Host {
    /// The version the server says it is, over HTTPS or without it: it speaks one of them.
    async fn version(&self, client: &Client) -> Done<String> {
        let at = |scheme: &str| format!("{scheme}://127.0.0.1:{}/", self.port);
        match version_at(client, &at("https")).await {
            Ok(version) => Ok(version),
            Err(secure) => version_at(client, &at("http"))
                .await
                .map_err(|plain| Trouble(format!("{plain} (over HTTPS: {secure})"))),
        }
    }
}

impl Machine for Host {
    async fn stop(&self) -> Done {
        run(self.control.command("stop"), CONTROL).await.map(drop)
    }

    async fn start(&self) -> Done {
        if let Control::Service(_) = self.control {
            // One that failed too often lately isn't started again without this.
            let forgotten = run(self.control.command("reset-failed"), CONTROL).await;
            if let Err(why) = forgotten {
                tracing::debug!("nothing to forget: {why}");
            }
        }
        run(self.control.command("start"), CONTROL).await.map(drop)
    }

    async fn answers(&self, version: &str) -> Done {
        let client = Client::of_this_computer(ONE_TRY);
        let end = Instant::now() + self.patience;
        loop {
            let why = match self.version(&client).await {
                Ok(said) if said == version => return Ok(()),
                Ok(said) => format!("version {said} answers instead of {version}"),
                Err(why) => why.to_string(),
            };
            if Instant::now() >= end {
                let seconds = self.patience.as_secs();
                return Err(Trouble(format!("after {seconds} seconds: {why}")));
            }
            sleep(PAUSE).await;
        }
    }

    async fn needs(&self, program: &Path) -> Done<Needs> {
        let said = ask(program, "schema", QUESTION).await?;
        let wrong = |_| Trouble("the new program doesn't say what it needs".to_owned());
        serde_json::from_slice(&said).map_err(wrong)
    }

    async fn migrate(&self, program: &Path) -> Done {
        ask(program, "migrate", MIGRATION).await.map(drop)
    }

    fn free_space(&self, folder: &Path) -> io::Result<u64> {
        fs4::available_space(folder)
    }
}
