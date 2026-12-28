/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:29:27.277140
+ Revised: 	2026/12/28 15:01:08.182809
*/

//! What the panel makes of the folder.

use std::fs::File;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use renar_platform_updates::{
    KEPT_DAYS, Last, Outcome, Phase, Status, Updates, create_private, make_folder,
};

/// A folder of the test's own, gone at its end.
struct Place(Updates, PathBuf);

impl Place {
    fn new(test: &str) -> Self {
        let name = format!("renar-updates-{}-{test}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(folder.join("asked")).expect("a folder");
        Self(Updates::new(folder.clone()), folder)
    }

    fn phase(&self) -> Phase {
        self.0.phase(&self.0.last())
    }

    /// Makes a file look as if it was written so long ago.
    fn age(&self, file: &str, seconds: u64) {
        let file = File::options().write(true).open(self.1.join(file));
        let then = SystemTime::now() - Duration::from_secs(seconds);
        let aged = file.expect("the file").set_modified(then);
        aged.expect("its time changes");
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.1));
    }
}

#[test]
fn a_server_without_an_updater_is_told_by_its_folder() {
    let place = Place::new("installed");
    assert!(place.0.are_installed());
    assert!(!Updates::new(place.1.join("nowhere")).are_installed());
    assert_eq!((place.0.last(), place.phase()), (Last::Never, Phase::Idle));
}

#[test]
fn a_request_counts_until_the_updater_answers_it() {
    let place = Place::new("asked");
    place.0.ask().expect("asked");
    assert_eq!(place.phase(), Phase::Running);
    place.age("asked/now", 90);
    assert_eq!(place.phase(), Phase::Unheard);
    let mut status = Status::begun("1.0.0");
    status.write(&place.0.status_file()).expect("written");
    assert_eq!(place.phase(), Phase::Running);
    place.age("status.json", 90);
    assert_eq!(place.phase(), Phase::Stopped);
    Status::beat(&place.0.status_file()).expect("alive");
    assert_eq!(place.phase(), Phase::Running);
    status.outcome = Outcome::Ok;
    status.write(&place.0.status_file()).expect("written");
    assert_eq!(place.phase(), Phase::Idle);
    place.0.ask().expect("asked again");
    assert_eq!(place.phase(), Phase::Running);
}

/// The updater keeps the start of the update that was cut off, which is older than the request.
#[test]
fn the_rest_of_an_update_can_be_asked_for() {
    let place = Place::new("rest");
    let mut status = Status::begun("1.0.0");
    status.started_at -= Duration::from_mins(30);
    status.write(&place.0.status_file()).expect("written");
    place.age("status.json", 1200);
    assert_eq!(place.phase(), Phase::Stopped);
    place.0.ask().expect("asked");
    assert_eq!(place.phase(), Phase::Running);
    place.age("asked/now", 90);
    assert_eq!(place.phase(), Phase::Stopped);
    place.age("asked/now", 5);
    status.finished_at = Some(chrono::Utc::now());
    status.outcome = Outcome::Ok;
    status.write(&place.0.status_file()).expect("written");
    assert_eq!(place.phase(), Phase::Idle);
}

#[test]
fn dumps_are_kept_as_long_as_is_said() {
    let units = "../../../../scripts/deploy/server/renar-update.conf";
    let conf = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(units);
    let conf = std::fs::read_to_string(conf).expect("the file for systemd");
    let backups = conf.lines().find(|line| line.contains("/backups "));
    let age = format!(" {KEPT_DAYS}d");
    assert!(backups.is_some_and(|line| line.ends_with(&age)), "{conf}");
}

#[test]
fn an_outcome_is_seen_once() {
    let place = Place::new("seen");
    let status = Status::begun("1.0.0");
    assert!(!place.0.was_seen(&status));
    place.0.mark_seen(&status);
    assert!(place.0.was_seen(&status));
    let mut next = status;
    next.started_at += Duration::from_secs(1);
    assert!(!place.0.was_seen(&next));
}

#[test]
fn a_status_is_read_as_it_was_written_and_a_broken_one_is_told() {
    let place = Place::new("read");
    let status = Status {
        outcome: Outcome::RolledBack,
        failed_step: Some("verify".to_owned()),
        ..Status::begun("1.0.0")
    };
    status.write(&place.0.status_file()).expect("written");
    let written = std::fs::read_to_string(place.0.status_file()).expect("the file");
    assert!(written.contains("\"status\": \"rolled_back\""), "{written}");
    assert_eq!(place.0.last(), Last::Known(status));
    std::fs::write(place.0.status_file(), "{\"status\":").expect("written");
    assert!(matches!(place.0.last(), Last::Unreadable(_)));
    assert_eq!(place.phase(), Phase::Idle);
}

#[test]
fn a_private_file_takes_the_place_of_any_other() {
    let place = Place::new("private");
    let file = place.1.join("file");
    std::fs::write(&file, "somebody's").expect("written");
    let private = create_private(&file).expect("made");
    assert_eq!(private.metadata().expect("about it").len(), 0);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = private.metadata().expect("about it").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn a_folder_is_made_with_those_above_it_unless_something_is_in_its_place() {
    let place = Place::new("made");
    let deep = place.1.join("one/two/three");
    make_folder(&deep).expect("it is made");
    make_folder(&deep).expect("it is there");
    assert!(deep.is_dir());
    let file = place.1.join("file");
    std::fs::write(&file, "x").expect("a file");
    assert!(make_folder(&file).is_err() && make_folder(&file.join("below")).is_err());
}
