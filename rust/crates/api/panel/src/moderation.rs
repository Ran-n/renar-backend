/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:09.424099
+ Revised: 	2026/12/28 06:30:06.799896
*/

//! Moderation: what a moderator decides, why, and the people who are told.

pub mod accounts;
pub mod bans;
pub mod comments;
pub mod contents;
pub mod decisions;
mod ledger;
mod letters;
pub mod reports;
mod resend;
mod sending;

use axum::http::StatusCode;
use renar_api_shared::{Fields, Route, Text};
use renar_platform_database::panel::{Action, Reason};

pub use contents::Judge;
pub use ledger::{Measure, close, record};

use crate::stop::Stop;
use crate::target::refused;

const UNPROCESSABLE: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
/// The facts are kept with the decision and mailed, so they end somewhere.
const FACTS: usize = 1000;

/// What a moderator may pick. The other two reasons are the server's own and a dismissal's.
pub const BREACHES: [Reason; 9] = [
    Reason::IllegalContent,
    Reason::NoRights,
    Reason::Harassment,
    Reason::HateOrViolence,
    Reason::ChildSexualContent,
    Reason::Spam,
    Reason::Circumvention,
    Reason::Scraping,
    Reason::Disruption,
];

/// How the panel calls a reason.
pub const fn reason_label(reason: Reason) -> &'static str {
    match reason {
        Reason::IllegalContent => "Illegal content",
        Reason::NoRights => "No right to share it (e.g. copyright)",
        Reason::Harassment => "Harassment, threats, insults or impersonation",
        Reason::HateOrViolence => "Hate speech, violence or self-harm",
        Reason::ChildSexualContent => "Sexual content involving minors",
        Reason::Spam => "Spam, advertising or bulk accounts",
        Reason::Circumvention => "Circumventing anti-abuse measures",
        Reason::Scraping => "Automated scraping",
        Reason::Disruption => "Disrupting the service",
        Reason::NoBreach => "No breach found",
        Reason::ParentRemoved => "Comment it replies to removed",
    }
}

/// The reason and the facts that a form brings.
#[derive(Debug, Clone)]
pub struct Ruling {
    /// The reason's name, or nothing for routine work.
    pub reason: String,
    /// The facts, in the moderator's words.
    pub details: String,
}

impl Ruling {
    pub(crate) fn read(form: &mut Fields) -> Self {
        Self {
            reason: form.or("reason", &Text::any(), String::new()),
            details: form.or("details", &Text::any().at_most(FACTS), String::new()),
        }
    }

    /// The reason, if it fits: a measure needs a breach, and a dismissal is that there was none.
    pub(crate) fn reason(&self, action: Action) -> Result<Reason, Stop> {
        let Some(reason) = Reason::named(&self.reason) else {
            return Err(refused(UNPROCESSABLE, "Pick a reason for this decision"));
        };
        let fits = if action.is_dismissal() {
            reason == Reason::NoBreach
        } else {
            BREACHES.contains(&reason)
        };
        if fits {
            Ok(reason)
        } else {
            Err(refused(
                UNPROCESSABLE,
                "That reason doesn't fit this decision",
            ))
        }
    }

    /// The same where it can be no measure at all but routine work: `None` then.
    pub(crate) fn optional_reason(&self, action: Action) -> Result<Option<Reason>, Stop> {
        if self.reason.is_empty() {
            Ok(None)
        } else {
            self.reason(action).map(Some)
        }
    }
}

/// In the order of the Python server's.
pub fn routes() -> Vec<Route> {
    let mut routes = Vec::from(accounts::routes());
    routes.extend(comments::routes());
    routes.extend(bans::routes());
    routes.extend(reports::routes());
    routes.extend(decisions::routes());
    routes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked(reason: &str) -> Ruling {
        Ruling {
            reason: reason.to_owned(),
            details: String::new(),
        }
    }

    #[test]
    fn a_measure_needs_a_breach_and_a_dismissal_that_there_is_none() {
        let is_good = |reason, action| picked(reason).reason(action).is_ok();
        assert!(is_good("spam", Action::CommentRemoved));
        assert!(is_good("no_breach", Action::ReviewReportDismissed));
        assert!(!is_good("no_breach", Action::AccountSuspended));
        assert!(!is_good("spam", Action::ProfileReportDismissed));
        for action in Action::ALL.iter().copied() {
            assert!(
                !is_good("parent_removed", action),
                "only the server gives it"
            );
            assert!(!is_good("", action) && !is_good("Spam", action));
        }
    }

    #[test]
    fn routine_work_is_no_measure() {
        let action = Action::AccountClosed;
        assert!(matches!(picked("").optional_reason(action), Ok(None)));
        assert!(matches!(
            picked("spam").optional_reason(action),
            Ok(Some(Reason::Spam))
        ));
        assert!(picked("no_breach").optional_reason(action).is_err());
    }
}
