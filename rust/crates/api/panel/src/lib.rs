/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:59.370089
+ Revised: 	2026/12/29 17:07:22.947137
*/

//! The admin panel and moderation: pages for people, made on the server, under a path that the
//! settings may move.
//!
//! Every page and action passes one check of who asks and what their role may do ([`route`]).
//! Whatever a person wrote is escaped, because the templates escape by default ([`html`]).

mod acting;
mod challenges;
mod charts;
mod code_step;
mod confirm;
mod dashboard;
mod enrol;
mod html;
mod invites;
mod leaks;
mod legal;
mod moderation;
mod next;
mod one_use;
mod pages;
mod phone_keys;
mod phone_sign_in;
mod phones;
mod premium;
mod qr;
mod releases;
mod role_changes;
mod roles;
mod route;
mod security;
mod session;
mod settings;
mod sign_in;
mod stop;
mod target;
mod tasks;
mod update;
mod usage;
mod users;

use renar_api_shared::Route;

pub use acting::{Acting, Actor, Switch};
pub use invites::{invite_until, invite_uses};
pub use moderation::{BREACHES, Judge, Ruling};
pub use one_use::random_token;
pub use settings::quoted;
pub use stop::Stop;
pub use users::{Edit, Grant, is_forever};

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
    routes.extend(users::routes());
    routes.extend(usage::routes());
    routes.extend(moderation::routes());
    routes.extend(settings::routes());
    routes.extend(invites::routes());
    routes.extend(leaks::routes());
    routes.extend(tasks::routes());
    routes.extend(premium::routes());
    routes.extend(releases::routes());
    routes.extend(update::routes());
    routes.extend(legal::routes());
    routes
}
