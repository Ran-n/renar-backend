/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:12:34.422961
+ Revised: 	2026/12/28 13:19:17.721011
*/

//! App releases: publishing and removing them (which the panel does through these functions),
//! and resuming a download.

use std::path::{Path, PathBuf};
use std::pin::pin;
use std::time::Duration;

use renar_api_shared::{ApiError, App};
use renar_api_statistics::releases::{Stored, UploadMeta, all_by_platform, delete, store_upload};
use renar_server::prepare;
use serde_json::{Value, json};
use tokio::time::timeout;

use super::read;
use crate::held::until_one_waits_for;
use crate::running::{Answer, Running, settings};

const APP: &[u8] = b"PK\x03\x04an invented package of an app";
const OTHER: &[u8] = b"PK\x03\x04another invented package";

/// A server, and the parts of one over the same database and files, as the panel would have them.
struct Site {
    server: Running,
    app: App,
    media: PathBuf,
}

impl Site {
    async fn new(name: &str) -> Self {
        Self::over(media_folder(name)).await
    }

    /// One whose files are in this folder, with what is there already.
    async fn over(media: PathBuf) -> Self {
        let shown = media.display().to_string();
        let given = [("MEDIA_DIR", shown.as_str())];
        let server = Running::new("", &given).await;
        let app = prepare(settings(&server.schema, &media, &given)).await;
        let app = app.expect("it starts");
        Self { server, app, media }
    }

    async fn upload(&self, bytes: &[u8], version: &str) -> Result<Stored, ApiError> {
        let meta = UploadMeta {
            platform: "android-arm64-v8a",
            version,
            notes: Some("An invented release."),
            signature: None,
        };
        store_upload(&self.app, bytes, meta).await
    }

    /// The names of the files stored.
    fn files(&self) -> Vec<String> {
        let folder = self.media.join("app-releases");
        let entries = std::fs::read_dir(folder).expect("a folder");
        let name = |entry: std::io::Result<std::fs::DirEntry>| {
            entry.expect("a file").file_name().display().to_string()
        };
        let mut names: Vec<_> = entries.map(name).collect();
        names.sort();
        names
    }

    async fn download(&self, id: u32, headers: &str) -> Answer {
        let request = format!(
            "GET /app-releases/{id}/download HTTP/1.1\r\nHost: renar.test\r\n\
             Connection: close\r\n{headers}\r\n"
        );
        self.server.send(request.as_bytes()).await
    }

    async fn stop(self) {
        self.app.database.close().await;
        self.server.stop().await.remove().await;
        remove(&self.media);
    }
}

fn media_folder(name: &str) -> PathBuf {
    let id = std::process::id();
    std::env::temp_dir().join(format!("renar-releases-{id}-{name}"))
}

fn remove(folder: &Path) {
    std::fs::remove_dir_all(folder).expect("the folder goes");
}

fn came_to(stored: &Result<Stored, ApiError>) -> String {
    match stored {
        Ok(Stored::New(_)) => "new".to_owned(),
        Ok(Stored::Already(_)) => "already".to_owned(),
        Err(ApiError::Refused(status, reason)) => format!("{} {reason}", status.as_u16()),
        Err(ApiError::Explained(status, reason)) => format!("{} {reason}", status.as_u16()),
        Err(error) => format!("{error:?}"),
    }
}

fn header<'a>(answer: &'a Answer, name: &str) -> &'a str {
    let found = answer.headers.iter().find(|(known, _)| known == name);
    found.map_or("", |(_, value)| value.as_str())
}

/// A release has the fields of the recorded answer, in the order of the Python schema, and its
/// way of writing a moment.
fn assert_as_recorded(release: &Value) {
    let fields: Vec<_> = release.as_object().expect("a release").keys().collect();
    let expected = [
        "id",
        "platform",
        "version",
        "size_bytes",
        "sha256",
        "blake3",
        "notes",
        "signature",
        "uploaded_at",
        "download_url",
    ];
    assert_eq!(fields, expected);
    let moment = release["uploaded_at"].as_str().expect("a moment");
    assert_eq!(
        moment.len(),
        "2026-01-01T00:00:00.000000Z".len(),
        "{moment}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_is_resumed_where_it_broke_off() {
    let site = Site::new("resume").await;
    assert_eq!(came_to(&site.upload(APP, "1.2.3").await), "new");
    let whole = site.download(1, "").await;
    assert_eq!((whole.status, whole.body.as_slice()), (200, APP));
    assert_eq!(header(&whole, "accept-ranges"), "bytes");
    let name = "attachment; filename=\"renar-1.2.3-arm64-v8a.apk\"";
    assert_eq!(header(&whole, "content-disposition"), name);
    let rest = site.download(1, "Range: bytes=10-\r\n").await;
    assert_eq!((rest.status, rest.body.as_slice()), (206, &APP[10..]));
    let said = format!("bytes 10-{}/{}", APP.len() - 1, APP.len());
    assert_eq!(header(&rest, "content-range"), said);
    let tag = header(&whole, "etag");
    let same = site
        .download(1, &format!("Range: bytes=0-3\r\nIf-Range: {tag}\r\n"))
        .await;
    assert_eq!((same.status, same.body.as_slice()), (206, &APP[..4]));
    let changed = site
        .download(1, "Range: bytes=10-\r\nIf-Range: \"old\"\r\n")
        .await;
    assert_eq!((changed.status, changed.body.as_slice()), (200, APP));
    let beyond = site.download(1, "Range: bytes=999-\r\n").await;
    let said = format!("bytes */{}", APP.len());
    assert_eq!(
        (beyond.status, header(&beyond, "content-range")),
        (416, said.as_str())
    );
    let unreadable = site.download(1, "Range: pages=1\r\n").await;
    assert_eq!(unreadable.status, 400);
    assert_eq!(unreadable.body, b"Only support bytes range");
    site.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_version_keeps_its_file_and_a_file_its_version() {
    let site = Site::new("kept").await;
    assert_eq!(came_to(&site.upload(APP, "1.0.0").await), "new");
    let signed = UploadMeta {
        platform: "android-arm64-v8a",
        version: "1.0.0",
        notes: None,
        signature: Some("invented-signature"),
    };
    let again = store_upload(&site.app, APP, signed).await;
    let Ok(Stored::Already(release)) = again else {
        panic!("the same release: {again:?}");
    };
    let release = serde_json::to_value(release).expect("JSON");
    assert_eq!(release["signature"], "invented-signature");
    let changed = came_to(&site.upload(OTHER, "1.0.0").await);
    assert_eq!(
        changed,
        "409 Version already published with different content; bump the version"
    );
    let renamed = came_to(&site.upload(APP, "1.0.1").await);
    assert_eq!(
        renamed,
        "409 This file is already published as android-arm64-v8a 1.0.0"
    );
    assert_eq!(site.files().len(), 1, "no part of a refused upload stays");
    site.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_uploads_at_once_publish_one_release() {
    let site = Site::new("race").await;
    for round in 0..5 {
        let version = format!("2.0.{round}");
        let bytes = [APP, version.as_bytes()].concat();
        let (one, other) =
            tokio::join!(site.upload(&bytes, &version), site.upload(&bytes, &version));
        let mut outcomes = [came_to(&one), came_to(&other)];
        outcomes.sort();
        assert_eq!(outcomes, ["already", "new"]);
    }
    let (one, other) = tokio::join!(site.upload(APP, "3.0.0"), site.upload(OTHER, "3.0.0"));
    let outcomes = [came_to(&one), came_to(&other)];
    assert_eq!(
        outcomes.iter().filter(|outcome| *outcome == "new").count(),
        1,
        "{outcomes:?}"
    );
    assert!(
        outcomes.iter().any(|outcome| outcome.starts_with("409 ")),
        "{outcomes:?}"
    );
    assert_eq!(
        site.files().len(),
        6,
        "one file a release: {:?}",
        site.files()
    );
    site.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_highest_version_is_the_latest_until_it_is_deleted() {
    let site = Site::new("latest").await;
    for version in ["0.9.9", "0.10.0"] {
        let bytes = [APP, version.as_bytes()].concat();
        assert_eq!(came_to(&site.upload(&bytes, version).await), "new");
    }
    let latest = "GET /app-releases/latest?platform=android-arm64-v8a";
    let answer = site.server.ask(latest, "", "").await;
    let newest = read(&answer);
    assert_eq!(newest["version"], "0.10.0");
    assert_as_recorded(&newest);
    let listed = all_by_platform(&site.app).await.expect("a list");
    let listed: Value = serde_json::to_value(listed).expect("JSON");
    let versions = [&listed[0][1][0]["version"], &listed[0][1][1]["version"]];
    assert_eq!(versions, [&json!("0.10.0"), &json!("0.9.9")]);
    assert!(delete(&site.app, 2).await.expect("deleted"));
    assert!(!delete(&site.app, 2).await.expect("gone already"));
    let answer = site.server.ask(latest, "", "").await;
    assert_eq!(read(&answer)["version"], "0.9.9");
    assert_eq!(site.files().len(), 1);
    std::fs::remove_file(site.media.join("app-releases").join(&site.files()[0])).expect("gone");
    let missing = site.download(1, "").await;
    let reason = json!({"detail": "Release file is missing on the server"});
    assert_eq!((missing.status, read(&missing)), (500, reason));
    let beyond = site
        .server
        .ask("GET /app-releases/9999999999/download", "", "")
        .await;
    assert_eq!(beyond.status, 422);
    site.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_release_without_a_usable_file_is_still_deleted() {
    let site = Site::new("unusable").await;
    assert_eq!(came_to(&site.upload(APP, "1.0.0").await), "new");
    let latest = "GET /app-releases/latest?platform=android-arm64-v8a";
    std::fs::remove_file(site.media.join("app-releases").join(&site.files()[0])).expect("gone");
    assert!(delete(&site.app, 1).await.expect("deleted"));
    let bytes = [APP, b"stuck"].concat();
    assert_eq!(came_to(&site.upload(&bytes, "1.1.0").await), "new");
    let file = site.media.join("app-releases").join(&site.files()[0]);
    std::fs::remove_file(&file).expect("gone");
    std::fs::create_dir(&file).expect("in its place");
    let latest = read(&site.server.ask(latest, "", "").await);
    let id = latest["id"].as_i64().expect("an id");
    assert!(delete(&site.app, id).await.expect("deleted"));
    assert!(!delete(&site.app, id).await.expect("gone already"));
    site.stop().await;
}

/// The bytes of a release are published again while it is deleted: the file is the new one's then.
#[tokio::test(flavor = "multi_thread")]
async fn a_release_published_while_its_like_is_deleted_keeps_its_file() {
    let site = Site::new("again").await;
    assert_eq!(came_to(&site.upload(APP, "1.0.0").await), "new");
    let row = "BEGIN; SELECT FROM app_releases WHERE id = 1 FOR UPDATE";
    let mut held = site.server.schema.stay(row).await;
    let publishing = async {
        until_one_waits_for(&site.server.schema, "'app_releases'::regclass").await;
        let mut upload = pin!(site.upload(APP, "1.0.0"));
        let early = timeout(Duration::from_millis(500), &mut upload).await;
        assert!(early.is_err(), "it waits for the deletion: {early:?}");
        assert!(held.tries("COMMIT").await, "the row is let go");
        upload.await
    };
    let (deleted, published) = tokio::join!(delete(&site.app, 1), publishing);
    assert!(deleted.expect("deleted"));
    assert_eq!(came_to(&published), "new");
    assert_eq!(site.files().len(), 1);
    let latest = "GET /app-releases/latest?platform=android-arm64-v8a";
    assert_eq!(site.server.ask(latest, "", "").await.status, 200);
    site.stop().await;
}

/// Has every insert of a release fail, and the table look empty until one did. What `then` says is
/// how it is read after that; `stored` is how many releases are there all the same: one when only
/// the answer to the commit was lost. A sequence remembers it, because it isn't rolled back.
fn failing_insert(stored: usize, then: &str) -> String {
    let hash = blake3::hash(APP).to_hex();
    format!(
        "ALTER TABLE app_releases RENAME TO stored;
        INSERT INTO stored (platform, version, blake3, sha256, size_bytes, uploaded_at)
            SELECT 'android-arm64-v8a', '1.0.0', '{hash}', 'x', 1, now() LIMIT {stored};
        CREATE SEQUENCE tried;
        CREATE FUNCTION is_read() RETURNS boolean LANGUAGE plpgsql AS $$
        BEGIN
            IF NOT (SELECT is_called FROM tried) THEN
                RETURN false;
            END IF;
            {then};
        END;
        $$;
        CREATE VIEW app_releases AS SELECT * FROM stored WHERE is_read();
        CREATE FUNCTION fail() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            PERFORM nextval('tried');
            RAISE EXCEPTION 'the connection is lost';
        END;
        $$;
        CREATE TRIGGER fail INSTEAD OF INSERT ON app_releases
            FOR EACH ROW EXECUTE FUNCTION fail();"
    )
}

/// The file goes only when the database says that no release has it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_insert_takes_the_file_only_from_nobody() {
    for (name, stored, then, is_new, files) in [
        ("stored", 1, "RETURN true", true, 1),
        ("unknown", 1, "RAISE EXCEPTION 'no answer'", false, 1),
        ("nobody", 0, "RETURN true", false, 0),
    ] {
        let site = Site::new(name).await;
        site.server.schema.run(&failing_insert(stored, then)).await;
        let stored = site.upload(APP, "1.0.0").await;
        let is_as_said = match &stored {
            Ok(Stored::New(_)) => is_new,
            Err(ApiError::Database(_)) => !is_new,
            _ => false,
        };
        assert!(is_as_said, "{name}: {stored:?}");
        assert_eq!(site.files().len(), files, "{name}");
        site.stop().await;
    }
}

/// What a killed server left is gone before the next one answers, and nothing else is.
#[tokio::test(flavor = "multi_thread")]
async fn the_parts_a_killed_server_left_go_when_the_next_one_starts() {
    let media = media_folder("parts");
    let folder = media.join("app-releases");
    std::fs::create_dir_all(folder.join(".upload-7-1.part")).expect("a folder");
    let kept = [".upload-x-0.part", ".other-4711-0.part", "0f3a.apk"];
    for name in [".incoming-4711-0.part", ".upload-4711-12.part"]
        .iter()
        .chain(&kept)
    {
        std::fs::write(folder.join(name), b"PK").expect("a file");
    }
    let site = Site::over(media).await;
    assert_eq!(site.server.ask("GET /", "", "").await.status, 200);
    let mut expected = [kept.as_slice(), &[".upload-7-1.part"]].concat();
    expected.sort_unstable();
    assert_eq!(site.files(), expected);
    site.stop().await;
}

/// The file is lost or cut short, by a disk or by hand: publishing the same bytes again brings it back.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_upload_again_puts_a_lost_file_back() {
    let site = Site::new("lost").await;
    assert_eq!(came_to(&site.upload(APP, "1.0.0").await), "new");
    let file = site.media.join("app-releases").join(&site.files()[0]);
    for left in [None, Some(&APP[..9])] {
        std::fs::remove_file(&file).expect("gone");
        if let Some(left) = left {
            std::fs::write(&file, left).expect("a part of it");
        }
        assert_eq!(came_to(&site.upload(APP, "1.0.0").await), "already");
        let given = site.download(1, "").await;
        assert_eq!((given.status, given.body.as_slice()), (200, APP));
    }
    assert_eq!(site.files().len(), 1);
    site.stop().await;
}
