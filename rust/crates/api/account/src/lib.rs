/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.192964
+ Revised: 	2026/12/25 21:52:51.882918
*/

//! Making an account, signing in, and the account that is signed in.
//!
//! A session is a token the client keeps: it is checked by asking for the account, and signing
//! out is forgetting it. The server has no route for either, and none to renew a token.
//!
//! The panel signs in with the same passwords and codes, through what this crate shares.

mod address;
mod code_step;
mod codes;
mod confirming;
mod credentials;
mod deletion;
mod enrolment;
mod human;
mod login;
mod me;
mod pages;
mod password;
mod profile;
mod setup;
mod sign_up;

pub use codes::{Checked, Kinds, reserve_guess, try_code};
pub use confirming::forget_codes;
pub use credentials::{Seen, hashed, new_password, password_opens, slow_down};
pub use enrolment::{
    Enrolled, begin_enrolment, finish_enrolment, pending_secret, replace_recovery_codes,
};

use axum::http::Method;
use renar_api_shared::{App, PICTURES, Route};

pub use me::account_as_stored;
pub use profile::restored_preferences;
pub use sign_up::{name_is_held, new_username};

/// The routes of this area, in the order of the Python server's `routers/auth.py` and
/// `routers/auth_authenticator.py`.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = sign_up_routes();
    routes.extend(confirmation_routes());
    routes.extend(account_routes());
    routes.extend(authenticator_routes());
    routes
}

fn sign_up_routes() -> Vec<Route> {
    let widget = "/auth/turnstile-widget/{session_id}";
    let callback = "/auth/turnstile-callback/{session_id}";
    let answer = "/auth/turnstile-token/{session_id}";
    vec![
        Route::new(Method::GET, "/auth/username-available", sign_up::available),
        Route::new(Method::GET, "/auth/registration-status", sign_up::status),
        Route::new(Method::POST, "/auth/turnstile-session", human::begin),
        Route::new(Method::GET, widget, human::show),
        Route::new(Method::POST, callback, human::report),
        Route::new(Method::GET, answer, human::collect),
        Route::new(Method::POST, "/auth/register", sign_up::register),
        Route::new(Method::POST, "/auth/login", login::login),
    ]
}

fn confirmation_routes() -> Vec<Route> {
    let mend = "/auth/change-unconfirmed-email";
    let mend_session = "/auth/change-unconfirmed-email-session";
    let resend = "/auth/resend-confirmation";
    let resend_session = "/auth/resend-confirmation-session";
    let session = "/auth/confirm-email-session";
    vec![
        Route::new(Method::POST, "/auth/confirm-email", confirming::confirm),
        Route::new(Method::POST, session, confirming::confirm_session),
        Route::new(Method::POST, mend, address::change),
        Route::new(Method::POST, mend_session, address::change_session),
        Route::new(Method::POST, resend, confirming::resend),
        Route::new(Method::POST, resend_session, confirming::resend_session),
    ]
}

fn account_routes() -> Vec<Route> {
    vec![
        Route::new(Method::GET, "/auth/me", me::me),
        Route::new(Method::PATCH, "/auth/profile", profile::update)
            .long_bodies(PICTURES, App::has_token),
        Route::new(Method::POST, "/auth/change_password", password::change),
        Route::new(Method::DELETE, "/auth/me", deletion::ask),
        Route::new(Method::POST, "/auth/me/cancel-deletion", deletion::cancel),
        Route::new(Method::GET, "/auth/account-deletion", deletion::show),
        Route::new(Method::POST, "/auth/account-deletion", deletion::submit),
    ]
}

fn authenticator_routes() -> Vec<Route> {
    let codes = "/auth/authenticator/recovery-codes";
    vec![
        Route::new(Method::POST, "/auth/login/code", code_step::login_code),
        Route::new(Method::POST, "/auth/authenticator/begin", setup::begin),
        Route::new(Method::POST, "/auth/authenticator/confirm", setup::confirm),
        Route::new(Method::GET, "/auth/authenticator", setup::status),
        Route::new(Method::POST, codes, setup::new_codes),
        Route::new(Method::POST, "/auth/authenticator/disable", setup::disable),
    ]
}
