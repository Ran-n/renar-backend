/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:24:17.332518
+ Revised: 	2026/12/26 02:13:44.160449
*/

//! The built program of a release: its three files, and getting it only when it is signed.

use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

use blake2::{Blake2b512, Digest};
use renar_outside_http::{Client, Extras, NotTaken, Unanswered};

use crate::signature::{LONGEST, sum_for};
use crate::{AGENT, BadSignature, Forges, Keys, Release, Statement, version_numbers};

/// The largest program that is downloaded. Today's has some 20 MB.
pub const LARGEST_PROGRAM: usize = 200_000_000;
/// The longest `.b3` file that is read: a sum and a name.
const LONGEST_SUM: usize = 4096;

/// A release that can't be installed here. The text is for an operator.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoProgram {
    /// Its tag names no version.
    #[error("The latest release has no version: {0:?}.")]
    Unversioned(String),
    /// It has none for this system, or lacks its checksum.
    #[error("Release {0} has no {1} with its {1}.b3 checksum.")]
    Missing(String, String),
    /// It lacks the signature.
    #[error("Blocked: the release isn't signed with this server's key (no {0}.minisig).")]
    Unsigned(String),
}

/// Why a program wasn't downloaded. Nothing of it is left.
#[derive(Debug, thiserror::Error)]
pub enum NotFetched {
    /// The forge doesn't give a file of it.
    #[error("{0} can't be downloaded: {1}")]
    Unanswered(String, String),
    /// Its checksum file says nothing of it.
    #[error("{0}.b3 has no sum for {0}")]
    Sumless(String),
    /// The signature is refused.
    #[error("Blocked: {0}")]
    Signature(#[from] BadSignature),
    /// What came isn't what the checksum says.
    #[error("{0} doesn't match its BLAKE3 sum")]
    Damaged(String),
    /// It can't be kept.
    #[error("the program can't be saved: {0}")]
    Disk(#[source] io::Error),
}

/// The files of a release's program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// The release's version.
    pub version: String,
    /// The file's name.
    pub name: String,
    address: String,
    sum: String,
    signature: String,
}

/// The name of the program of a version for this system: `renar-server-1.2.3-linux-x86_64`.
#[must_use]
pub fn program_name(version: &str) -> String {
    let (system, processor) = (std::env::consts::OS, std::env::consts::ARCH);
    format!("renar-server-{version}-{system}-{processor}")
}

impl Release {
    /// Its program for this system.
    ///
    /// # Errors
    ///
    /// [`NoProgram`], when a file of it is missing.
    pub fn program(&self) -> Result<Program, NoProgram> {
        let version = self.version().to_owned();
        if version_numbers(&version).is_none() {
            return Err(NoProgram::Unversioned(self.tag.clone()));
        }
        let name = program_name(&version);
        let file = |end: &str| self.file(&format!("{name}{end}")).map(str::to_owned);
        let (Some(address), Some(sum)) = (file(""), file(".b3")) else {
            return Err(NoProgram::Missing(version, name));
        };
        let Some(signature) = file(".minisig") else {
            return Err(NoProgram::Unsigned(name));
        };
        Ok(Program {
            version,
            name,
            address,
            sum,
            signature,
        })
    }
}

/// A file being written, with both of its hashes.
struct Sink {
    file: File,
    blake3: blake3::Hasher,
    blake2b: Blake2b512,
}

impl Sink {
    fn take(&mut self, piece: &[u8]) -> io::Result<()> {
        self.blake3.update(piece);
        self.blake2b.update(piece);
        self.file.write_all(piece)
    }
}

fn not_taken(name: &str, error: NotTaken) -> NotFetched {
    match error {
        NotTaken::Taker(error) => NotFetched::Disk(error),
        other => NotFetched::Unanswered(name.to_owned(), other.to_string()),
    }
}

/// A small text file of a release.
async fn text(client: &Client, (name, address): (&str, &str)) -> Result<String, NotFetched> {
    let extras = Extras {
        query: &[],
        headers: &[("user-agent", AGENT)],
    };
    let reply = client.get(address, extras).await;
    let reply = reply.map_err(|error: Unanswered| not_taken(name, error.into()))?;
    if !reply.is_ok() {
        return Err(not_taken(name, NotTaken::Refused(reply.status)));
    }
    Ok(String::from_utf8_lossy(&reply.body).into_owned())
}

/// A new file that only its owner can open, whatever rights its folder gives to new ones: nobody may
/// change the program between its check and its first run.
fn created(file: &Path) -> io::Result<File> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file)
}

impl Forges {
    /// Downloads a program to a file, which is only left there when one of `keys` signed it as
    /// this version, name and content. The signature is looked at before the program is asked
    /// for. Gives its BLAKE3 hash.
    ///
    /// # Errors
    ///
    /// [`NotFetched`].
    pub async fn fetch(
        &self,
        program: &Program,
        keys: &Keys,
        to: &Path,
    ) -> Result<String, NotFetched> {
        let fetched = self.fetch_checked(program, keys, to).await;
        if fetched.is_err() {
            match std::fs::remove_file(to) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => tracing::error!("a refused download can't be deleted: {error}"),
            }
        }
        fetched
    }

    async fn fetch_checked(
        &self,
        program: &Program,
        keys: &Keys,
        to: &Path,
    ) -> Result<String, NotFetched> {
        let name = &program.name;
        let small = |most| self.asking.clone().at_most(most);
        let (sum_name, signature_name) = (format!("{name}.b3"), format!("{name}.minisig"));
        let sum = text(&small(LONGEST_SUM), (&sum_name, &program.sum)).await?;
        let sum = sum_for(&sum, name).ok_or_else(|| NotFetched::Sumless(name.clone()))?;
        let signature = (signature_name.as_str(), program.signature.as_str());
        let signature = text(&small(LONGEST), signature).await?;
        let says = Statement {
            version: &program.version,
            file: name,
            blake3: &sum,
        };
        let signed = keys.check(&signature, says)?;
        let sink = self.download(program, to).await?;
        if sink.blake3.finalize().to_hex().as_str() != sum {
            return Err(NotFetched::Damaged(name.clone()));
        }
        signed.is_of(&sink.blake2b.finalize())?;
        sink.file.sync_all().map_err(NotFetched::Disk)?;
        Ok(sum)
    }

    async fn download(&self, program: &Program, to: &Path) -> Result<Sink, NotFetched> {
        let mut sink = Sink {
            file: created(to).map_err(NotFetched::Disk)?,
            blake3: blake3::Hasher::new(),
            blake2b: Blake2b512::new(),
        };
        let extras = Extras {
            query: &[],
            headers: &[("user-agent", AGENT)],
        };
        let client = self.fetching.clone().at_most(LARGEST_PROGRAM);
        let taken = client.get_in_pieces(&program.address, extras, |piece| sink.take(piece));
        let taken = taken.await;
        taken.map_err(|error| not_taken(&program.name, error))?;
        Ok(sink)
    }
}
