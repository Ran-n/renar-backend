/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.415308
+ Revised: 	2026/12/28 15:01:06.969573
*/

//! Makes an export: one JSON file for each kind of data, and the pictures its owner uploaded,
//! packed as a 7z archive.
//!
//! Only rows of its owner's are read. The archive has no table a spreadsheet would open, so no
//! text in it can pass for a formula.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, BufReader, BufWriter};
use std::path::Path;

use chrono::{DateTime, Utc};
use renar_api_shared::{ApiError, App, aside};
use renar_platform_database::transfers::NamedPicture;
use renar_platform_pictures::Pictures;
use renar_platform_updates::{make_folder, put_in_place};
use serde::Serialize;
use sevenz_rust2::encoder_options::Lzma2Options;
use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod};

use super::write::{iso, object, unwritten};
use super::{account, activity, delete_export, file_of, library, people, queue};
use crate::renar::{FORMAT, VERSION};
use crate::scratch::Scratch;

/// The files, in the order they are packed. The first one says what the archive is.
const FILES: [&str; 9] = [
    "manifest.json",
    "profile.json",
    "library.json",
    "comments.json",
    "social.json",
    "lists.json",
    "reviews.json",
    "badges.json",
    "activity.json",
];
/// How far back the packer looks for something it has seen. It takes about ten times this in
/// memory, and a larger one saves little on files this small.
const DICTIONARY: u32 = 1024 * 1024;

#[derive(Serialize)]
struct Manifest {
    format: &'static str,
    version: i64,
    #[serde(serialize_with = "iso")]
    exported_at: DateTime<Utc>,
}

/// The pictures an export carries, by their hashes: those that were uploaded. One chosen at the
/// catalogue is named by its address instead.
#[derive(Debug, Default)]
pub struct Uploaded(BTreeSet<String>);

impl Uploaded {
    /// What an export calls a picture, noting it if the archive has to carry it.
    pub fn name(&mut self, picture: Option<NamedPicture>) -> Option<String> {
        let picture = picture?;
        let source = picture.source.filter(|source| !source.is_empty());
        Some(source.unwrap_or_else(|| {
            let name = format!("images/{}.jpg", picture.hash);
            self.0.insert(picture.hash);
            name
        }))
    }
}

/// What goes into an archive.
struct Contents {
    scratch: Scratch,
    uploaded: Uploaded,
}

/// Reads everything of someone's from the database into files. None when they are gone.
async fn gather(app: &App, user: i32) -> Result<Option<Contents>, ApiError> {
    let scratch = Scratch::new(&app.settings.media_dir).map_err(|error| unwritten(&error))?;
    let mut uploaded = Uploaded::default();
    let mut work = app.database.begin().await?;
    let place = |name: &str| scratch.file(name);
    let Some(account) = work.account(user).await? else {
        return Ok(None);
    };
    let manifest = Manifest {
        format: FORMAT,
        version: VERSION,
        exported_at: Utc::now(),
    };
    object(&place("manifest.json"), &manifest)?;
    let Some(profile) = account::profile(&mut work, (&account, &mut uploaded)).await? else {
        return Ok(None);
    };
    object(&place("profile.json"), &profile)?;
    library::write(&mut work, (user, &place("library.json")), &mut uploaded).await?;
    people::write_comments(&mut work, user, &place("comments.json")).await?;
    let social = people::social(&mut work, user).await?;
    object(&place("social.json"), &social)?;
    object(
        &place("lists.json"),
        &account::lists(&mut work, user).await?,
    )?;
    people::write_reviews(&mut work, user, &place("reviews.json")).await?;
    let badges = account::badges(&mut work, user).await?;
    object(&place("badges.json"), &badges)?;
    let activity = activity::activity(&mut work, user).await?;
    object(&place("activity.json"), &activity)?;
    Ok(Some(Contents { scratch, uploaded }))
}

type Archive = ArchiveWriter<BufWriter<File>>;

fn pack_file(
    archive: &mut Archive,
    (name, path): (&str, &Path),
    method: EncoderConfiguration,
) -> Result<(), io::Error> {
    let file = BufReader::new(File::open(path)?);
    archive.set_content_methods(vec![method]);
    let packed = archive.push_archive_entry(ArchiveEntry::new_file(name), Some(file));
    packed.map(|_| ()).map_err(io::Error::other)
}

/// Packs the files. A JPEG is as small as it gets, so it is taken as it is.
fn pack(contents: &Contents, pictures: &Pictures, to: &Path) -> Result<(), io::Error> {
    let archive = ArchiveWriter::new(BufWriter::new(File::create(to)?));
    let mut archive = archive.map_err(io::Error::other)?;
    let mut options = Lzma2Options::from_level(6);
    options.set_dictionary_size(DICTIONARY);
    for name in FILES {
        let method = EncoderConfiguration::new(EncoderMethod::LZMA2);
        let method = method.with_options(options.clone().into());
        let file = contents.scratch.file(name);
        pack_file(&mut archive, (name, &file), method)?;
    }
    for hash in &contents.uploaded.0 {
        let path = pictures.path(hash);
        if !path.is_file() {
            tracing::error!("export: image {hash} has no file in the store");
            continue;
        }
        let name = format!("images/{hash}.jpg");
        let method = EncoderConfiguration::new(EncoderMethod::COPY);
        pack_file(&mut archive, (&name, &path), method)?;
    }
    archive.finish()?.into_inner()?.sync_all()
}

/// Packs next to the place, then renames: nobody ever downloads half an export.
fn pack_beside(contents: &Contents, pictures: &Pictures, to: &Path) -> Result<(), io::Error> {
    make_folder(to.parent().unwrap_or(to))?;
    let part = contents.scratch.file("export.7z");
    pack(contents, pictures, &part)?;
    put_in_place(&part, to)
}

/// Makes someone's export and writes down that it is ready. Of an account that is gone nothing
/// is left behind.
///
/// # Errors
///
/// When the database or the disk fails.
pub async fn build(app: &App, user: i32) -> Result<(), ApiError> {
    let Some(contents) = gather(app, user).await? else {
        return Ok(());
    };
    let (pictures, to) = (app.pictures.clone(), file_of(app, user));
    let packed = aside(move || pack_beside(&contents, &pictures, &to)).await?;
    packed.map_err(|error| unwritten(&error))?;
    if !queue::finish(app, (user, None)).await? {
        delete_export(app, user).await;
    }
    Ok(())
}
