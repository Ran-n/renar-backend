/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.174959
+ Revised: 	2026/12/25 14:35:55.174959
*/

use crate::{done, made, seeds};

#[tokio::test]
async fn the_first_settings_come_from_the_environment_and_the_row_owns_them_afterwards() {
    let (schema, database) = made().await;
    let given = [
        ("EXEMPT_IPS", "[\"203.0.113.7\"]"),
        ("BAN_MINUTES", "7"),
        ("TRUST_PROXY_HEADERS", "1"),
    ];
    let first = database
        .site_settings(&seeds(&given))
        .await
        .expect("settings");
    assert_eq!(
        (first.limits.ban_minutes, first.limits.rate_limit_per_minute),
        (7, 600)
    );
    assert_eq!(
        (first.exempt_ips.as_slice(), first.trust_proxy_headers),
        (["203.0.113.7".to_owned()].as_slice(), true)
    );
    assert_eq!(
        (
            first.email_confirmation_grace_days,
            first.deletion_grace_days
        ),
        (7, 30)
    );
    let again = database.site_settings(&seeds(&[])).await.expect("settings");
    assert_eq!(again, first);
    let row = "SELECT invite_only || ' ' || premium_ranking_enabled || ' ' || email_sender_name FROM site_settings";
    assert_eq!(schema.lines(row).await, ["false true Renar"]);
    done((schema, database)).await;
}
