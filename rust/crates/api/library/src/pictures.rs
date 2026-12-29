/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.527883
+ Revised: 	2026/12/29 18:33:54.279519
*/

//! Premium: someone's own poster and backdrop for a title of their library, and pictures for
//! episodes. What everyone shares is never touched, and whoever was premium can always go back.

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{Answer, ApiError, App, Call, Fields, Text, Upload, Whole, json};
use renar_api_titles::download_artwork;
use renar_model_titles::{Kind, artwork_of_source, artwork_path};
use renar_platform_database::library::{Slot, Still};
use renar_platform_database::{Account, Entry, Work};
use renar_platform_pictures::{BACKDROP, Fit, POSTER, PictureError, normal_jpeg};
use serde::Serialize;

use crate::owned::{NOT_FOUND, held, number, owned, told};
use crate::requests::{LARGEST, unprocessable};

const NOT_PREMIUM: ApiError =
    ApiError::Refused(StatusCode::FORBIDDEN, "Premium subscription required");
const LONGEST_UPLOAD: usize = 8_000_000;

/// Where a picture comes from: an upload, or the film catalogue's by its artwork id.
enum Source {
    Upload(String),
    Artwork(String),
}

/// The body that names a picture. A problem of it stands in for one that can't be used.
fn read_source(fields: &mut Fields) -> Source {
    let upload = Text::any().nullable().long(1, LONGEST_UPLOAD);
    let upload = fields.optional("image_b64", &upload);
    let artwork = fields.optional("artwork_id", &Text::any().nullable().long(1, 300));
    if fields.is_sound() {
        if upload.is_some() == artwork.is_some() {
            fields.refuse("Provide exactly one of image_b64 or artwork_id");
        } else if artwork
            .as_deref()
            .is_some_and(|id| artwork_path(id).is_none())
        {
            fields.refuse("artwork_id must name a picture from the catalog");
        }
    }
    match upload {
        Some(upload) => Source::Upload(upload),
        None => Source::Artwork(artwork.unwrap_or_default()),
    }
}

/// The JPEG to keep, and the address it was fetched from.
async fn picture(
    (app, user_id): (&App, i32),
    (source, size, fit): (Source, &str, Fit),
) -> Result<(Vec<u8>, Option<String>), ApiError> {
    let id = match source {
        Source::Upload(base64) => {
            let upload = Upload {
                base64,
                crop: None,
                fit,
            };
            return Ok((app.read_upload(user_id, upload).await?, None));
        }
        Source::Artwork(id) => id,
    };
    let (bytes, address) = download_artwork(app, (&id, size)).await?;
    let read = move || normal_jpeg(&bytes, fit, None);
    let read = app.decode_for(user_id, read).await?;
    let jpeg = read.map_err(|problem| {
        unprocessable(match problem {
            PictureError::TooLarge => "That image is too large",
            PictureError::Unreadable => "Could not read that image file",
        })
    })?;
    Ok((jpeg, Some(address)))
}

fn check_premium(account: &Account) -> Result<(), ApiError> {
    if account.is_premium(Utc::now()) {
        Ok(())
    } else {
        Err(NOT_PREMIUM)
    }
}

/// The entry, held, and who it is.
async fn hold(app: &App, account: &Account, id: i32) -> Result<(Work, Entry), ApiError> {
    let mut work = app.database.begin().await?;
    let entry = held(&mut work, account, id).await?;
    Ok((work, entry))
}

/// A picture to keep, and the address it was fetched from.
type Kept = (Vec<u8>, Option<String>);

/// Hangs a picture up on an entry in place of the one there. Done to its end, as the file is on the disk
/// before the database knows of it, and the old one goes after.
async fn hang(
    app: App,
    (account, id): (Account, i32),
    (slot, (bytes, address)): (Slot, Kept),
) -> Result<(), ApiError> {
    let (mut work, entry) = hold(&app, &account, id).await?;
    let kept = (bytes, address.as_deref());
    let row = app.keep_picture(&mut work, kept).await?;
    let old = work.set_entry_picture(&entry, (slot, Some(row))).await?;
    work.commit().await?;
    app.drop_pictures(old).await;
    Ok(())
}

/// The same for an episode. Gives the stills of the series.
async fn hang_still(
    app: App,
    (account, id): (Account, i32),
    (episode, (bytes, address)): ((i32, i32), Kept),
) -> Result<Vec<Still>, ApiError> {
    let (mut work, entry) = hold(&app, &account, id).await?;
    let kept = (bytes, address.as_deref());
    let row = app.keep_picture(&mut work, kept).await?;
    let old = work.set_still(entry.id, (episode, row)).await?;
    let stills = work.stills(entry.id).await?;
    work.commit().await?;
    app.drop_pictures(old).await;
    Ok(stills)
}

async fn answer_entry(call: &Call, account: &Account, id: i32) -> Answer {
    let mut work = call.app.database.begin().await?;
    let entry = owned(&mut work, account, id.into()).await?;
    told((&mut work, &call.asked), account, (entry, StatusCode::OK)).await
}

/// Which of the two, at which size of the catalogue and how large it is kept.
fn kept_as(slot: Slot) -> (&'static str, Fit) {
    match slot {
        Slot::Poster => ("w500", POSTER),
        Slot::Backdrop => ("w780", BACKDROP),
    }
}

async fn set(mut call: Call, slot: Slot) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    check_premium(&account)?;
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let mut fields = sent.fields();
    let source = read_source(&mut fields);
    Fields::finish_all([path, fields])?;
    let entry = owned(&mut work, &account, id).await?;
    drop(work);
    let (size, fit) = kept_as(slot);
    let app = &call.app;
    let picture = picture((app, account.id), (source, size, fit)).await?;
    let change = hang(app.clone(), (account.clone(), entry.id), (slot, picture));
    app.to_the_end(change).await?;
    answer_entry(&call, &account, entry.id).await
}

async fn clear(call: Call, slot: Slot) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    path.finish()?;
    let entry = owned(&mut work, &account, id).await?;
    let entry = held(&mut work, &account, entry.id).await?;
    let old = work.set_entry_picture(&entry, (slot, None)).await?;
    work.commit().await?;
    call.app.drop_pictures(old).await;
    answer_entry(&call, &account, entry.id).await
}

/// `PUT /media/{item_id}/poster`
pub async fn set_poster(call: Call) -> Answer {
    set(call, Slot::Poster).await
}

/// `DELETE /media/{item_id}/poster`
pub async fn clear_poster(call: Call) -> Answer {
    clear(call, Slot::Poster).await
}

/// `PUT /media/{item_id}/backdrop`
pub async fn set_backdrop(call: Call) -> Answer {
    set(call, Slot::Backdrop).await
}

/// `DELETE /media/{item_id}/backdrop`
pub async fn clear_backdrop(call: Call) -> Answer {
    clear(call, Slot::Backdrop).await
}

#[derive(Serialize)]
struct StillOut {
    still_url: Option<String>,
    still_artwork_id: Option<String>,
}

fn episode_path(call: &Call) -> (Fields, i64, (i32, i32)) {
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let season = number(path.required("season", &Whole::between(0, LARGEST)));
    let episode = number(path.required("episode", &Whole::between(0, LARGEST)));
    (path, id, (season, episode))
}

/// `PUT /media/{item_id}/episodes/{season}/{episode}/still`
pub async fn set_still(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    check_premium(&account)?;
    let (path, id, episode) = episode_path(&call);
    let mut fields = sent.fields();
    let source = read_source(&mut fields);
    Fields::finish_all([path, fields])?;
    let entry = owned(&mut work, &account, id).await?;
    if entry.title.kind != Kind::Series {
        return Err(unprocessable("Only a TV show has episodes"));
    }
    drop(work);
    let app = &call.app;
    let picture = picture((app, account.id), (source, "original", BACKDROP)).await?;
    let change = hang_still(app.clone(), (account, entry.id), (episode, picture));
    let stills = app.to_the_end(change).await?;
    let still = stills
        .into_iter()
        .find(|still| (still.season, still.episode) == episode)
        .ok_or(NOT_FOUND)?;
    let out = StillOut {
        still_url: Some(format!("/images/{}", still.hash)),
        still_artwork_id: still.source.as_deref().and_then(artwork_of_source),
    };
    json(StatusCode::OK, &out)
}

/// `DELETE /media/{item_id}/episodes/{season}/{episode}/still`
pub async fn clear_still(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (path, id, episode) = episode_path(&call);
    path.finish()?;
    let entry = owned(&mut work, &account, id).await?;
    let entry = held(&mut work, &account, entry.id).await?;
    let old = work.clear_still(entry.id, episode).await?;
    work.commit().await?;
    call.app.drop_pictures(old).await;
    let out = StillOut {
        still_url: None,
        still_artwork_id: None,
    };
    json(StatusCode::OK, &out)
}
