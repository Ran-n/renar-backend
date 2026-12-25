/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.992066
+ Revised: 	2026/12/25 16:38:38.337170
*/

//! Where a title's pictures are: what the database keeps, and the addresses answers give. Every
//! picture an answer names is one of this server's own, so no answer says which catalogue it
//! came from.

use std::sync::LazyLock;

use data_encoding::{BASE64URL_NOPAD, Encoding};

/// The film catalogue's pictures, as their addresses are stored.
pub const IMAGE_BASE: &str = "https://image.tmdb.org/t/p";
/// A poster there, as it is stored.
pub const POSTER_BASE: &str = "https://image.tmdb.org/t/p/w500";
/// A backdrop there.
pub const BACKDROP_BASE: &str = "https://image.tmdb.org/t/p/w780";
const TVDB_BASE: &str = "https://artworks.thetvdb.com/";
const COVERS_BASE: &str = "https://covers.openlibrary.org/b/id/";
/// The size answers name for a poster.
pub const POSTER_SIZE: &str = "w342";
/// For a backdrop.
pub const BACKDROP_SIZE: &str = "w780";
/// For the still of an episode.
pub const STILL_SIZE: &str = "w300";
/// For a person's photo.
pub const PERSON_SIZE: &str = "w185";
/// A poster of `TheTVDB` is kept under its whole address, in a column of this size.
pub const LONGEST_POSTER: usize = 255;
const LONGEST_FILE: usize = 200;
/// Python's reader doesn't mind what the bits past the last byte are.
static LETTERS: LazyLock<Encoding> = LazyLock::new(|| {
    let mut letters = BASE64URL_NOPAD.specification();
    letters.check_trailing_bits = false;
    letters.encoding().expect("the same letters as before")
});
const LONGEST_ARTWORK_ID: usize = 300;
const ENDINGS: [&str; 4] = [".jpg", ".jpeg", ".png", ".webp"];

/// A title's poster or backdrop.
#[must_use]
pub fn title_url(id: i32, kind: &str) -> String {
    let size = if kind == "backdrop" {
        BACKDROP_SIZE
    } else {
        POSTER_SIZE
    };
    format!("/images/titles/{id}/{kind}?size={size}")
}

/// The still of an episode.
#[must_use]
pub fn still_url(id: i32, (season, episode): (i32, i64)) -> String {
    format!("/images/titles/{id}/seasons/{season}/episodes/{episode}/still?size={STILL_SIZE}")
}

/// A person's photo.
#[must_use]
pub fn person_url(id: i32) -> String {
    format!("/images/people/{id}?size={PERSON_SIZE}")
}

/// The cover of an edition.
#[must_use]
pub fn edition_url(id: i32) -> String {
    format!("/images/editions/{id}?size={POSTER_SIZE}")
}

/// A cover by its own number, for what has no edition.
#[must_use]
pub fn cover_url(id: i32) -> String {
    format!("/images/covers/{id}?size={POSTER_SIZE}")
}

/// A picture chosen from the catalogue's others.
#[must_use]
pub fn artwork_url(id: &str, size: &str) -> String {
    format!("/images/artwork/{id}?size={size}")
}

/// Whether a path is a file of the film catalogue: `/abc.jpg`. Its names are plain words;
/// anything else would let a stranger store one picture under endless names.
#[must_use]
pub fn is_catalogue_file(path: &str) -> bool {
    let Some(name) = path.strip_prefix('/') else {
        return false;
    };
    let stem = ENDINGS.iter().find_map(|ending| name.strip_suffix(ending));
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
    stem.is_some_and(|stem| (1..=LONGEST_FILE).contains(&stem.len()) && stem.bytes().all(is_plain))
}

/// What a picture is called where one is chosen: its file, in letters an address can hold.
#[must_use]
pub fn artwork_id(path: &str) -> Option<String> {
    is_catalogue_file(path).then(|| BASE64URL_NOPAD.encode(path.as_bytes()))
}

/// The file of a picture called so.
#[must_use]
pub fn artwork_path(id: &str) -> Option<String> {
    if id.len() > LONGEST_ARTWORK_ID {
        return None;
    }
    let bytes = LETTERS.decode(id.as_bytes()).ok()?;
    let path = String::from_utf8(bytes).ok()?;
    is_catalogue_file(&path).then_some(path)
}

/// The file in a stored address of the film catalogue, whatever its size.
fn catalogue_file(address: &str) -> Option<&str> {
    let rest = address.strip_prefix(IMAGE_BASE)?.strip_prefix('/')?;
    let start = rest.find('/')?;
    let is_size = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let is_sound = start > 0 && rest[..start].bytes().all(is_size);
    Some(&rest[start..]).filter(|file| is_sound && is_catalogue_file(file))
}

/// What a picture taken from this address is called where one is chosen.
#[must_use]
pub fn artwork_of_source(address: &str) -> Option<String> {
    artwork_id(catalogue_file(address)?)
}

fn cover_number(digits: &str) -> Option<i32> {
    let is_number = digits.len() <= 10
        && !digits.starts_with('0')
        && digits.bytes().all(|byte| byte.is_ascii_digit());
    digits.parse().ok().filter(|_| is_number)
}

/// The number of a cover in either form it is stored in: `/books/cover/12?size=M`, and
/// `/images/covers/12?size=w342`, as an answer gave it.
fn cover_of(stored: &str) -> Option<i32> {
    let old = stored.strip_prefix("/books/cover/");
    if let Some((digits, size)) = old.and_then(|rest| rest.split_once("?size=")) {
        return cover_number(digits).filter(|_| matches!(size, "S" | "M" | "L"));
    }
    let (digits, size) = stored
        .strip_prefix("/images/covers/")?
        .split_once("?size=w")?;
    let is_width = matches!(size.len(), 2 | 3) && size.bytes().all(|byte| byte.is_ascii_digit());
    cover_number(digits).filter(|_| is_width)
}

/// Where a stored picture is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredPicture<'a> {
    /// A file of the film catalogue.
    Catalogue(&'a str),
    /// A cover of the book catalogue.
    Cover(i32),
    /// An address of `TheTVDB`.
    Tvdb(&'a str),
}

/// Reads what a title has as its poster or backdrop. None for what can't be served.
#[must_use]
pub fn stored_picture(stored: &str) -> Option<StoredPicture<'_>> {
    if let Some(file) = catalogue_file(stored) {
        return Some(StoredPicture::Catalogue(file));
    }
    if let Some(cover) = cover_of(stored) {
        return Some(StoredPicture::Cover(cover));
    }
    let rest = stored.strip_prefix(TVDB_BASE)?;
    let is_sound = !rest.is_empty()
        && !rest.contains(renar_model_auth::is_space)
        && stored.chars().count() <= LONGEST_POSTER;
    is_sound.then_some(StoredPicture::Tvdb(stored))
}

/// Whether an address may be the poster everyone sees: only a catalogue's, or a title could show
/// a picture of anybody's server.
#[must_use]
pub fn is_shared_poster(address: &str) -> bool {
    let of_the_films = address.strip_prefix(IMAGE_BASE);
    of_the_films.is_some_and(|rest| rest.starts_with('/'))
        || address.starts_with(TVDB_BASE)
        || address.starts_with(COVERS_BASE)
        || cover_of(address).is_some()
}
