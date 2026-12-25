/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:13.666650
+ Revised: 	2026/12/25 20:06:20.236390
*/

//! Accounts: the list of them, the page of each, and what an admin changes in one.

mod badges;
mod detail;
mod edit;
mod library;
mod list;
mod make;
mod premium;

use axum::response::Response;
use renar_api_shared::Route;

use crate::route::{Visit, button, form, page};

pub use edit::{Edit, is_address};
pub use premium::{Grant, is_forever};

/// Back to the account's own page.
pub fn back_to(visit: &Visit, id: i64) -> Response {
    visit.go_to(&format!("/users/{id}"))
}

pub fn routes() -> [Route; 14] {
    [
        page("/admin/users", list::read),
        page("/admin/users/{user_id}", detail::read),
        page("/admin/users/{user_id}/endpoints", library::endpoints),
        page("/admin/users/{user_id}/library", library::read),
        form("/admin/users/{user_id}/premium", premium::grant),
        button("/admin/users/{user_id}/premium/revoke", premium::revoke),
        button("/admin/users/{user_id}/cancel-deletion", edit::keep),
        button("/admin/users/{user_id}/verify", premium::verify),
        button("/admin/users/{user_id}/unverify", premium::unverify),
        button("/admin/users/{user_id}/verify/deny", premium::deny),
        form("/admin/users/{user_id}/edit", edit::edit),
        form("/admin/users/{user_id}/password", edit::set_password),
        button(
            "/admin/users/{user_id}/reset-login-limit",
            edit::forget_failures,
        ),
        button(
            "/admin/users/{user_id}/reset-onboarding",
            edit::repeat_welcome,
        ),
    ]
}
