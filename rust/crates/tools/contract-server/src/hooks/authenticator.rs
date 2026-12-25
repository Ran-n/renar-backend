/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:24.104971
+ Revised: 	2026/12/25 15:41:06.808538
*/

//! Authenticators whose codes a test can make.

use chrono::{TimeDelta, Utc};
use renar_api_shared::App;
use renar_model_auth::{
    Sealed, current_code, matching_step, new_recovery_codes, new_secret, open_sealed,
    recovery_code_hash, seal,
};
use renar_platform_settings::SealingKeyError;
use serde_json::json;

use super::accounts::number_of;
use super::{Done, Hook, HookError, changed, not_ok};

/// Two codes in a row come from steps this far apart.
const STEP: TimeDelta = TimeDelta::seconds(30);

/// The key that seals secrets, made the first time.
fn key(app: &App) -> Result<Vec<u8>, SealingKeyError> {
    match app.settings.admin.sealing_key() {
        Err(error) if error.is_missing() => app.settings.admin.make_sealing_key(),
        read => read,
    }
}

/// Turns one on as if its owner had confirmed it with the last step's code, so the present one
/// still signs in.
pub async fn seed(hook: &Hook<'_>, name: &str) -> Done {
    let Some(id) = number_of(hook, name).await? else {
        return Ok(not_ok());
    };
    let app = hook.bench.app().await;
    let (secret, codes) = (new_secret(), new_recovery_codes());
    let earlier = Utc::now() - STEP;
    let step =
        current_code(&secret, earlier).and_then(|code| matching_step(&secret, &code, earlier));
    let sealed = seal(&key(&app).map_err(HookError::failed)?, id, &secret);
    let (Some(step), Some(sealed)) = (step, sealed) else {
        return Err(HookError::failed("the new secret can't be used"));
    };
    let hashes: Vec<String> = codes.iter().map(|code| recovery_code_hash(code)).collect();
    let mut work = app.database.begin().await?;
    work.clear_authenticator(id).await?;
    work.begin_setup(id, &sealed).await?;
    work.finish_setup(id, step).await?;
    work.replace_recovery_codes(id, &hashes).await?;
    work.commit().await?;
    Ok(json!({ "ok": true, "secret": secret, "recovery_codes": codes }))
}

/// The present code of the secret in use, or of the one being set up.
pub async fn code(hook: &Hook<'_>, name: &str) -> Done {
    let Some(id) = number_of(hook, name).await? else {
        return Ok(not_ok());
    };
    let app = hook.bench.app().await;
    let setup = app.database.begin().await?.lock_setup(id).await?;
    let sealed = setup.and_then(|setup| setup.secret_enc.or(setup.pending_secret_enc));
    let Some(bytes) = sealed else {
        return Ok(not_ok());
    };
    let sealed = Sealed {
        user_id: id,
        bytes: &bytes,
    };
    let secret = open_sealed(&key(&app).map_err(HookError::failed)?, sealed);
    let code = secret.and_then(|secret| current_code(&secret, Utc::now()));
    Ok(json!({ "ok": code.is_some(), "code": code }))
}

/// Lets the present code be used again: tests sign in more often than twice a minute.
pub async fn reset_step(hook: &Hook<'_>, name: &str) -> Done {
    let forget = "UPDATE user_authenticators SET last_step = NULL WHERE user_id = $1";
    let id = number_of(hook, name).await?;
    let forget = sqlx::query(forget).bind(id).execute(&hook.bench.pool);
    Ok(changed(forget.await?.rows_affected()))
}
