/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:41:21.358311
+ Revised: 	2026/12/28 09:32:42.913375
*/

//! `renar-server units`: puts what runs the server on Linux where systemd looks for it. The files
//! travel in the program, so whoever has the program needs nothing else to install it.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use renar_platform_updates::{Readers, replace};
use renar_upkeep::commands::{Refusal, Said};

const USAGE: &str = "usage: renar-server units [--replace] [--root DIR]\n\n\
    Installs the files that run and update the server with systemd. One that is there and differs\n\
    is kept, and named; --replace writes over it.\n\n\
    --root  put them under this folder instead of the whole system";

/// Who may do what with a file that was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// systemd reads it.
    Settings,
    /// People run it.
    Command,
}

struct Part {
    place: &'static str,
    content: &'static str,
    kind: Kind,
}

/// A file of `scripts/deploy/server`.
macro_rules! part {
    ($place:literal, $name:literal, $kind:expr) => {
        Part {
            place: concat!($place, $name),
            content: include_str!(concat!("../../../../../scripts/deploy/server/", $name)),
            kind: $kind,
        }
    };
}

const PARTS: &[Part] = &[
    part!(
        "etc/systemd/system/",
        "renar-server.service",
        Kind::Settings
    ),
    part!("etc/systemd/system/", "renar-update.path", Kind::Settings),
    part!(
        "etc/systemd/system/",
        "renar-update.service",
        Kind::Settings
    ),
    part!(
        "etc/systemd/system/",
        "renar-update-recover.service",
        Kind::Settings
    ),
    part!("etc/tmpfiles.d/", "renar-update.conf", Kind::Settings),
    part!("etc/sysusers.d/", "renar-accounts.conf", Kind::Settings),
    part!("usr/local/bin/", "renar", Kind::Command),
];

/// What to do with a file that is there and differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Changed {
    Kept,
    Replaced,
}

struct Wanted {
    changed: Changed,
    root: PathBuf,
}

fn read(given: &[String]) -> Result<Option<Wanted>, Refusal> {
    let wrong = |name: &str| Refusal::Usage(format!("{name}?\n{USAGE}"));
    let mut wanted = Wanted {
        changed: Changed::Kept,
        root: "/".into(),
    };
    let mut given = given.iter();
    while let Some(name) = given.next() {
        match name.as_str() {
            "--replace" => wanted.changed = Changed::Replaced,
            "--root" => {
                let root = given.next().ok_or_else(|| wrong(name))?;
                wanted.root = root.into();
            }
            "--help" | "-h" => return Ok(None),
            _ => return Err(wrong(name)),
        }
    }
    Ok(Some(wanted))
}

#[cfg(unix)]
fn allow(file: &Path, kind: Kind) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = match kind {
        Kind::Settings => 0o644,
        Kind::Command => 0o755,
    };
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode))
}

/// Elsewhere a file has no such rights, and systemd isn't there either.
#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "it can fail on the other systems")]
const fn allow(_: &Path, _: Kind) -> io::Result<()> {
    Ok(())
}

impl Part {
    /// Installs it, and says what became of it.
    fn install(&self, wanted: &Wanted) -> io::Result<&'static str> {
        let file = wanted.root.join(self.place);
        let there = match std::fs::read(&file) {
            Ok(there) => Some(there),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let said = match there {
            Some(there) if there == self.content.as_bytes() => return Ok("as it should be"),
            Some(_) if wanted.changed == Changed::Kept => {
                return Ok("kept, though it differs: --replace writes over it");
            }
            Some(_) => "replaced",
            None => "installed",
        };
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        replace(&file, self.content.as_bytes(), Readers::Everyone)?;
        allow(&file, self.kind)?;
        Ok(said)
    }
}

/// Installs them.
pub fn units(given: &[String], _: &Path) -> Said {
    let Some(wanted) = read(given)? else {
        return Ok(USAGE.to_owned());
    };
    let mut said = String::new();
    for part in PARTS {
        let place = part.place;
        let became = part.install(&wanted);
        let became = became.map_err(|error| format!("{said}/{place}: {error}"))?;
        writeln!(said, "/{place}: {became}").map_err(|error| error.to_string())?;
    }
    said.push_str("now `systemctl daemon-reload` lets systemd know");
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_someone_changed_is_kept_until_it_is_asked_for() {
        let root = std::env::temp_dir().join(format!("renar-units-{}", std::process::id()));
        let root_said = root.to_string_lossy().into_owned();
        let call = |words: &[&str]| {
            let words: Vec<String> = words.iter().map(|&word| word.to_owned()).collect();
            units(&words, Path::new("")).expect("they are installed")
        };
        let ours = ["--root", &root_said];
        assert_eq!(call(&ours).matches(": installed").count(), PARTS.len());
        assert_eq!(
            call(&ours).matches(": as it should be").count(),
            PARTS.len()
        );
        let unit = root.join("etc/systemd/system/renar-server.service");
        std::fs::write(&unit, "changed").expect("a file");
        assert_eq!(call(&ours).matches(": kept").count(), 1);
        assert_eq!(std::fs::read(&unit).expect("a file"), b"changed");
        let replacing = ["--root", &root_said, "--replace"];
        assert_eq!(call(&replacing).matches(": replaced").count(), 1);
        assert_ne!(std::fs::read(&unit).expect("a file"), b"changed");
        std::fs::remove_dir_all(root).expect("the folder goes");
    }

    #[test]
    fn a_shell_and_systemd_can_read_them() {
        for part in PARTS {
            assert!(!part.content.contains('\r'), "{}", part.place);
            assert!(part.content.ends_with('\n'), "{}", part.place);
        }
    }

    /// The updater may write where the program and its own files lie, and has no other right; what
    /// the server may write there is the request.
    #[test]
    fn the_units_give_no_more_than_is_needed() {
        let unit = |name: &str| {
            let part = PARTS.iter().find(|part| part.place.ends_with(name));
            part.expect("a unit").content.lines().collect::<Vec<_>>()
        };
        let server = unit("/renar-server.service");
        let update = unit("/renar-update.service");
        let recover = unit("/renar-update-recover.service");
        for unit in [&server, &update, &recover] {
            for line in ["ProtectSystem=strict", "NoNewPrivileges=yes"] {
                assert!(unit.contains(&line), "{line}");
            }
        }
        assert!(server.contains(&"User=renar"));
        assert!(server.contains(&"CapabilityBoundingSet="));
        assert!(server.contains(&"ReadWritePaths=-/var/lib/renar-update/asked"));
        for unit in [&update, &recover] {
            assert!(unit.contains(&"ReadWritePaths=/opt/renar /var/lib/renar-update"));
            let handing_over = "CapabilityBoundingSet=CAP_SETUID CAP_SETGID CAP_KILL";
            assert!(unit.contains(&handing_over));
        }
        assert!(update.contains(&"OnFailure=renar-update-recover.service"));
        // Without a limit, or systemd would leave the server away after so many attempts.
        for line in [
            "ConditionPathExists=/var/lib/renar-update/journal.json",
            "StartLimitIntervalSec=0",
            "Restart=on-failure",
            "RestartSec=2min",
        ] {
            assert!(recover.contains(&line), "{line}");
        }
        let path = unit("/renar-update.path");
        assert!(path.contains(&"PathChanged=/var/lib/renar-update/asked/now"));
    }
}
