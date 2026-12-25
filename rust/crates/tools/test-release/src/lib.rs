/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:24:16.786874
+ Revised: 	2026/12/26 00:24:16.786874
*/

//! Releases signed with a key that is no secret, for tests. No server trusts it, unless it was
//! built with its public half in place of the real ones, as the test of the update units does.

use blake2::{Blake2b512, Digest};
use data_encoding::BASE64;
use ring::signature::{Ed25519KeyPair, KeyPair};

/// The made-up key's seed: everyone can sign with it.
const SEED: [u8; 32] = [7; 32];

fn pair(seed: [u8; 32]) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&seed).expect("any 32 bytes are a seed")
}

/// A key's id: the start of the public key's BLAKE3 hash, as with the real keys.
fn id(pair: &Ed25519KeyPair) -> [u8; 8] {
    let hash = blake3::hash(pair.public_key().as_ref());
    *hash.as_bytes().first_chunk().expect("32 bytes")
}

/// The public key, as minisign writes it.
///
/// # Panics
///
/// Never, as everywhere in this crate.
#[must_use]
pub fn public_key() -> String {
    let pair = pair(SEED);
    BASE64.encode(&[b"Ed", id(&pair).as_slice(), pair.public_key().as_ref()].concat())
}

/// The `.b3` file of a file.
#[must_use]
pub fn sum_file(name: &str, content: &[u8]) -> String {
    format!("{}  {name}\n", blake3::hash(content).to_hex())
}

/// What a release's signature says of a file.
#[must_use]
pub fn statement(version: &str, name: &str, content: &[u8]) -> String {
    let hash = blake3::hash(content).to_hex();
    format!("renar-backend-release-v2 version:{version} file:{name} blake3:{hash}")
}

/// The `.minisig` file of a file, by the made-up key, with this trusted comment.
#[must_use]
pub fn signature(comment: &str, content: &[u8]) -> String {
    signature_by(SEED, comment, content)
}

/// The same by another key, whose id is the made-up one's: a forger can write any id.
#[must_use]
pub fn forged_signature(comment: &str, content: &[u8]) -> String {
    signature_by([8; 32], comment, content)
}

fn signature_by(seed: [u8; 32], comment: &str, content: &[u8]) -> String {
    let (key, id) = (pair(seed), id(&pair(SEED)));
    let of_file = key.sign(&Blake2b512::digest(content));
    let of_comment = key.sign(&[of_file.as_ref(), comment.as_bytes()].concat());
    let first = BASE64.encode(&[b"ED", id.as_slice(), of_file.as_ref()].concat());
    let second = BASE64.encode(of_comment.as_ref());
    format!("untrusted comment: a test\n{first}\ntrusted comment: {comment}\n{second}\n")
}
