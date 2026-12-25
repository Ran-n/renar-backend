/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:24.161839
+ Revised: 	2026/12/25 15:41:06.872846
*/

//! Rows that only a periodic task makes: a notification, the next episode, a list of episodes.

use chrono::{TimeDelta, Utc};
use serde_json::json;

use super::accounts::number_of;
use super::{Done, Hook, HookError, changed, not_ok, ok};

pub async fn notify(hook: &Hook<'_>, name: &str) -> Done {
    let Some(user) = number_of(hook, name).await? else {
        return Ok(not_ok());
    };
    let add = "INSERT INTO notifications
            (user_id, kind, title, body, season, episode, read, created_at)
        VALUES ($1, 'new_episode', $2, $3, 1, 1, false, $4) RETURNING id";
    let id: i32 = sqlx::query_scalar(add)
        .bind(user)
        .bind(hook.text("title", "New episode aired"))
        .bind(hook.text("body", "S01E01 is now available."))
        .bind(Utc::now())
        .fetch_one(&hook.bench.pool)
        .await?;
    Ok(json!({ "ok": true, "id": id }))
}

pub async fn set_next_episode(hook: &Hook<'_>, entry: i32) -> Done {
    let days = hook.number("days_until")?;
    let days = days.ok_or_else(|| HookError::unusable("days_until is needed"))?;
    let day = Utc::now().date_naive() + TimeDelta::days(days.into());
    let set = "UPDATE titles SET next_episode_air_date = $2, next_episode_season = $3,
            next_episode_number = $4, tmdb_id = coalesce($5, tmdb_id)
        WHERE id = (SELECT title_id FROM media_items WHERE id = $1)";
    let set = sqlx::query(set)
        .bind(entry)
        .bind(day)
        .bind(hook.number("season")?.unwrap_or(1))
        .bind(hook.number("episode")?.unwrap_or(1))
        .bind(hook.number("tmdb_id")?);
    let set = set.execute(&hook.bench.pool).await?;
    Ok(changed(set.rows_affected()))
}

/// Gives a title its episodes: the body is how many each season has.
pub async fn set_episodes(hook: &Hook<'_>, entry: i32) -> Done {
    let sizes: Vec<i32> = serde_json::from_value(hook.json()?)
        .map_err(|error| HookError::unusable(error.to_string()))?;
    let count = "UPDATE titles SET total_episodes = $2, total_seasons = $3
        WHERE id = (SELECT title_id FROM media_items WHERE id = $1) RETURNING id";
    let title: Option<i32> = sqlx::query_scalar(count)
        .bind(entry)
        .bind(sizes.iter().sum::<i32>())
        .bind(i32::try_from(sizes.len()).map_err(HookError::failed)?)
        .fetch_optional(&hook.bench.pool)
        .await?;
    let add = "INSERT INTO episodes (title_id, season, episode_number, updated_at)
        SELECT $1, season, number, $3
        FROM unnest($2::int[]) WITH ORDINALITY AS sizes (size, season),
            generate_series(1, size) AS number";
    let Some(title) = title else {
        return Ok(not_ok());
    };
    let add = sqlx::query(add).bind(title).bind(&sizes).bind(Utc::now());
    add.execute(&hook.bench.pool).await?;
    Ok(ok())
}
