/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:44:02.133477
+ Revised: 	2026/12/28 13:19:16.216902
*/

//! `/admin/app-releases`: the files that installed apps update themselves with. A build script
//! publishes them with the panel's API token, because it can't type an authenticator code.

mod incoming;

use askama::Template;
use axum::http::StatusCode;
use renar_api_shared::{ApiError, App, Choice, FILES, Fields, Problem, Route, Rule, Text, json};
use renar_api_statistics::releases::{
    PLATFORMS, ReleaseOut, Stored, UploadMeta, all_by_platform, delete, store_upload,
};
use renar_model_auth::strip;
use serde_json::Value;

use crate::html::{Frame, show_ok};
use crate::route::{Visit, page, scripted};
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::target::{not_there, number, refused};
use incoming::Incoming;

const ICON: &str = include_str!("../templates/icons/package.svg");
const LONGEST_NOTES: usize = 2000;
const LONGEST_SIGNATURE: usize = 2048;
const VERSION: &str = r"^\d{1,6}\.\d{1,6}\.\d{1,6}$";

pub fn routes() -> [Route; 3] {
    [
        scripted("/admin/app-releases", upload).long_bodies(FILES, App::may_upload_to_panel),
        page("/admin/app-releases", read),
        scripted("/admin/app-releases/{release_id}/delete", remove),
    ]
}

#[derive(Template)]
#[template(path = "site/releases.html")]
struct ReleasesPage<'a> {
    frame: Frame<'a>,
    platforms: Vec<(String, Vec<ReleaseOut>)>,
}

/// The size of a file as the page says it.
fn megabytes(bytes: i64) -> String {
    let tenths = (bytes.max(0) * 10 + (1 << 19)) >> 20;
    format!("{}.{} MB", tenths / 10, tenths % 10)
}

/// What is asked before a release goes.
fn question(release: &ReleaseOut) -> String {
    let question = format!("Delete {} {}?", release.platform, release.version);
    format!("return confirm({})", Value::from(question))
}

async fn read(visit: Visit, _admin: Admin) -> Shown {
    let mut platforms = all_by_platform(&visit.app).await?;
    platforms.sort_by(|one, other| one.0.cmp(&other.0));
    show_ok(&ReleasesPage {
        frame: Frame {
            root: visit.root(),
            title: "App Releases",
            icon: ICON,
        },
        platforms,
    })
}

fn is_version(text: &str) -> bool {
    let is_number = |part: &str| {
        (1..=6).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 3 && parts.into_iter().all(is_number)
}

/// The rule for the file when it came as a text, or not at all.
struct NoFile;

impl Rule for NoFile {
    type Out = ();

    fn read(&self, given: &Value) -> Result<(), Vec<Problem>> {
        let why = "Expected UploadFile, received: <class 'str'>";
        Err(vec![Problem::refused(why, given.clone())])
    }
}

/// What an upload says beside its file.
struct Told {
    platform: &'static str,
    version: String,
    notes: Option<String>,
    signature: Option<String>,
}

impl Told {
    fn read(form: &mut Fields) -> Self {
        let platform = form.required("platform", &Choice::literal(&PLATFORMS));
        let version = Text::any().like(VERSION, is_version);
        let notes = Text::any().at_most(LONGEST_NOTES);
        let signature = Text::any().at_most(LONGEST_SIGNATURE);
        Self {
            platform,
            version: form.required("version", &version),
            notes: form.optional("notes", &notes),
            signature: form.optional("signature", &signature),
        }
    }

    fn check(&self) -> Result<(), Stop> {
        let notes = self.notes.as_deref();
        if notes.is_some_and(|notes| notes.contains('\0')) {
            let why = "Notes must not contain NUL characters";
            return Err(refused(StatusCode::UNPROCESSABLE_ENTITY, why));
        }
        Ok(())
    }

    fn meta(&self) -> UploadMeta<'_> {
        // The notes without the spaces round them, if any are left.
        let notes = self.notes.as_deref().map(strip);
        UploadMeta {
            platform: self.platform,
            version: &self.version,
            notes: notes.filter(|notes| !notes.is_empty()),
            signature: self.signature.as_deref(),
        }
    }
}

async fn publish(
    app: App,
    (mut incoming, told): (Incoming, Told),
    who: String,
) -> Result<Stored, ApiError> {
    let stored = store_upload(&app, incoming.rewound().await?, told.meta()).await?;
    if let Stored::New(release) = &stored {
        let (platform, version) = (&release.platform, &release.version);
        tracing::info!("admin={who} published app release {platform} {version}");
    }
    Ok(stored)
}

async fn take_down(app: App, id: i64, who: String) -> Result<bool, ApiError> {
    let is_gone = delete(&app, id).await?;
    if is_gone {
        tracing::info!("admin={who} deleted app release {id}");
    }
    Ok(is_gone)
}

/// Publishes the file it brings: 201 for a new release, 200 for the same one again.
async fn upload(mut visit: Visit, who: String) -> Shown {
    let mut incoming = Incoming::create(&visit.app).await?;
    let taken = incoming.take(&mut visit.call).await?;
    let mut form = taken.fields;
    let told = Told::read(&mut form);
    if taken.file_size.is_none() {
        form.required("file", &NoFile);
    }
    form.finish()?;
    told.check()?;
    // Whoever hangs up leaves no file without its row.
    let publishing = publish(visit.app.clone(), (incoming, told), who);
    let stored = visit.app.to_the_end(publishing).await?;
    let (status, release) = match stored {
        Stored::New(release) => (StatusCode::CREATED, release),
        Stored::Already(release) => (StatusCode::OK, release),
    };
    Ok(json(status, &release)?)
}

async fn remove(mut visit: Visit, who: String) -> Shown {
    let id = number(&mut visit, "release_id")?;
    // Whoever hangs up leaves no file whose row is gone.
    let taking_down = take_down(visit.app.clone(), id, who);
    if !visit.app.to_the_end(taking_down).await? {
        return Err(not_there("No such release"));
    }
    Ok(visit.go_to("/app-releases"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_three_numbers() {
        for good in ["1.2.3", "0.10.000000", "999999.0.0"] {
            assert!(is_version(good), "{good}");
        }
        for bad in ["v1", "1.2", "1.2.3.4", "1..3", "1234567.0.0", "1.2.3\n", ""] {
            assert!(!is_version(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_size_has_one_decimal() {
        assert_eq!(megabytes(0), "0.0 MB");
        assert_eq!(megabytes(1024 * 1024 * 3 / 2), "1.5 MB");
        assert_eq!(megabytes(209_715_200), "200.0 MB");
    }
}
