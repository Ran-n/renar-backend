/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 20:01:07.127208
+ Revised: 	2026/12/25 20:36:57.705081
*/

//! Which of the two pairs of Turnstile keys a request gets.

use crate::running::Running;

const SETTINGS: [(&str, &str); 6] = [
    ("PROD_TURNSTILE_SITE_KEY", "made-up-public"),
    ("PROD_TURNSTILE_SECRET_KEY", "made-up-private"),
    ("DEV_TURNSTILE_SITE_KEY", "made-up-dev-public"),
    ("DEV_TURNSTILE_SECRET_KEY", "made-up-dev-private"),
    ("TURNSTILE_DEV_HOSTNAMES", r#"["api.dev.renar.test"]"#),
    ("TURNSTILE_ENABLED", "true"),
];

#[tokio::test]
async fn those_for_development_are_for_this_pc_only() {
    let server = Running::new("", &SETTINGS).await;
    for (host, from, key) in [
        ("api.dev.renar.test", "", "made-up-dev-public"),
        ("api.renar.test", "", "made-up-public"),
        // Through a proxy on this PC, from elsewhere.
        (
            "api.dev.renar.test",
            "X-Forwarded-For: 203.0.113.9\r\n",
            "made-up-public",
        ),
    ] {
        let request = format!(
            "GET /auth/registration-status HTTP/1.1\r\nHost: {host}\r\n{from}Connection: close\r\n\r\n"
        );
        let answer = server.send(request.as_bytes()).await;
        let told: serde_json::Value = serde_json::from_slice(&answer.body).expect("JSON");
        assert_eq!(told["turnstile_site_key"], key, "{host} {from}");
    }
    server.stop().await.remove().await;
}
