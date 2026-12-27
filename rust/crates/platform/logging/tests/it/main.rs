/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.672140
+ Revised: 	2026/12/27 21:29:41.974142
*/

//! What ends up in the log files, and how it reads.

use std::fs;
use std::path::PathBuf;

use chrono::{DateTime, TimeDelta, Utc};
use renar_platform_logging::{
    ACCESS, DailyFile, Entry, KEPT_DAYS, Lines, Paint, is_quiet, redacted,
};
use tracing::Level;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;

/// A folder of the test's own, removed when it ends.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("renar-logging-{name}-{}", std::process::id());
        let folder = Self(std::env::temp_dir().join(name));
        fs::create_dir_all(&folder.0).expect("a folder");
        folder
    }

    fn file(&self, name: &str) -> DailyFile {
        DailyFile::open(&self.0.join(name)).expect("a file")
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).expect("a file")
    }

    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.0).expect("the folder");
        let name = |entry: fs::DirEntry| entry.file_name().into_string().expect("a name");
        let mut names: Vec<_> = entries
            .map(|entry| name(entry.expect("an entry")))
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("the folder goes");
    }
}

#[test]
fn what_is_private_in_a_query_is_never_logged() {
    let line = "203.0.113.7:0 - \"GET /x?token=SECRET&a=1&token=SECRET HTTP/1.1\" 200";
    let shown = "203.0.113.7:0 - \"GET /x?token=[redacted]&a=1&token=[redacted] HTTP/1.1\" 200";
    assert_eq!(redacted(line), shown);
    for (line, shown) in [
        ("/x?mytoken=1&token= H", "/x?mytoken=1&token=[redacted] H"),
        ("/x?q=ada&limit=5 H", "/x?q=[redacted]&limit=5 H"),
        ("/x?search=what?&a=1 H", "/x?search=[redacted]&a=1 H"),
        ("/x?email=a%40b.c H", "/x?email=[redacted] H"),
        ("/x?%75sernam%65=ada H", "/x?%75sernam%65=[redacted] H"),
        ("/x?username H", "/x?username H"),
        ("/x?a=%&q%=1&%7=%zz H", "/x?a=%&q%=1&%7=%zz H"),
    ] {
        assert_eq!(redacted(line), shown);
    }
}

#[test]
fn the_console_leaves_out_what_the_app_asks_on_a_timer() {
    let quiet = [
        "GET /auth/me HTTP",
        "GET /images/7 ",
        "GET /auth/turnstile-token/x ",
        "GET /import/a_1/status?x",
    ];
    let shown = [
        "GET /auth/meh ",
        "GET /images/ ",
        "GET /import/a/b/status ",
        "POST /auth/login ",
    ];
    assert!(quiet.into_iter().all(is_quiet));
    assert!(!shown.into_iter().any(is_quiet));
}

#[test]
fn a_line_stays_one_line_and_its_name_fits_its_column() {
    let entry = Entry::new(
        Level::WARN,
        "renar_api_shared::middleware::guard",
        "a\nb\x1b[2J",
    );
    let now = Utc::now();
    assert!(
        entry
            .in_file(now)
            .ends_with("[WARNING ] api_shared.middleware.guard: a\\nb\\u{1b}[2J\n")
    );
    let console = entry.on_console(now, Paint::Plain);
    assert_eq!(
        &console[8..],
        " WARN  …red.middleware.guard a\\nb\\u{1b}[2J\n"
    );
    let painted = Entry::new(Level::INFO, "access", "x").on_console(now, Paint::Colors);
    assert!(painted.contains("\x1b[32mINFO \x1b[0m") && painted.ends_with("\x1b[0m x\n"));
}

#[test]
fn a_new_day_starts_a_new_file_and_each_is_kept_for_thirty() {
    let folder = Folder::new("days");
    let mut file = folder.file("x.log");
    let today: DateTime<Utc> = Utc::now();
    file.write("today\n", today).expect("written");
    for day in 1..=40 {
        file.write(&format!("{day}\n"), today + TimeDelta::days(day))
            .expect("written");
    }
    let names = folder.names();
    assert_eq!(i64::try_from(names.len()), Ok(KEPT_DAYS + 1));
    assert_eq!(folder.read("x.log"), "40\n");
    let last = (today + TimeDelta::days(39))
        .format("x.log.%Y-%m-%d")
        .to_string();
    assert_eq!(folder.read(&last), "39\n");
}

/// A server that is quiet, or was off, keeps no line for longer.
#[test]
fn a_file_goes_by_its_date_though_nothing_is_written() {
    let folder = Folder::new("quiet");
    let now = Utc::now();
    let dated = |days| (now - TimeDelta::days(days)).format("%Y-%m-%d").to_string();
    for days in [400, 31, 30] {
        let name = format!("x.log.{}", dated(days));
        fs::write(folder.0.join(name), "old").expect("written");
    }
    fs::write(folder.0.join("x.log.notes"), "mine").expect("written");
    let mut file = folder.file("x.log");
    file.tidy(now).expect("tidied");
    let kept = |days| format!("x.log.{}", dated(days));
    assert_eq!(folder.names(), ["x.log", &kept(30), "x.log.notes"]);
    file.write("a line\n", now).expect("written");
    file.tidy(now + TimeDelta::days(1)).expect("tidied");
    assert_eq!(folder.names(), ["x.log", &kept(0), "x.log.notes"]);
    assert_eq!(folder.read("x.log"), "");
    file.tidy(now + TimeDelta::days(31)).expect("tidied");
    assert_eq!(folder.names(), ["x.log", "x.log.notes"]);
}

#[test]
fn both_files_are_tidied_at_the_start() {
    let folder = Folder::new("start");
    for name in ["all.log.2020-01-01", "errors.log.2020-01-01"] {
        fs::write(folder.0.join(name), "old").expect("written");
    }
    let files = (folder.file("all.log"), folder.file("errors.log"));
    let (_, writing) = Lines::new(LevelFilter::INFO, files, Paint::Plain).expect("a thread");
    drop(writing);
    assert_eq!(folder.names(), ["all.log", "errors.log"]);
}

#[test]
fn each_file_gets_its_own_levels_and_other_crates_only_warn() {
    let folder = Folder::new("levels");
    let files = (folder.file("all.log"), folder.file("errors.log"));
    let (lines, writing) = Lines::new(LevelFilter::INFO, files, Paint::Plain).expect("a thread");
    tracing::subscriber::with_default(tracing_subscriber::registry().with(lines), || {
        tracing::debug!(target: "renar_x", "too low");
        tracing::info!(target: "renar_x", id = 7, "done");
        tracing::warn!(target: "renar_x", "odd");
        tracing::info!(target: "sqlx", "chatter");
        tracing::warn!(target: "sqlx", "slow");
        tracing::info!(target: ACCESS, "\"GET /auth/me?token=SECRET HTTP/1.1\" 200");
    });
    drop(writing);
    let ends =
        |text: &str| -> Vec<String> { text.lines().map(|line| line[20..].to_owned()).collect() };
    let all = [
        "[INFO    ] x: done id=7",
        "[WARNING ] x: odd",
        "[WARNING ] sqlx: slow",
        "[INFO    ] access: \"GET /auth/me?token=[redacted] HTTP/1.1\" 200",
    ];
    assert_eq!(ends(&folder.read("all.log")), all);
    assert_eq!(ends(&folder.read("errors.log")), all[1..3]);
}
