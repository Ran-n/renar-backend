/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:59.370089
+ Revised: 	2026/12/25 18:17:05.873741
*/

//! The admin panel and moderation: pages for people, made on the server, under a path that the
//! settings may move.
//!
//! Every page and action passes one check of who asks and what their role may do ([`route`]).
//! Whatever a person wrote is escaped, because the templates escape by default ([`html`]).

mod code_step;
mod confirm;
mod dashboard;
mod enrol;
mod html;
mod next;
mod one_use;
mod pages;
mod phone_keys;
mod phone_sign_in;
mod phones;
mod qr;
mod roles;
mod route;
mod security;
mod session;
mod sign_in;
mod stop;

use renar_api_shared::Route;

/// The routes of this area, in the order the Python server has them. Their templates say
/// `/admin`; the server moves them to where the settings say.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = Vec::new();
    routes.extend(dashboard::routes());
    routes.extend(sign_in::routes());
    routes.extend(code_step::routes());
    routes.extend(enrol::routes());
    routes.extend(security::routes());
    routes.extend(phones::routes());
    routes.extend(phone_sign_in::routes());
    routes
}
