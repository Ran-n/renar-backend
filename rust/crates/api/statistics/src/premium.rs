/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:02.063769
+ Revised: 	2026/12/25 17:24:59.116676
*/

//! What a premium account gets.

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::ApiError;
use renar_platform_database::Account;

/// Refuses whoever has no premium.
pub fn require_premium(account: &Account) -> Result<(), ApiError> {
    if account.is_premium(Utc::now()) {
        Ok(())
    } else {
        let reason = "Premium subscription required";
        Err(ApiError::Refused(StatusCode::FORBIDDEN, reason))
    }
}

/// A part of premium that the site can switch off.
pub struct Perk {
    /// Whether it is switched on.
    pub is_on: bool,
    /// What a caller is told while it isn't.
    pub switched_off: &'static str,
}

/// Refuses whoever has no premium, and everyone while the perk is switched off for the site.
pub fn require_perk(account: &Account, perk: &Perk) -> Result<(), ApiError> {
    require_premium(account)?;
    if perk.is_on {
        Ok(())
    } else {
        Err(ApiError::Refused(StatusCode::FORBIDDEN, perk.switched_off))
    }
}
