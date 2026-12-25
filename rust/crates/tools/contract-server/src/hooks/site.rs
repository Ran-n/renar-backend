/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:24.216626
+ Revised: 	2026/12/25 15:41:06.934531
*/

//! What an admin would do in the panel: the site's settings and invites.

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use data_encoding::BASE64URL_NOPAD;
use renar_api_shared::load_site_settings;
use renar_platform_database::NewInvite;
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;
use sqlx::types::Json;

use super::{Done, Hook, HookError, ok};

/// Sets fields of the site's settings; they count from the next request.
pub async fn change(hook: &Hook<'_>) -> Done {
    let given = hook.json()?;
    let Value::Object(fields) = &given else {
        return Err(HookError::unusable("the settings must be an object"));
    };
    let pool = &hook.bench.pool;
    let row = "SELECT to_jsonb(site_settings) FROM site_settings WHERE id = 1";
    let Json(row): Json<Value> = sqlx::query_scalar(row).fetch_one(pool).await?;
    for name in fields.keys() {
        // Only the name of a column becomes part of a statement.
        if row.get(name).is_none() {
            return Err(HookError::unusable(format!("no such site setting: {name}")));
        }
        let set = format!(
            r#"UPDATE site_settings SET "{name}" =
                (jsonb_populate_record(site_settings, $1))."{name}" WHERE id = 1"#
        );
        let set = sqlx::query(AssertSqlSafe(set)).bind(Json(&given));
        set.execute(pool).await?;
    }
    load_site_settings(&hook.bench.app().await).await?;
    Ok(ok())
}

/// The moment a day or a time stands for; without a zone it is UTC.
fn moment(text: &str) -> Result<DateTime<Utc>, HookError> {
    if let Ok(day) = text.parse::<NaiveDate>() {
        return Ok(day.and_time(NaiveTime::MIN).and_utc());
    }
    let read = text.parse::<DateTime<Utc>>();
    read.map_err(|_| HookError::unusable("Invalid expires_at format"))
}

/// Makes an invite.
pub async fn invite(hook: &Hook<'_>) -> Done {
    let expires_at = hook.query.get("expires_at").filter(|text| !text.is_empty());
    let code = BASE64URL_NOPAD.encode(&rand::random::<[u8; 10]>());
    let new = NewInvite {
        code: &code,
        admin: "contract",
        max_uses: hook.number("max_uses")?,
        expires_at: expires_at.map(|text| moment(text)).transpose()?,
    };
    let mut work = hook.bench.app().await.database.begin().await?;
    let id = work.add_invite(&new).await?;
    work.commit().await?;
    Ok(json!({ "ok": true, "id": id, "code": code }))
}
