/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:24:17.834354
+ Revised: 	2026/12/26 00:24:17.834354
*/

//! Whether a file is the one its release was signed with. The signatures are minisign's, as
//! `release_signature.py` makes them: anyone can check one with `minisign -Vm <file> -P <key>`.
//!
//! ```text
//! untrusted comment: signature from renar-backend-sign
//! base64("ED" + the key's id + a signature of the file's BLAKE2b-512 hash)
//! trusted comment: renar-backend-release-v2 version:<version> file:<name> blake3:<hash>
//! base64(a signature of the first signature + the trusted comment)
//! ```
//!
//! The comment is checked before the file is downloaded, and the file itself afterwards. The keys
//! are part of the program: no setting changes them.

use data_encoding::{BASE64, HEXLOWER};
use ring::signature::{ED25519, UnparsedPublicKey};

/// The longest signature that is read, in bytes.
pub(crate) const LONGEST: usize = 1024;
const KEYS: &str = include_str!("../data/release_keys.txt");
const STATEMENT: &str = "renar-backend-release-v2";
const UNTRUSTED: &str = "untrusted comment: ";
const TRUSTED: &str = "trusted comment: ";
/// How a public key begins, and how the signature of a file's hash does.
const KEY: &[u8] = b"Ed";
const HASHED: &[u8] = b"ED";
const ID: usize = 8;
const SIGNATURE: usize = 64;

/// Why a release's signature is refused, for the log and the panel.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BadSignature {
    /// It isn't one.
    #[error("the signature can't be read: {0}")]
    Unreadable(&'static str),
    /// None of the keys this program trusts made it.
    #[error("it isn't signed with a key this server trusts")]
    Stranger,
    /// It is a good signature of something else.
    #[error("the signature is another file's: {0}")]
    Another(String),
    /// The file isn't the one that was signed.
    #[error("the downloaded file isn't the signed one")]
    OtherFile,
}

/// What a signature must say.
#[derive(Debug, Clone, Copy)]
pub struct Statement<'a> {
    /// The release's version.
    pub version: &'a str,
    /// The file's name.
    pub file: &'a str,
    /// The file's BLAKE3 hash.
    pub blake3: &'a str,
}

#[derive(Debug, Clone)]
struct Key {
    id: [u8; ID],
    public: Vec<u8>,
}

/// The keys whose signatures count.
#[derive(Debug, Clone)]
pub struct Keys(Vec<Key>);

/// A signature whose comment was checked: it names the file that was asked for.
#[derive(Debug, Clone)]
pub struct Signed {
    key: Key,
    of_file: Vec<u8>,
}

/// The parts of a signature.
struct Parts<'a> {
    id: [u8; ID],
    of_file: Vec<u8>,
    comment: &'a str,
    of_comment: Vec<u8>,
}

fn read(text: &str) -> Result<Parts<'_>, BadSignature> {
    let wrong = BadSignature::Unreadable;
    let lines: Vec<&str> = text.trim_matches(['\r', '\n']).lines().collect();
    let [untrusted, first, trusted, second] = lines[..] else {
        return Err(wrong("it hasn't four lines"));
    };
    if !untrusted.starts_with(UNTRUSTED) {
        return Err(wrong("it has no untrusted comment"));
    }
    let comment = trusted.strip_prefix(TRUSTED);
    let comment = comment.ok_or_else(|| wrong("it has no trusted comment"))?;
    let decoded = |line: &str| BASE64.decode(line.trim().as_bytes());
    let first = decoded(first).map_err(|_| wrong("its first signature isn't base64"))?;
    let second = decoded(second).map_err(|_| wrong("its second signature isn't base64"))?;
    let rest = first.strip_prefix(HASHED);
    let rest = rest.ok_or_else(|| wrong("it isn't one of a hash (ED)"))?;
    let (id, of_file) = rest
        .split_first_chunk()
        .filter(|(_, of_file)| of_file.len() == SIGNATURE && second.len() == SIGNATURE)
        .ok_or_else(|| wrong("a part of it has the wrong length"))?;
    Ok(Parts {
        id: *id,
        of_file: of_file.to_vec(),
        comment,
        of_comment: second,
    })
}

impl Key {
    fn read(line: &str) -> Option<Self> {
        let bytes = BASE64.decode(line.as_bytes()).ok()?;
        let (id, public) = bytes.strip_prefix(KEY)?.split_first_chunk()?;
        let public = public.to_vec();
        (public.len() == 32).then_some(Self { id: *id, public })
    }

    fn made(&self, signature: &[u8], of: &[u8]) -> bool {
        let key = UnparsedPublicKey::new(&ED25519, &self.public);
        key.verify(of, signature).is_ok()
    }
}

impl Keys {
    /// The ones this program was built with.
    #[must_use]
    pub fn built_in() -> Self {
        Self::read(KEYS)
    }

    /// The keys of a text: one a line, as minisign writes them. Lines with anything else count for
    /// nothing.
    #[must_use]
    pub fn read(text: &str) -> Self {
        Self(text.lines().filter_map(Key::read).collect())
    }

    /// How many there are.
    #[must_use]
    pub const fn count(&self) -> usize {
        self.0.len()
    }

    /// Checks that a signature is by one of the keys and says this of the file.
    ///
    /// # Errors
    ///
    /// [`BadSignature`].
    pub fn check(&self, text: &str, says: Statement<'_>) -> Result<Signed, BadSignature> {
        let parts = read(text)?;
        let key = self.0.iter().find(|key| key.id == parts.id);
        let key = key.ok_or(BadSignature::Stranger)?;
        let of = [parts.of_file.as_slice(), parts.comment.as_bytes()].concat();
        if !key.made(&parts.of_comment, &of) {
            return Err(BadSignature::Stranger);
        }
        if parts.comment != says.text() {
            return Err(BadSignature::Another(parts.comment.to_owned()));
        }
        let (key, of_file) = (key.clone(), parts.of_file);
        Ok(Signed { key, of_file })
    }
}

impl Statement<'_> {
    /// The trusted comment that says it.
    #[must_use]
    pub fn text(&self) -> String {
        let (version, file, hash) = (self.version, self.file, self.blake3);
        format!("{STATEMENT} version:{version} file:{file} blake3:{hash}")
    }
}

impl Signed {
    /// Checks that a file with this BLAKE2b-512 hash is the signed one.
    ///
    /// # Errors
    ///
    /// When it isn't.
    pub fn is_of(&self, blake2b: &[u8]) -> Result<(), BadSignature> {
        let is_it = self.key.made(&self.of_file, blake2b);
        is_it.then_some(()).ok_or(BadSignature::OtherFile)
    }
}

/// The hash of a `.b3` file for the file of this name: `<64 hexadecimal digits>  <name>`, or the
/// digits alone.
pub(crate) fn sum_for(text: &str, name: &str) -> Option<String> {
    let sum = |line: &str| {
        let mut words = line.split_whitespace();
        let (sum, named) = (words.next()?.to_ascii_lowercase(), words.last());
        let is_its = named.is_none_or(|named| named.trim_start_matches('*') == name);
        let bytes = HEXLOWER.decode(sum.as_bytes()).ok()?;
        (is_its && bytes.len() == 32).then_some(sum)
    };
    text.lines().find_map(sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_keys_are_those_everyone_is_told() {
        let readme = include_str!("../../../../../README.md");
        let told: Vec<&str> = readme
            .lines()
            .filter(|line| line.starts_with("RW"))
            .collect();
        let built_in: Vec<&str> = KEYS.lines().filter(|line| line.starts_with("RW")).collect();
        assert_eq!(told, built_in);
        assert_eq!(Keys::built_in().count(), 2);
        for key in Keys::built_in().0 {
            assert_eq!(key.id, blake3::hash(&key.public).as_bytes()[..ID]);
        }
    }

    #[test]
    fn a_sum_is_the_one_beside_the_name() {
        let (one, other) = ("0a".repeat(32), "0b".repeat(32));
        let text = format!("{other}  other\n{} *file\n", one.to_uppercase());
        assert_eq!(sum_for(&text, "file"), Some(one.clone()));
        assert_eq!(sum_for(&format!("{one}\n"), "file"), Some(one));
        for wrong in ["", "0a  file", "zz  file", &format!("{other}  other")] {
            assert_eq!(sum_for(wrong, "file"), None, "{wrong}");
        }
    }
}
