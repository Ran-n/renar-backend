/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:36.327049
+ Revised: 	2026/12/25 18:37:36.327049
*/

//! What became of an invite code.

use chrono::{DateTime, Utc};
use renar_platform_database::panel::ListedInvite;

/// Whether a code still lets anyone in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Active,
    Exhausted,
    Expired,
    Revoked,
}

/// In the page's order.
pub const STATES: [State; 4] = [
    State::Active,
    State::Exhausted,
    State::Expired,
    State::Revoked,
];

impl State {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Exhausted => "exhausted",
            Self::Expired => "expired",
            Self::Revoked => "revoked",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Exhausted => "Exhausted",
            Self::Expired => "Expired",
            Self::Revoked => "Revoked",
        }
    }

    pub const fn colour(self) -> &'static str {
        match self {
            Self::Active => "--green",
            Self::Exhausted => "--orange",
            Self::Expired => "--red",
            Self::Revoked => "--purple",
        }
    }
}

/// A code as the page shows it.
pub struct Row {
    pub invite: ListedInvite,
    pub state: State,
    pub is_expired: bool,
    pub is_exhausted: bool,
}

impl Row {
    pub fn new(invite: ListedInvite, now: DateTime<Utc>) -> Self {
        if invite.revoked {
            return Self {
                invite,
                state: State::Revoked,
                is_expired: false,
                is_exhausted: false,
            };
        }
        let expired = invite.expires_at.filter(|until| *until <= now);
        let is_exhausted = invite.max_uses.is_some_and(|most| invite.uses >= most);
        let state = match (expired, is_exhausted) {
            // Whichever came first.
            (Some(until), true) if invite.last_used_at.is_some_and(|used| used < until) => {
                State::Exhausted
            }
            (Some(_), _) => State::Expired,
            (None, true) => State::Exhausted,
            (None, false) => State::Active,
        };
        Self {
            invite,
            state,
            is_expired: expired.is_some(),
            is_exhausted,
        }
    }

    /// The states shown on it: both when it ran out of time and of uses.
    pub fn pills(&self) -> Vec<State> {
        if self.is_expired && self.is_exhausted {
            vec![State::Expired, State::Exhausted]
        } else {
            vec![self.state]
        }
    }

    /// How much of its uses is gone, in hundredths.
    pub fn percent(&self) -> Option<i64> {
        let most = self.invite.max_uses?;
        let part = i64::from(self.invite.uses) * 100;
        Some(part.checked_div(most.into()).unwrap_or(100).min(100))
    }

    /// What the page's search looks through.
    pub fn searched(&self) -> String {
        format!("{} {}", self.invite.code, self.invite.maker).to_lowercase()
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;

    fn invite(now: DateTime<Utc>, uses: i32, hours: i64) -> ListedInvite {
        ListedInvite {
            id: 1,
            code: "Abc".to_owned(),
            maker: "Someone".to_owned(),
            max_uses: Some(3),
            uses,
            expires_at: Some(now - TimeDelta::hours(1)),
            revoked: false,
            created_at: now,
            last_used_at: Some(now - TimeDelta::hours(hours)),
        }
    }

    #[test]
    fn a_code_is_what_it_became_first() {
        let now = Utc::now();
        let row = Row::new(invite(now, 3, 2), now);
        assert_eq!(row.state, State::Exhausted);
        assert_eq!(row.pills(), [State::Expired, State::Exhausted]);
        assert_eq!(Row::new(invite(now, 3, 0), now).state, State::Expired);
        let row = Row::new(invite(now, 2, 2), now);
        assert_eq!((row.state, row.percent()), (State::Expired, Some(66)));
        let mut ahead = invite(now, 2, 2);
        ahead.expires_at = None;
        assert_eq!(Row::new(ahead.clone(), now).state, State::Active);
        ahead.uses = 4;
        let row = Row::new(ahead.clone(), now);
        assert_eq!((row.state, row.percent()), (State::Exhausted, Some(100)));
        ahead.revoked = true;
        let row = Row::new(ahead, now);
        assert_eq!((row.state, row.is_exhausted), (State::Revoked, false));
        assert_eq!(row.searched(), "abc someone");
    }
}
