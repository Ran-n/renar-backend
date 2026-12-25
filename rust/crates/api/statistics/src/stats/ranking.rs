/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:02.193579
+ Revised: 	2026/12/25 17:24:59.598906
*/

//! The ranking by watch time, for premium accounts. Books have no watch time, so reading adds
//! nothing to it.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, Call, Text, json};
use renar_platform_database::{Account, Work};
use serde::Serialize;

use crate::premium::{Perk, require_perk};

/// The one thing ranked by. The column it reads is kept by the database's triggers.
const WATCH_TIME: Metric = Metric {
    key: "watch_time",
    label: "Total watch time",
    unit: "minutes",
};
const SWITCHED_OFF: &str = "Ranking is currently disabled";

/// A ranking that can be asked for.
#[derive(Debug, Clone, Copy, Serialize)]
struct Metric {
    key: &'static str,
    label: &'static str,
    unit: &'static str,
}

#[derive(Serialize)]
struct Ranking {
    metric: &'static str,
    label: &'static str,
    unit: &'static str,
    rank: i64,
    total_users: i32,
    value: i64,
    percentile: Option<f64>,
    metrics: [Metric; 1],
}

/// A share in per cent with one decimal, rounded as the exact binary value says.
fn percentile(rank: i64, total: i32) -> Option<f64> {
    if total == 0 {
        return None;
    }
    #[expect(clippy::cast_precision_loss, reason = "no site has 2^52 accounts")]
    let share = rank as f64 / f64::from(total) * 100.0;
    format!("{share:.1}").parse().ok()
}

async fn premium_member(call: &Call) -> Result<(Work, Account), ApiError> {
    let (work, account) = call.app.signed_in(&call.asked).await?;
    let is_on = call.app.site().perks.ranking;
    let perk = Perk {
        is_on,
        switched_off: SWITCHED_OFF,
    };
    require_perk(&account, &perk)?;
    Ok((work, account))
}

/// Which rankings there are.
pub async fn ranking_metrics(call: Call) -> Answer {
    premium_member(&call).await?;
    json(StatusCode::OK, &[WATCH_TIME])
}

/// Where the caller stands. Without `metric`, the one they are placed best on.
pub async fn ranking(call: Call) -> Answer {
    let (mut work, account) = premium_member(&call).await?;
    let mut query = call.query();
    let metric = query.optional("metric", &Text::any());
    query.finish()?;
    if let Some(unknown) = metric.filter(|metric| metric != WATCH_TIME.key) {
        let reason = format!("Unknown ranking metric: {unknown}");
        return Err(ApiError::Explained(StatusCode::NOT_FOUND, reason));
    }
    let place = work.ranking_place(account.id).await?;
    let rank = place.ahead + 1;
    json(
        StatusCode::OK,
        &Ranking {
            metric: WATCH_TIME.key,
            label: WATCH_TIME.label,
            unit: WATCH_TIME.unit,
            rank,
            total_users: place.total,
            value: place.value,
            percentile: percentile(rank, place.total),
            metrics: [WATCH_TIME],
        },
    )
}

#[cfg(test)]
mod tests {
    use super::percentile;

    /// The numbers are Python's `round(rank / total * 100, 1)`.
    #[test]
    fn a_share_is_rounded_as_the_python_server_does() {
        let asked = [
            (1, 3),
            (2, 3),
            (1, 8),
            (1, 16),
            (1, 160),
            (3, 16),
            (1, 2000),
            (7, 400),
        ];
        let given = asked.map(|(rank, total)| percentile(rank, total).expect("a share"));
        let python = [33.3, 66.7, 12.5, 6.2, 0.6, 18.8, 0.1, 1.8];
        assert_eq!(given.map(f64::to_bits), python.map(f64::to_bits));
        assert_eq!(percentile(1, 0), None);
    }
}
