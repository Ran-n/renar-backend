/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:08:59.752844
+ Revised: 	2026/12/25 19:45:11.225661
*/

//! `/premium`: the colours a premium account chooses, and asking for the verified mark. The apps
//! lock these controls on their own, but this is what enforces it.

mod colors;
mod restoring;

use axum::http::StatusCode;
use renar_api_account::account_as_stored;
use renar_api_shared::{Answer, ApiError, Call, json};
use renar_platform_database::Account;
use renar_platform_database::statistics::VerificationAsk;
use serde::Serialize;

use crate::premium::{Perk, require_perk, require_premium};
use colors::Changes;
pub use restoring::restored_style;

/// Colours readable on both themes, offered by the pickers; any `#rrggbb` may be saved.
const PALETTE: [&str; 15] = [
    "#E5484D", "#E93D82", "#D6409F", "#AB4ABA", "#6E56CF", "#3E63DD", "#0090FF", "#00A2C7",
    "#12A594", "#46A758", "#F76B15", "#FFB224", "#000000", "#FFFFFF", "#8B8D98",
];
const STYLE_OFF: &str = "Profile style is currently disabled";
const VERIFICATION_OFF: &str = "Verification requests are currently disabled";

#[derive(Serialize)]
struct Palette {
    colors: [&'static str; 15],
}

/// The colours the pickers offer.
pub async fn palette(call: Call) -> Answer {
    call.app.signed_in(&call.asked).await?;
    json(StatusCode::OK, &Palette { colors: PALETTE })
}

/// The account as it is after a change, as `GET /auth/me` would store it.
async fn answered(call: &Call, account: &Account) -> Answer {
    json(
        StatusCode::OK,
        &account_as_stored(&call.app, account.id).await?,
    )
}

/// Changes the colours the body names; an explicit null clears one.
pub async fn update(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    require_premium(&account)?;
    let changes = Changes::read(sent.fields())?;
    let perk = Perk {
        is_on: call.app.site().perks.style,
        switched_off: STYLE_OFF,
    };
    require_perk(&account, &perk)?;
    if !changes.is_empty() {
        let stored = work.hold_style(account.id).await?;
        let style = changes.applied(&stored);
        if style != stored {
            work.save_style(account.id, &style).await?;
        }
        work.commit().await?;
        tracing::info!("user id={} updated premium style", account.id);
        call.app.events.publish(account.id, "settings_changed");
    }
    answered(&call, &account).await
}

/// Asks for the verified mark.
pub async fn ask_verification(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let perk = Perk {
        is_on: call.app.site().perks.verification,
        switched_off: VERIFICATION_OFF,
    };
    require_perk(&account, &perk)?;
    if account.verified {
        return Err(ApiError::Refused(StatusCode::CONFLICT, "Already verified"));
    }
    work.set_verification_request(account.id, VerificationAsk::Made)
        .await?;
    work.commit().await?;
    tracing::info!("user id={} requested verification", account.id);
    answered(&call, &account).await
}

/// Takes the request back. It works also after premium lapsed.
pub async fn withdraw_verification(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    work.set_verification_request(account.id, VerificationAsk::Withdrawn)
        .await?;
    work.commit().await?;
    tracing::info!("user id={} withdrew verification request", account.id);
    answered(&call, &account).await
}
