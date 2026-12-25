/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:53:50.009831
+ Revised: 	2026/12/25 17:53:50.009831
*/

//! The panel's sessions, as both servers sign and read them.

use chrono::{DateTime, TimeDelta, Utc};
use renar_model_auth::{
    PanelSession, PanelStage, access_token, issue_panel_session, panel_fingerprint, read_access,
    read_panel_session,
};
use serde::Deserialize;

use crate::vectors;

const SESSIONS: &str = include_str!("../../../../../contract/vectors/panel_sessions.json");

#[derive(Deserialize)]
struct Recorded {
    key: String,
    now: i64,
    account: Account,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Account {
    role: String,
    version: i32,
    password_hash: String,
}

#[derive(Deserialize)]
struct Case {
    stage: String,
    device: Option<i32>,
    parts: Vec<String>,
}

impl Recorded {
    fn now(&self) -> DateTime<Utc> {
        DateTime::from_timestamp(self.now, 0).expect("a moment")
    }

    fn session(&self, case: &Case) -> PanelSession {
        let account = &self.account;
        let stage = match case.stage.as_str() {
            "full" => PanelStage::Full,
            "code" => PanelStage::Code,
            _ => PanelStage::Enrol,
        };
        let depends_on = (account.version, account.password_hash.as_str());
        PanelSession {
            user_id: 42,
            stage,
            device_id: case.device,
            fingerprint: panel_fingerprint(&account.role, depends_on, &self.key),
        }
    }
}

#[test]
fn both_servers_make_and_read_the_same_sessions() {
    let recorded: Recorded = vectors(SESSIONS);
    let now = recorded.now();
    for case in &recorded.cases {
        let (session, python) = (recorded.session(case), case.parts.join("."));
        assert_eq!(issue_panel_session(&session, &recorded.key, now), python);
        let read = read_panel_session(&python, &recorded.key, now);
        assert_eq!(read.expect("Python's own session"), session);
    }
}

#[test]
fn a_session_ends_by_itself_and_the_code_step_much_sooner() {
    let recorded: Recorded = vectors(SESSIONS);
    let now = recorded.now();
    let minutes = |stage| match stage {
        PanelStage::Code => 10,
        PanelStage::Full | PanelStage::Enrol => 8 * 60,
    };
    for case in &recorded.cases {
        let session = recorded.session(case);
        let token = issue_panel_session(&session, &recorded.key, now);
        let end = now + TimeDelta::minutes(minutes(session.stage));
        let read = |at| read_panel_session(&token, &recorded.key, at).is_ok();
        assert!(read(end - TimeDelta::seconds(1)) && !read(end));
        assert!(read_panel_session(&token, "another key", now).is_err());
    }
}

#[test]
fn an_apps_token_and_a_panel_session_never_pass_for_each_other() {
    let recorded: Recorded = vectors(SESSIONS);
    let (now, key) = (recorded.now(), &recorded.key);
    let app = access_token(42, key, (now, 60));
    assert!(read_panel_session(&app, key, now).is_err());
    for case in &recorded.cases {
        assert!(read_access(&case.parts.join("."), key, now).is_err());
    }
}

#[test]
fn the_fingerprint_follows_the_role_the_authenticator_the_password_and_the_key() {
    let first = panel_fingerprint("admin", (1, "a hash"), "a key");
    let others = [
        panel_fingerprint("moderator", (1, "a hash"), "a key"),
        panel_fingerprint("admin", (2, "a hash"), "a key"),
        panel_fingerprint("admin", (1, "another"), "a key"),
        panel_fingerprint("admin", (1, "a hash"), "another"),
    ];
    assert!(others.iter().all(|other| *other != first));
}
