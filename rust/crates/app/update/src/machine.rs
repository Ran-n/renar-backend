/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.133842
+ Revised: 	2026/12/26 01:58:44.988466
*/

//! What the updater needs of the computer. The tests have a computer of their own, on which
//! things go wrong when they should.

use std::fmt::Display;
use std::io;
use std::path::Path;

use serde::Deserialize;

/// Why something didn't work, in words that anyone on the computer may read: never a value of the
/// database, nor its address.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Trouble(pub String);

impl Trouble {
    /// One with the words of an error.
    pub fn of(error: impl Display) -> Self {
        Self(error.to_string())
    }
}

/// Whether something worked.
pub type Done<T = ()> = Result<T, Trouble>;

/// What a program says of itself (`renar-server schema`). It is how the installed version and a
/// newer one understand each other, so no name here may ever go.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Needs {
    /// Its version.
    pub version: String,
    /// The revision its database must be at.
    pub revision: String,
    /// The revisions it can bring a database up to date from, that one included.
    pub from: Vec<String>,
}

/// See the module.
pub trait Machine {
    /// Stops the server, and waits until it has ended.
    fn stop(&self) -> impl Future<Output = Done>;
    /// Starts the installed program as the server. One that runs already is left alone.
    fn start(&self) -> impl Future<Output = Done>;
    /// Makes sure that a server that runs answers as this version, where the updater will look for
    /// the new one. One that doesn't run isn't asked.
    fn is_found(&self, version: &str) -> impl Future<Output = Done>;
    /// Waits until the server answers as this version.
    fn answers(&self, version: &str) -> impl Future<Output = Done>;
    /// Asks a program what it needs, which also shows that it runs on this computer.
    fn needs(&self, program: &Path) -> impl Future<Output = Done<Needs>>;
    /// Has a program bring the database up to date.
    fn migrate(&self, program: &Path) -> impl Future<Output = Done>;
    /// How many bytes the disk of a folder has room for.
    ///
    /// # Errors
    ///
    /// When it doesn't say.
    fn free_space(&self, folder: &Path) -> io::Result<u64>;
}
