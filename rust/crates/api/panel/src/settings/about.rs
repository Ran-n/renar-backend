/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:34:03.422677
+ Revised: 	2026/12/25 18:34:03.422677
*/

//! The card about this server: what it is, which version, who made it, its licence and the
//! crates it is made of.
//!
//! The crates are recorded in `data/crates.json` by `rust/scripts/crate_licences.py`, because a
//! program can't look at what it was built from.

use std::path::Path;
use std::sync::LazyLock;

use crate::route::in_query;

const LICENSE: &str = include_str!("../../../../../../LICENSE");
const CRATES: &str = include_str!("../../data/crates.json");

/// A crate of somebody else's that this server is made of.
pub struct Package {
    pub name: String,
    pub version: String,
    pub license: String,
}

static PACKAGES: LazyLock<Vec<Package>> = LazyLock::new(|| {
    let recorded: Vec<[String; 3]> = serde_json::from_str(CRATES).unwrap_or_default();
    let package = |[name, version, license]: [String; 3]| Package {
        name,
        version,
        license,
    };
    recorded.into_iter().map(package).collect()
});

/// The licence's name with its version, as its first two lines say them.
fn license_name() -> String {
    let mut lines = LICENSE.lines().map(str::trim);
    let name = lines.next().unwrap_or_default();
    let version = lines
        .next()
        .and_then(|line| line.strip_prefix("Version"))
        .and_then(|rest| rest.split_whitespace().next());
    version.map_or_else(|| name.to_owned(), |version| format!("{name} v{version}"))
}

/// What the card says.
pub struct About {
    pub version: &'static str,
    pub build: &'static str,
    pub license: String,
    pub license_text: &'static str,
    /// Where a problem is told, with a subject already.
    pub report: String,
    pub packages: &'static [Package],
}

/// Whether this server runs in a checkout or was installed from a release.
fn build_of(folder: &Path) -> &'static str {
    if folder.join(".git").exists() {
        "Git checkout"
    } else {
        "Release"
    }
}

impl About {
    pub fn of(version: &'static str) -> Self {
        let subject = in_query(&format!("Renar Backend {version} problem"));
        Self {
            version,
            build: build_of(Path::new(".")),
            license: license_name(),
            license_text: LICENSE,
            report: format!("mailto:ran.hash@proton.me?subject={subject}"),
            packages: &PACKAGES,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const LOCK: &str = include_str!("../../../../../Cargo.lock");

    #[test]
    fn the_licence_is_named_with_its_version() {
        assert!(license_name().starts_with("PayBack License (PBL) v"));
    }

    /// When this fails, run `uv run python rust/scripts/crate_licences.py`.
    #[test]
    fn the_recorded_crates_are_those_of_the_lock_file() {
        let value = |line: &'static str, key: &str| {
            let rest = line.strip_prefix(key)?;
            Some(rest.trim_matches('"'))
        };
        let locked: HashSet<(&str, &str)> = LOCK
            .split("[[package]]")
            .filter_map(|package| {
                let mut lines = package.lines();
                let name = lines.find_map(|line| value(line, "name = "))?;
                let version = lines.find_map(|line| value(line, "version = "))?;
                Some((name, version))
            })
            .collect();
        assert!(PACKAGES.len() > 100);
        for package in PACKAGES.iter() {
            let known = (package.name.as_str(), package.version.as_str());
            assert!(locked.contains(&known), "{known:?} is not in use any more");
            assert!(!package.license.is_empty(), "{known:?} says no licence");
        }
    }
}
