/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 01:46:40.086029
+ Revised: 	2026/12/26 01:46:40.086029
*/

//! The account that `PostgreSQL`'s programs run as.
//!
//! They read what the server's role put in the database. Some versions of them could be made to
//! run commands that way (CVE-2025-8714, CVE-2025-8715), and the next hole of the kind isn't known yet. So they
//! never run as root, but as an account that can write nowhere: not the program, nor the journal,
//! the dumps or the units.

use tokio::process::Command;

use crate::machine::Done;
#[cfg(not(unix))]
use crate::machine::Trouble;

/// See the module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Account {
    /// The one of this name, which only root can hand something to.
    Named(String),
    /// The updater's own: for tests, and where a computer has no such accounts.
    Own,
}

impl Account {
    /// Makes a command run as this account.
    #[cfg(unix)]
    pub(crate) fn hand(&self, command: &mut Command) -> Done {
        match self {
            Self::Own => Ok(()),
            Self::Named(name) => linux::hand(name, command),
        }
    }

    /// Makes a command run as this account.
    #[cfg(not(unix))]
    pub(crate) fn hand(&self, _command: &mut Command) -> Done {
        match self {
            Self::Own => Ok(()),
            Self::Named(name) => Err(Trouble(format!("no account {name} on this system"))),
        }
    }
}

#[cfg(unix)]
mod linux {
    use std::os::unix::fs::MetadataExt;

    use tokio::process::Command;

    use super::numbers;
    use crate::machine::{Done, Trouble};

    pub fn hand(name: &str, command: &mut Command) -> Done {
        let me = std::fs::metadata("/proc/self").map_err(Trouble::of)?.uid();
        if me != 0 {
            let why = format!("only root can run PostgreSQL's programs as {name}: use sudo");
            return Err(Trouble(why));
        }
        let accounts = std::fs::read_to_string("/etc/passwd").map_err(Trouble::of)?;
        let (user, group) = numbers(&accounts, name).ok_or_else(|| {
            Trouble(format!(
                "there is no account {name} for PostgreSQL's programs: `renar-server units` and \
                 `systemd-sysusers` make it"
            ))
        })?;
        // The other groups are root's, and go with this too.
        command.uid(user).gid(group).current_dir("/");
        Ok(())
    }
}

/// The user and the group of an account in `/etc/passwd`. Root's are none.
#[cfg(any(unix, test))]
fn numbers(accounts: &str, name: &str) -> Option<(u32, u32)> {
    let mut lines = accounts.lines().map(|line| line.split(':'));
    let mut fields = lines.find_map(|mut line| (line.next() == Some(name)).then_some(line))?;
    let user = fields.nth(1)?.parse().ok()?;
    let group = fields.next()?.parse().ok()?;
    (user != 0 && group != 0).then_some((user, group))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_is_found_by_its_whole_name_and_is_never_root() {
        let accounts = "root:x:0:0:root:/root:/bin/sh\nrenar:x:998:997::/var/lib/renar:/bin/false\n\
            renar-postgres:x:996:995::/:/bin/false\nhalf:x:0:5::/:\nbroken\n";
        assert_eq!(numbers(accounts, "renar-postgres"), Some((996, 995)));
        assert_eq!(numbers(accounts, "renar"), Some((998, 997)));
        for name in ["root", "half", "broken", "nobody", ""] {
            assert_eq!(numbers(accounts, name), None, "{name}");
        }
    }
}
