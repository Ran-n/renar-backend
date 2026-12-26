/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:42:28.732772
+ Revised: 	2026/12/26 03:14:41.516574
*/

//! The page of server updates: what it offers, and that its button only leaves a request.

use std::path::PathBuf;

use renar_fake_service::{Canned, FakeService};
use renar_outside_forges::program_name;
use renar_platform_updates::{Outcome, Status, Updates};
use renar_server::version;
use serde_json::{Value, json};

use super::browser::{Browser, ROLES, text};
use crate::running::Running;

const PAGE: &str = "/admin/update";
const STATUS: &str = "/admin/update/status";
const NEWER: &str = "999.1.0";

/// A release with these of its program's files.
fn release(version: &str, ends: &[&str]) -> Value {
    let name = program_name(version);
    let file = |end: &&str| {
        let name = format!("{name}{end}");
        json!({"browser_download_url": format!("https://forge.example.org/{name}"), "name": name})
    };
    json!({
        "tag_name": format!("v{version}"), "html_url": "https://forge.example.org/releases/1",
        "body": "What <changed>", "assets": ends.iter().map(file).collect::<Vec<_>>(),
    })
}

/// A server beside a forge, and the folder of its updater, gone with it.
struct Site {
    server: Running,
    updates: Updates,
    folder: PathBuf,
    _forge: FakeService,
}

impl Site {
    /// `folder` is the updater's, unless the server has none.
    async fn new((test, has_updater): (&str, Updater), release: Value) -> Self {
        let forge = FakeService::start(move |_| Canned::json(200, &release)).await;
        let forge = forge.expect("a port");
        let folder = format!("renar-panel-update-{}-{test}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        if has_updater == Updater::Installed {
            std::fs::create_dir_all(folder.join("asked")).expect("a folder");
        }
        let feeds = json!([format!("{}/latest", forge.address())]).to_string();
        let set = [
            ("ABUSE_GUARD_ENABLED", "false"),
            ("UPDATE_FEEDS", feeds.as_str()),
            ("UPDATE_DIR", folder.to_str().expect("a plain path")),
        ];
        Self {
            server: Running::new(ROLES, &set).await,
            updates: Updates::new(folder.clone()),
            folder,
            _forge: forge,
        }
    }

    /// Whether the updater was asked for.
    fn is_asked(&self) -> bool {
        self.folder.join("asked/now").exists()
    }

    fn report(&self, status: &Status) {
        let written = status.write(&self.updates.status_file());
        written.expect("the status is written");
    }

    async fn done(self) {
        self.server.stop().await.remove().await;
        drop(std::fs::remove_dir_all(self.folder));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Updater {
    Installed,
    Missing,
}

async fn status(browser: &Browser<'_>) -> Value {
    let answer = browser.get(STATUS).await;
    serde_json::from_slice(&answer.body).expect("JSON")
}

#[tokio::test]
async fn a_newer_release_is_offered_and_the_button_only_asks() {
    let newer = release(NEWER, &["", ".b3", ".minisig"]);
    let site = Site::new(("offered", Updater::Installed), newer).await;
    let browser = Browser::admin(&site.server).await;
    let page = text(&browser.get(PAGE).await);
    for part in [
        "New release",
        "Update to 999.1.0",
        "https://forge.example.org/releases/1",
        version(),
        "What &lt;changed&gt;",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    assert!(!page.contains("disabled>"), "{page}");
    let nothing = json!({"running": false, "result": null});
    assert_eq!(status(&browser).await, nothing);
    assert!(!site.is_asked());
    let answer = browser.post(PAGE, "").await;
    assert_eq!(answer.status, 202, "{}", text(&answer));
    let told = json!({"log_path": "journalctl -u renar-update"});
    assert_eq!(text(&answer), told.to_string());
    assert!(site.is_asked());
    let running = json!({"running": true, "result": null});
    assert_eq!(status(&browser).await, running);
    let again = browser.post(PAGE, "").await;
    assert_eq!(again.status, 409);
    assert!(text(&again).contains("An update is already in progress."));
    let page = text(&browser.get(PAGE).await);
    assert!(page.contains("Updating") && page.contains("updating on"));
    site.done().await;
}

#[tokio::test]
async fn what_cant_be_installed_isnt_offered() {
    let all = &["", ".b3", ".minisig"][..];
    let cases = [
        ("unsigned", release(NEWER, &["", ".b3"]), "minisig"),
        ("empty", release(NEWER, &[]), "has no renar-server-999.1.0"),
        ("current", release(version(), all), "Up to date"),
        ("older", release("0.0.1", all), "Up to date"),
        ("away", json!([]), "Retry"),
    ];
    for (name, newest, expected) in cases {
        let site = Site::new((name, Updater::Installed), newest).await;
        let browser = Browser::admin(&site.server).await;
        let page = text(&browser.get(PAGE).await);
        assert!(page.contains(expected), "{name}: {page}");
        assert!(page.contains("disabled>Update"), "{name}: {page}");
        let answer = browser.post(PAGE, "").await;
        assert_eq!(answer.status, 409, "{name}: {}", text(&answer));
        assert!(!site.is_asked(), "{name}");
        site.done().await;
    }
}

#[tokio::test]
async fn a_server_without_an_updater_says_so() {
    let newer = release(NEWER, &["", ".b3", ".minisig"]);
    let site = Site::new(("missing", Updater::Missing), newer).await;
    let browser = Browser::admin(&site.server).await;
    let page = text(&browser.get(PAGE).await);
    assert!(page.contains("has no updater installed"), "{page}");
    assert_eq!(browser.post(PAGE, "").await.status, 409);
    assert!(!site.folder.exists());
    site.done().await;
}

#[tokio::test]
async fn how_the_last_one_ended_is_told() {
    let newer = release(NEWER, &["", ".b3", ".minisig"]);
    let site = Site::new(("told", Updater::Installed), newer).await;
    let browser = Browser::admin(&site.server).await;
    let mut last = Status {
        outcome: Outcome::RolledBack,
        failed_step: Some("verify".to_owned()),
        to_version: NEWER.to_owned(),
        kept: Some("renar.dump.after".to_owned()),
        finished_at: Some("2026-12-01T10:00:00Z".parse().expect("a moment")),
        ..Status::begun("1.0.0")
    };
    site.report(&last);
    let ended = json!({"running": false, "result": "rolled_back"});
    assert_eq!(status(&browser).await, ended);
    let banner = "Update failed at <b>verify</b>; rolled back to 1.0.0.";
    let kept = "What 999.1.0 left in the database is kept in backups/renar.dump.after for 14 days, \
        until 2026-12-15.";
    for _ in 0..2 {
        let page = text(&browser.get(PAGE).await);
        assert!(page.contains(&format!("{banner} {kept}")), "{page}");
    }
    last.kept = None;
    last.started_at += chrono::Duration::hours(1);
    site.report(&last);
    assert!(text(&browser.get(PAGE).await).contains(banner));
    assert!(!text(&browser.get(PAGE).await).contains(banner), "once");
    last.outcome = Outcome::Failed;
    site.report(&last);
    for _ in 0..2 {
        let page = text(&browser.get(PAGE).await);
        assert!(
            page.contains("the rollback failed too"),
            "until it is seen to"
        );
    }
    std::fs::write(site.updates.status_file(), "{").expect("written");
    let corrupt = json!({"running": false, "result": "corrupt"});
    assert_eq!(status(&browser).await, corrupt);
    assert!(text(&browser.get(PAGE).await).contains("result file is unreadable"));
    site.done().await;
}

#[tokio::test]
async fn one_that_was_cut_off_is_finished_whatever_the_forge_says() {
    let site = Site::new(("rest", Updater::Installed), json!([])).await;
    let browser = Browser::admin(&site.server).await;
    let mut last = Status::begun("1.0.0");
    last.started_at -= chrono::Duration::hours(1);
    site.report(&last);
    let file = std::fs::File::options()
        .write(true)
        .open(site.updates.status_file());
    let long_ago = last.started_at.into();
    let aged = file.expect("the status").set_modified(long_ago);
    aged.expect("its time changes");
    let page = text(&browser.get(PAGE).await);
    assert!(page.contains("The last update stopped without finishing."));
    assert!(page.contains("Finish the last update"), "{page}");
    assert_eq!(browser.post(PAGE, "").await.status, 202);
    assert!(site.is_asked());
    assert_eq!(status(&browser).await["running"], true);
    site.done().await;
}
