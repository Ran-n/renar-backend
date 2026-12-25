/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:31:52.855933
+ Revised: 	2026/12/26 00:24:19.007152
*/

//! The newest release of the server, as the forges tell it: `GitHub`'s "latest release" and
//! `GitLab`'s "permalink/latest" (the setting `UPDATE_FEEDS`, in that order).
//!
//! Every one is asked. One that can't be reached or answers nonsense is left out and the others
//! decide; when two name different releases nothing is offered, so a forge that was broken into
//! can't decide alone while another answers. Whoever installs a release checks its signature all
//! the same ([`Forges::fetch`]): that, and not the forges, says what may run.

mod program;
mod read;
mod signature;

use std::time::Duration;

use renar_outside_http::{Client, Extras, Redirects, Reply};

pub use program::{LARGEST_PROGRAM, NoProgram, NotFetched, Program, program_name};
pub use signature::{BadSignature, Keys, Signed, Statement};

const WAIT: Duration = Duration::from_secs(20);
/// How long a whole program may take to come.
const DOWNLOAD: Duration = Duration::from_mins(15);
const AGENT: &str = "renar-backend-self-update";
/// The most of a release's notes that is shown, in characters.
const MOST_NOTES: usize = 4000;

/// A release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Its tag, such as `v1.2.3`.
    pub tag: String,
    /// The host of the forge that told of it.
    pub forge: String,
    /// The address of its page; empty when the forge gives none that is safe to show.
    pub page_url: String,
    /// What is new in it.
    pub notes: String,
    /// Its files: the name and the address of each.
    pub files: Vec<(String, String)>,
}

/// Why no release is offered. The text is for an operator; asking again later may help.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoRelease {
    /// No forge gave a usable answer.
    #[error("Couldn't check for updates ({0}).")]
    Unanswered(String),
    /// They name different releases.
    #[error("The forges disagree about the latest release ({0}); try again later.")]
    Disagreeing(String),
}

/// The numbers of a version, `v1.2.3` or `1.2.3`: `0.10.0` comes after `0.9.9`. None for a text
/// that isn't one.
#[must_use]
pub fn version_numbers(text: &str) -> Option<Vec<u64>> {
    let text = text.trim();
    let parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let number = |part: &str| {
        let is_number = part.bytes().all(|byte| byte.is_ascii_digit());
        part.parse().ok().filter(|_| is_number)
    };
    parts.map(number).collect()
}

impl Release {
    /// Its version, without the letter of the tag.
    #[must_use]
    pub fn version(&self) -> &str {
        self.tag.strip_prefix('v').unwrap_or(&self.tag)
    }

    /// Whether it is newer than the version that runs. None when either isn't a version, so that
    /// nobody is told that all is up to date.
    #[must_use]
    pub fn is_newer_than(&self, running: &str) -> Option<bool> {
        Some(version_numbers(&self.tag)? > version_numbers(running)?)
    }

    /// The address of a file.
    #[must_use]
    pub fn file(&self, name: &str) -> Option<&str> {
        let found = self.files.iter().find(|(known, _)| known == name);
        found.map(|(_, address)| address.as_str())
    }

    /// Its notes, cut where they get too long to show.
    #[must_use]
    pub fn short_notes(&self) -> String {
        if self.notes.chars().count() <= MOST_NOTES {
            return self.notes.clone();
        }
        let start: String = self.notes.chars().take(MOST_NOTES).collect();
        start + "\n\u{2026}"
    }
}

/// See the module.
#[derive(Debug, Clone)]
pub struct Forges {
    asking: Client,
    fetching: Client,
}

impl Default for Forges {
    fn default() -> Self {
        Self {
            asking: Client::new(WAIT, Redirects::Followed),
            fetching: Client::new(DOWNLOAD, Redirects::Followed),
        }
    }
}

/// The host of an address, for a person to read.
fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest)
}

impl Forges {
    async fn ask(&self, feed: &str) -> Result<Release, String> {
        let headers = [("accept", "application/json"), ("user-agent", AGENT)];
        let extras = Extras {
            query: &[],
            headers: &headers,
        };
        let reply = self.asking.get(feed, extras).await;
        let reply = reply.map_err(|error| error.to_string())?;
        if !reply.is_ok() {
            return Err(format!("HTTP {}", reply.status));
        }
        let told = Reply::json(&reply).ok_or("the answer isn't JSON")?;
        let release = read::release(&told, host(feed));
        release.ok_or_else(|| "the answer has no tag_name".to_owned())
    }

    /// The newest release, on which every forge that answers agrees.
    ///
    /// # Errors
    ///
    /// [`NoRelease`].
    pub async fn latest(&self, feeds: &[String]) -> Result<Release, NoRelease> {
        let (mut told, mut failed) = (Vec::new(), Vec::new());
        for feed in feeds {
            match self.ask(feed).await {
                Ok(release) => told.push(release),
                Err(why) => {
                    let forge = host(feed);
                    tracing::warn!("{forge} tells of no release, the other forges decide: {why}");
                    failed.push(format!("{forge}: {why}"));
                }
            }
        }
        if told.iter().any(|release| release.tag != told[0].tag) {
            let named = told
                .iter()
                .map(|release| format!("{} says {}", release.forge, release.tag));
            let named = named.collect::<Vec<_>>().join(", ");
            tracing::warn!("the forges disagree about the latest release: {named}");
            return Err(NoRelease::Disagreeing(named));
        }
        let first = told.into_iter().next();
        first.ok_or_else(|| NoRelease::Unanswered(failed.join("; ")))
    }
}
