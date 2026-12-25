/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.192964
+ Revised: 	2026/12/25 14:35:49.192964
*/

//! Signing in and the account that is signed in.
//!
//! A session is a token the client keeps: it is checked by asking for the account, and signing
//! out is forgetting it. The server has no route for either, and none to renew a token.

mod code_step;
mod credentials;
mod login;
mod me;

use axum::http::Method;
use renar_api_shared::Route;

/// The routes of this area.
#[must_use]
pub fn routes() -> Vec<Route> {
    vec![
        Route::new(Method::POST, "/auth/login", login::login),
        Route::new(Method::GET, "/auth/me", me::me),
        Route::new(Method::POST, "/auth/login/code", code_step::login_code),
    ]
}
