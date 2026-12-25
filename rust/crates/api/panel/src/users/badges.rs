/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:13.757756
+ Revised: 	2026/12/25 18:17:13.757756
*/

//! What an account is, as the pages show it beside its name.

use chrono::{DateTime, Utc};
use renar_platform_database::Account;
use renar_platform_database::panel::ListedUser;

/// Whether its address was confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Address {
    Unconfirmed,
    Confirmed,
    /// It counts as confirmed, without a code.
    Bypassed,
}

/// See the module.
#[expect(clippy::struct_excessive_bools, reason = "each is a badge of its own")]
pub struct Badges {
    pub id: i32,
    pub verified: bool,
    pub is_premium: bool,
    pub is_tester: bool,
    pub verification_requested: bool,
    address: Address,
}

const fn address((confirmed, bypassed): (bool, bool)) -> Address {
    match (confirmed, bypassed) {
        (false, _) => Address::Unconfirmed,
        (true, true) => Address::Bypassed,
        (true, false) => Address::Confirmed,
    }
}

impl Badges {
    pub fn of(account: &Account, now: DateTime<Utc>) -> Self {
        Self {
            id: account.id,
            verified: account.verified,
            is_premium: account.is_premium(now),
            is_tester: account.tester_since.is_some(),
            verification_requested: account.verification_requested,
            address: address((account.email_confirmed, account.email_confirmation_bypassed)),
        }
    }

    pub fn of_listed(user: &ListedUser, now: DateTime<Utc>) -> Self {
        Self {
            id: user.id,
            verified: user.verified,
            is_premium: user.premium_until.is_some_and(|until| until > now),
            is_tester: user.tester_since.is_some(),
            verification_requested: user.verification_requested,
            address: address((user.email_confirmed, user.email_confirmation_bypassed)),
        }
    }

    /// The colour of its address: an unconfirmed one keeps the account out of the rankings.
    pub const fn address_class(&self) -> &'static str {
        match self.address {
            Address::Unconfirmed => "email-unconfirmed",
            Address::Confirmed | Address::Bypassed => "email-confirmed",
        }
    }

    pub const fn address_title(&self) -> &'static str {
        match self.address {
            Address::Unconfirmed => "email not confirmed",
            Address::Confirmed => "email confirmed",
            Address::Bypassed => {
                "email confirmed (bypassed: OTP was off at signup or when disabled, or made with \
                 user-create)"
            }
        }
    }
}
