/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.044367
+ Revised: 	2026/12/26 01:58:44.867659
*/

//! The computer the server runs on.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use renar_outside_http::{Client, Extras};
use tokio::process::Command;
use tokio::time::{Instant, sleep};

use crate::commands::run;
use crate::machine::{Done, Machine, Needs, Trouble};
use crate::service::Service;

/// How long the server may take to stop or to be started.
const CONTROL: Duration = Duration::from_mins(2);
/// How long a program may take to say what it needs.
const QUESTION: Duration = Duration::from_mins(1);
/// How long the database may take to be changed.
const MIGRATION: Duration = Duration::from_hours(1);
/// How long a server that was started usually has to answer.
pub const PATIENCE: Duration = Duration::from_mins(2);
/// How long a server that runs already has to answer.
const PRESENCE: Duration = Duration::from_secs(10);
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
    /// Where it listens.
    pub listen: SocketAddr,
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
    /// Where to ask it: this computer itself, when it listens on every interface.
    fn address(&self) -> SocketAddr {
        let ip = match self.listen.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
            IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
            ip => ip,
        };
        SocketAddr::new(ip, self.listen.port())
    }

    /// The version the server says it is. With systemd, it has to be the service that says it:
    /// while the server is away, any account of the computer could answer in its place.
    async fn version(&self, client: &Client) -> Done<String> {
        let Control::Service(name) = &self.control else {
            return self.answer(client).await;
        };
        let before = Service::now(name).await?;
        if !before.is_active() {
            return Err(Trouble(format!("{name} is {}", before.state)));
        }
        let version = self.answer(client).await?;
        before.listens_at(self.address())?;
        if Service::now(name).await? == before {
            return Ok(version);
        }
        Err(Trouble(format!("{name} was started again meanwhile")))
    }

    /// What answers at its address, over HTTPS or without it: the server speaks one of them.
    async fn answer(&self, client: &Client) -> Done<String> {
        let at = |scheme: &str| format!("{scheme}://{}/", self.address());
        match version_at(client, &at("https")).await {
            Ok(version) => Ok(version),
            Err(secure) => version_at(client, &at("http"))
                .await
                .map_err(|plain| Trouble(format!("{plain} (over HTTPS: {secure})"))),
        }
    }

    /// Asks until it says this version or the time is over.
    async fn waits(&self, version: &str, patience: Duration) -> Done {
        let client = Client::of_this_computer(ONE_TRY);
        let end = Instant::now() + patience;
        loop {
            let why = match self.version(&client).await {
                Ok(said) if said == version => return Ok(()),
                Ok(said) => format!("version {said} answers instead of {version}"),
                Err(why) => why.to_string(),
            };
            if Instant::now() >= end {
                let seconds = patience.as_secs();
                return Err(Trouble(format!("after {seconds} seconds: {why}")));
            }
            sleep(PAUSE).await;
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

    async fn is_found(&self, version: &str) -> Done {
        if let Control::Service(name) = &self.control
            && !Service::now(name).await?.is_active()
        {
            tracing::warn!("{name} doesn't run: whether it can be found is seen at the end");
            return Ok(());
        }
        let found = self.waits(version, PRESENCE.min(self.patience)).await;
        found.map_err(|why| {
            let address = self.address();
            Trouble(format!(
                "the server that runs isn't found at {address} as version {version} ({why}); \
                 SERVER_HOST and SERVER_PORT say where it listens"
            ))
        })
    }

    async fn answers(&self, version: &str) -> Done {
        self.waits(version, self.patience).await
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
