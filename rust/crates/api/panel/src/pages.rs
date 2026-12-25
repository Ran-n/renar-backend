/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:56.347919
+ Revised: 	2026/12/25 17:57:56.347919
*/

//! The pages of whoever isn't signed in all the way, or may not go on.

use askama::Template;
use axum::http::StatusCode;

use crate::html::show;
use crate::stop::Shown;

/// "Sign in".
#[derive(Template)]
#[template(path = "sign_in/password.html")]
pub struct PasswordPage<'a> {
    pub root: &'a str,
    pub next: &'a str,
    pub username: &'a str,
    pub problem: &'a str,
}

/// "Authenticator code".
#[derive(Template)]
#[template(path = "sign_in/code.html")]
pub struct CodePage<'a> {
    pub root: &'a str,
    pub next: &'a str,
    pub username: &'a str,
    pub problem: &'a str,
}

/// "Set up your authenticator".
#[derive(Template)]
#[template(path = "sign_in/enrol.html")]
pub struct EnrolPage<'a> {
    pub root: &'a str,
    pub username: &'a str,
    pub secret: &'a str,
    pub qr: &'a str,
    pub problem: &'a str,
}

#[derive(Template)]
#[template(path = "sign_in/expired.html")]
struct ExpiredPage<'a> {
    root: &'a str,
}

#[derive(Template)]
#[template(path = "sign_in/admins_only.html")]
struct AdminsOnlyPage<'a> {
    root: &'a str,
}

/// What a form gets when its session is over.
pub fn session_expired(root: &str) -> Shown {
    show(StatusCode::UNAUTHORIZED, &ExpiredPage { root })
}

/// What a moderator sees where only admins may go.
pub fn admins_only(root: &str) -> Shown {
    show(StatusCode::FORBIDDEN, &AdminsOnlyPage { root })
}
