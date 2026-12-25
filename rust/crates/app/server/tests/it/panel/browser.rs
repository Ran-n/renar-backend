/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:05:47.161476
+ Revised: 	2026/12/25 18:54:10.404853
*/

//! A browser that keeps the panel's cookie, and the accounts it signs in to.

use std::cell::RefCell;

use chrono::Utc;
use renar_api_shared::Outside;
use renar_model_auth::current_code;

use crate::around::nobody;
use crate::running::{Answer, Running};

/// The authenticator secret of the seed's account with one, see `scripts/contract_seed.py`.
const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
/// What scripts that call the panel carry.
pub const API_TOKEN: &str = "a-made-up-token-of-a-script";
const PASSWORD: &str = "correct+horse+1";
/// The admin has an authenticator, the moderator (`seed_role`) has none yet. Sign-ins wait for no
/// guard here: what it does with an offence is tested apart.
pub const ROLES: &str = "INSERT INTO admin_accounts (user_id, role, granted_at)
    VALUES (9, 'admin', now());";

/// A server with an admin, after `first` was run on its database.
pub async fn server(first: &str) -> Running {
    beside(nobody(), first).await
}

/// The same with other services outside it.
pub async fn beside(outside: Outside, first: &str) -> Running {
    let first = format!("{ROLES} {first}");
    // Its own address isn't let off, as it is by itself, so that offences can be seen.
    let quiet = [
        ("ABUSE_GUARD_ENABLED", "false"),
        ("EXEMPT_IPS", r#"["192.0.2.1"]"#),
        ("ADMIN_API_TOKEN", API_TOKEN),
    ];
    Running::with((outside, &first), &quiet).await
}

/// The code the authenticator shows, as if none had been used yet.
pub async fn fresh_code(server: &Running) -> String {
    let forget = "UPDATE user_authenticators SET last_step = NULL";
    server.schema.run(forget).await;
    current_code(SECRET, Utc::now()).expect("a code")
}

pub fn header<'a>(answer: &'a Answer, name: &str) -> &'a str {
    let found = answer.headers.iter().find(|(given, _)| given == name);
    found.map_or("", |(_, value)| value)
}

pub fn text(answer: &Answer) -> String {
    String::from_utf8(answer.body.clone()).expect("a page")
}

/// See the module.
pub struct Browser<'a> {
    pub server: &'a Running,
    pub cookie: RefCell<String>,
}

impl<'a> Browser<'a> {
    /// One that isn't signed in.
    pub const fn new(server: &'a Running) -> Self {
        Self {
            server,
            cookie: RefCell::new(String::new()),
        }
    }

    /// One that is signed in as the admin.
    pub async fn admin(server: &'a Running) -> Self {
        let browser = Self::new(server);
        browser.sign_in("seed_code").await;
        let code = fresh_code(server).await;
        let answer = browser
            .post("/admin/login/code", &format!("code={code}"))
            .await;
        assert_eq!(
            (answer.status, header(&answer, "location")),
            (303, "/admin")
        );
        browser
    }

    /// One that is signed in as the moderator, whose authenticator is made the admin's.
    pub async fn moderator(server: &'a Running) -> Self {
        let key: Vec<u8> = (0..32).collect();
        let sealed = renar_model_auth::seal(&key, 10, SECRET).expect("a sealed secret");
        let sealed = data_encoding::HEXLOWER.encode(&sealed);
        let give = format!(
            "INSERT INTO user_authenticators (user_id, secret_enc, version)
                VALUES (10, '\\x{sealed}', 1)"
        );
        server.schema.run(&give).await;
        let browser = Self::new(server);
        browser.sign_in("seed_role").await;
        let code = fresh_code(server).await;
        let answer = browser
            .post("/admin/login/code", &format!("code={code}"))
            .await;
        assert_eq!(answer.status, 303);
        browser
    }

    /// The first step with the right password.
    pub async fn sign_in(&self, name: &str) -> Answer {
        let form = format!("username={name}&password={PASSWORD}&next=/admin");
        self.post("/admin/login", &form).await
    }

    pub async fn get(&self, path: &str) -> Answer {
        self.send(&format!("GET {path}"), "", "").await
    }

    pub async fn post(&self, path: &str, form: &str) -> Answer {
        let kind = "Content-Type: application/x-www-form-urlencoded\r\n";
        self.send(&format!("POST {path}"), kind, form).await
    }

    /// Sends a request with these further headers, and keeps the cookie it is given.
    pub async fn send(&self, call: &str, more: &str, body: &str) -> Answer {
        let (cookie, length) = (self.cookie.borrow().clone(), body.len());
        let request = format!(
            "{call} HTTP/1.1\r\nHost: renar.test:8443\r\nConnection: close\r\n{more}\
             Cookie: renar_admin={cookie}\r\nContent-Length: {length}\r\n\r\n{body}"
        );
        let answer = self.server.send(request.as_bytes()).await;
        if let Some(given) = header(&answer, "set-cookie").strip_prefix("renar_admin=") {
            let value = given.split(';').next().unwrap_or_default();
            value
                .trim_matches('"')
                .clone_into(&mut self.cookie.borrow_mut());
        }
        answer
    }
}
