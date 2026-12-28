/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.991254
+ Revised: 	2026/12/28 04:21:23.200080
*/

//! The settings of the profile and of the app.

use chrono::Utc;
use renar_api_account::restored_preferences;
use renar_api_statistics::restored_style;

use super::Import;
use crate::refusal::Refusal;
use crate::values::Row;

/// Restores the settings the account may have today: what an export was made with while its owner
/// was premium is left out once they no longer are.
pub async fn restore(import: &Import<'_>, profile: &Row) -> Result<(), Refusal> {
    let mut work = import.begin().await?;
    let account = work.account(import.user).await?;
    let account = account.ok_or(Refusal::AccountGone)?;
    let perks = import.app.site().perks;
    let preferences = restored_preferences(profile, (&account, &perks));
    let mut is_changed = work.save_preferences(import.user, &preferences).await?;
    if account.is_premium(Utc::now()) && perks.style {
        let stored = work.hold_style(import.user).await?;
        let style = restored_style(profile, &stored);
        if style != stored {
            work.save_style(import.user, &style).await?;
            is_changed = true;
        }
    }
    work.commit().await?;
    if is_changed {
        import.app.events.publish(import.user, "settings_changed");
    }
    Ok(())
}
