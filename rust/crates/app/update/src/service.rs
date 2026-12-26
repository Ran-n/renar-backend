/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 01:46:40.219178
+ Revised: 	2026/12/26 01:46:40.219178
*/

//! What systemd says of the server, and whether it is the server that answers.

use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use tokio::process::Command;

use crate::commands::run;
use crate::listeners::owners;
use crate::machine::{Done, Trouble};

/// How long systemd may take to say it.
const ANSWER: Duration = Duration::from_secs(20);

/// A service at a moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    /// Its state, such as `active`.
    pub state: String,
    /// Its process; 0 when it has none.
    pub process: u32,
}

/// Reads what `systemctl show` says.
fn read(said: &str) -> Option<Service> {
    let value = |name: &str| {
        let mut lines = said.lines();
        lines.find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
    };
    Some(Service {
        state: value("ActiveState")?.to_owned(),
        process: value("MainPID")?.trim().parse().ok()?,
    })
}

/// The account a process runs as, from its `/proc/<number>/status`.
fn account(status: &str) -> Option<u32> {
    let line = status.lines().find_map(|line| line.strip_prefix("Uid:"))?;
    line.split_whitespace().next()?.parse().ok()
}

fn file(path: impl AsRef<Path>) -> Done<String> {
    std::fs::read_to_string(path).map_err(Trouble::of)
}

impl Service {
    /// Asks systemd.
    pub async fn now(name: &str) -> Done<Self> {
        let mut asking = Command::new("systemctl");
        asking.args(["show", "--property=ActiveState,MainPID", name]);
        let said = run(asking, ANSWER).await?;
        let said = String::from_utf8_lossy(&said);
        read(&said).ok_or_else(|| Trouble(format!("systemd says nothing of {name}")))
    }

    /// Whether it runs.
    pub fn is_active(&self) -> bool {
        self.state == "active" && self.process != 0
    }

    /// Makes sure that nobody else listens at the address. That the service runs doesn't show it:
    /// one that hasn't opened its port yet leaves it to whoever comes first.
    pub fn listens_at(&self, address: SocketAddr) -> Done {
        let status = file(format!("/proc/{}/status", self.process))?;
        let account = account(&status);
        let mut tables = file("/proc/net/tcp")?;
        // Not there on a computer without IPv6.
        tables.push_str(&file("/proc/net/tcp6").unwrap_or_default());
        let owners = owners(&tables, address);
        if !owners.is_empty() && owners.iter().all(|owner| Some(*owner) == account) {
            return Ok(());
        }
        Err(Trouble(format!(
            "it isn't the server that listens at {address}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_runs_when_it_is_active_and_has_a_process() {
        let is_active = |said: &str| read(said).map(|service| service.is_active());
        assert_eq!(is_active("MainPID=12\nActiveState=active\n"), Some(true));
        assert_eq!(is_active("ActiveState=active\nMainPID=0\n"), Some(false));
        let starting = "ActiveState=activating\nMainPID=12\n";
        assert_eq!(is_active(starting), Some(false));
        assert_eq!(is_active("ActiveState=active\n"), None);
    }

    #[test]
    fn a_process_has_the_account_it_runs_as() {
        let status = "Name:\trenar-server\nPid:\t12\nUid:\t998\t998\t998\t998\nGid:\t997\n";
        assert_eq!(account(status), Some(998));
        assert_eq!(account("Name:\tx\n"), None);
    }
}
