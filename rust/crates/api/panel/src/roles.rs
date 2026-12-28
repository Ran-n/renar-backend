/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:58.111752
+ Revised: 	2026/12/28 15:48:43.314097
*/

//! What each role may open.
//!
//! An admin opens everything. A moderator opens only what is listed here, and does nothing to an
//! account that has a role itself, nor to its comments, reviews and decisions. A route that isn't
//! listed is for admins, so a new page is never open to moderators by accident.

use axum::http::Method;
use renar_api_shared::{Call, Whole};
use renar_platform_database::panel::{Belonging, PanelRole};
use renar_platform_database::{Result, Work};

/// Pages a moderator reads, without the panel's root.
const PAGES: [&str; 12] = [
    "",
    "/",
    "/security",
    "/devices",
    "/comments",
    "/reported-reviews",
    "/reported-users",
    "/decisions",
    "/users",
    "/users/{user_id}",
    "/users/{user_id}/endpoints",
    "/users/{user_id}/library",
];

/// What a moderator does.
const ACTIONS: [&str; 20] = [
    "/security/recovery-codes",
    "/devices/pair-code",
    "/devices/{device_id}/remove",
    "/devices/{device_id}/acknowledge",
    "/comments/{comment_id}/delete",
    "/comments/{comment_id}/dismiss-reports",
    "/reported-reviews/{review_id}/delete",
    "/reported-reviews/{review_id}/dismiss",
    "/reported-users/{user_id}/dismiss",
    "/decisions/{decision_id}/resend",
    "/users/{user_id}/ban",
    "/users/{user_id}/unban",
    "/users/{user_id}/whitelist-review",
    "/users/{user_id}/unwhitelist-review",
    "/users/{user_id}/reset-login-limit",
    "/users/{user_id}/reset-onboarding",
    "/users/{user_id}/cancel-deletion",
    "/users/{user_id}/verify",
    "/users/{user_id}/unverify",
    "/users/{user_id}/verify/deny",
];

/// Whether the role may send this method to this route.
pub fn may_open(role: PanelRole, method: &Method, route: &str) -> bool {
    let open = match *method {
        Method::GET => PAGES.as_slice(),
        Method::POST => ACTIONS.as_slice(),
        _ => &[],
    };
    role == PanelRole::Admin || open.contains(&route)
}

/// What somebody may do to an account. The rest isn't shown to them.
pub struct Allowed {
    role: PanelRole,
    /// A moderator does nothing to an account with a role.
    is_locked: bool,
}

impl Allowed {
    /// What this role may do to an account that has this one itself, or none.
    pub fn of<T>(role: PanelRole, theirs: Option<&T>) -> Self {
        Self {
            role,
            is_locked: theirs.is_some() && role != PanelRole::Admin,
        }
    }

    /// Whether they may send the form to this place below the account's page.
    pub fn to(&self, action: &str) -> bool {
        let route = format!("/users/{{user_id}}{action}");
        !self.is_locked && may_open(self.role, &Method::POST, &route)
    }
}

/// Whose a request acts on, by the name of the path's part that says it.
const NAMED: [(&str, Belonging); 4] = [
    ("user_id", Belonging::Account),
    ("comment_id", Belonging::Comment),
    ("review_id", Belonging::Review),
    ("decision_id", Belonging::Decision),
];

/// Whether a request acts on an account with a role, or on something of its.
pub async fn acts_on_role_holder(work: &mut Work, call: &Call) -> Result<bool> {
    let mut path = call.path();
    for (name, belonging) in NAMED {
        // Read as the route itself reads it, so the one that is checked is the one acted on.
        if let Some(id) = path.optional(name, &Whole::any()) {
            return Ok(path.is_sound() && work.is_role_holders(belonging, id).await?);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_admin_opens_everything_and_a_moderator_what_is_listed() {
        let both = [PanelRole::Admin, PanelRole::Moderator];
        let open = |method: Method, route| both.map(|role| may_open(role, &method, route));
        assert_eq!(open(Method::GET, "/users/{user_id}"), [true, true]);
        assert_eq!(open(Method::POST, "/users/{user_id}/ban"), [true, true]);
        assert_eq!(open(Method::POST, "/users/{user_id}/delete"), [true, false]);
        assert_eq!(open(Method::GET, "/users/{user_id}/ban"), [true, false]);
        assert_eq!(open(Method::DELETE, "/users"), [true, false]);
        assert_eq!(open(Method::GET, "/a/new/page"), [true, false]);
    }
}
