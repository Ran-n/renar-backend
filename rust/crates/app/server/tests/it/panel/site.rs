/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:39:09.351296
+ Revised: 	2026/12/28 15:01:07.376440
*/

//! What an admin sets for the whole site.

use super::accounts::{refused, went_to};
use super::browser::{Browser, header, server, text};
use crate::running::{Answer, Running};

/// Every number of the form, as the page has them.
const NUMBERS: [&str; 18] = [
    "rate_limit_per_minute=600",
    "flood_ban_per_minute=6000",
    "auth_rate_limit_per_minute=60",
    "register_per_hour_per_ip=50",
    "username_check_per_minute=60",
    "login_backoff_threshold=5",
    "login_backoff_account_threshold=20",
    "login_backoff_minutes=15",
    "probe_ban_threshold=10",
    "probe_window_minutes=10",
    "ban_minutes=60",
    "strike_ban_threshold=3",
    "tmdb_db_cache_hours=24",
    "confirmation_code_ttl_minutes=15",
    "email_confirmation_grace_days=7",
    "unconfirmed_account_cleanup_days=14",
    "username_cooldown_days=30",
    "deletion_grace_days=30",
];
const SENDER: &str = "email_sender_name=Renar&email_sender_address=noreply%40example.com";
const SAVED: &str = "/admin/settings?saved=1";

/// The form of the page as it is now, with these fields besides the numbers and the sender. Of a
/// field that is there twice the last one counts.
pub async fn form(browser: &Browser<'_>, more: &str) -> String {
    let page = text(&browser.get("/admin/settings").await);
    let loaded = page.split(r#"name="loaded" value=""#).nth(1);
    let loaded = loaded.and_then(|rest| rest.split('"').next());
    let loaded = loaded.unwrap_or_default();
    format!("{}&{SENDER}&loaded={loaded}{more}", NUMBERS.join("&"))
}

/// Saves the page with these fields.
async fn save(browser: &Browser<'_>, more: &str) -> Answer {
    let form = form(browser, more).await;
    browser.post("/admin/settings", &form).await
}

/// The page of a save that was refused, which says why above the settings.
fn page_refused(answer: &Answer, status: u16, why: &str) -> String {
    let page = text(answer);
    assert_eq!(answer.status, status, "{page}");
    assert_eq!(header(answer, "content-type"), "text/html; charset=utf-8");
    let why = why.replace('\'', "&#x27;");
    let banner = format!(
        r#"<div class="flash-banner refused" role="alert">&#x26A0; Nothing was saved. {why}</div>"#
    );
    assert!(page.contains(&banner), "{why}");
    page
}

/// One column of the settings, as text.
async fn stored(server: &Running, column: &str) -> String {
    let read = format!("SELECT {column}::text FROM site_settings");
    server.schema.lines(&read).await.remove(0)
}

/// The server reads no `.env` file, and its commands are those of `renar`.
#[tokio::test]
async fn the_pages_say_what_works_on_this_server() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let settings = text(&browser.get("/admin/settings").await);
    assert!(settings.contains("BREVO_API_KEY is not set in /etc/renar/renar.env"));
    assert!(settings.contains("PROD_TURNSTILE_SECRET_KEY are not set in /etc/renar/renar.env"));
    assert!(!settings.contains("'s .env"));
    let security = text(&browser.get("/admin/security").await);
    assert!(security.contains("<code>sudo renar admin-reset-totp seed_code</code>"));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn settings_are_saved_at_once_and_followed_by_the_next_request() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let more = "&registration_open=1&email_confirmation_enabled=1&turnstile_dev_hostnames=a.example%2C+b.example\
        &exempt_ips=0%3A0%3A0%3A0%3A0%3A0%3A0%3A1%2C+192.0.2.1";
    let answer = save(&browser, more).await;
    went_to(&answer, SAVED);
    assert_eq!(
        stored(&server, "exempt_ips").await,
        r#"["::1", "192.0.2.1"]"#
    );
    let hosts = r#"["a.example", "b.example"]"#;
    assert_eq!(stored(&server, "turnstile_dev_hostnames").await, hosts);
    let page = text(&browser.get(SAVED).await);
    assert!(page.contains("Settings saved") && page.contains(r#"value="::1, 192.0.2.1""#));
    assert!(page.contains(r#"id="ban_minutes" name="ban_minutes" value="60" min="1" max="1440""#));
    assert!(page.contains("PayBack License (PBL) v") && page.contains("<td>sqlx</td>"));
    // Closed, for the very next request.
    went_to(
        &save(&browser, "&email_confirmation_enabled=1").await,
        SAVED,
    );
    let body =
        r#"{"username": "newcomer", "email": "new@example.com", "password": "correct horse 1"}"#;
    let answer = server.ask("POST /auth/register", "", body).await;
    assert_eq!(answer.status, 403, "{}", text(&answer));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn every_field_that_cant_be_used_is_told_at_once() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let answer = browser
        .post(
            "/admin/settings",
            "ban_minutes=0&email_sender_name=+&invite_only=maybe",
        )
        .await;
    let told: serde_json::Value = serde_json::from_slice(&answer.body).expect("JSON");
    let told = told["detail"].as_array().expect("problems").clone();
    assert_eq!((answer.status, told.len()), (422, 21));
    let kinds: Vec<&str> = [0, 1, 11, 14]
        .into_iter()
        .filter_map(|place| told[place]["type"].as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "bool_parsing",
            "missing",
            "greater_than_equal",
            "string_too_short"
        ]
    );
    let whole =
        serde_json::json!({"ban_minutes": "0", "email_sender_name": " ", "invite_only": "maybe"});
    assert_eq!(
        (&told[1]["input"], &told[14]["input"]),
        (&whole, &serde_json::json!(""))
    );
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_host_or_an_address_that_is_none_changes_nothing() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let before = stored(&server, "site_settings").await;
    for (more, why) in [
        (
            "&turnstile_dev_hostnames=a%3A80&exempt_ips=x",
            "Turnstile dev hostnames: 'a:80' isn't a host name",
        ),
        (
            "&exempt_ips=127.0.0.1%2C+x",
            "Exempt IPs: 'x' isn't an IP address",
        ),
    ] {
        page_refused(&save(&browser, more).await, 422, why);
    }
    assert_eq!(stored(&server, "site_settings").await, before);
    server.stop().await.remove().await;
}

/// What was typed is still in the page, to be mended and sent again; what is said to be stored is
/// what is.
#[tokio::test]
async fn what_was_typed_outlives_a_refusal() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let on = "&registration_open=1&email_confirmation_enabled=1";
    went_to(&save(&browser, on).await, SAVED);
    let usual = text(&browser.get("/admin/settings").await);
    assert!(!usual.contains("data-confirming"));
    let typed = "&invite_only=1&ban_minutes=77&strike_ban_threshold=2&email_sender_name=%22Me%22\
        &exempt_ips=192.0.2.1%2C+%3Cx%3E";
    let why = "Exempt IPs: '&lt;x&gt;' isn't an IP address";
    let page = page_refused(&save(&browser, typed).await, 422, why);
    for part in [
        r#"name="ban_minutes" value="77""#,
        r#"name="strike_ban_threshold" value="2" min="3""#,
        r#"value="&quot;Me&quot;""#,
        r#"name="exempt_ips" value="192.0.2.1, &lt;x&gt;""#,
        r#"data-value="&lt;x&gt;""#,
        // The boxes are as they were left, above them stands what is stored.
        r#"id="invite_only" value="1" aria-describedby="invite_only_desc" checked"#,
        r#"id="registration_open" value="1" aria-describedby="registration_open_desc" >"#,
        r#"Registration</span>
        <span class="status-chip-value">Open"#,
        // Off confirms everybody for good, so it is asked again.
        "data-confirming",
    ] {
        assert!(page.contains(part), "{part}");
    }
    // Sent again as it is but for the wrong entries, it is saved.
    let loaded = page.split(r#"name="loaded" value=""#).nth(1);
    let loaded = loaded.and_then(|rest| rest.split('"').next());
    let loaded = loaded.expect("the fingerprint");
    let mended = format!("{}&{SENDER}&loaded={loaded}", NUMBERS.join("&"));
    went_to(&browser.post("/admin/settings", &mended).await, SAVED);
    server.stop().await.remove().await;
}

const STALE: &str = "The settings changed after you opened the page. It now shows the current ones: make your change again.";

/// The form sends every setting, so one from before another admin's change would undo it.
#[tokio::test]
async fn a_page_from_before_another_change_undoes_nothing() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let old = form(&browser, "&exempt_ips=192.0.2.9").await;
    went_to(&save(&browser, "&exempt_ips=192.0.2.1").await, SAVED);
    // Not what was typed: sent again with the rest of it, that would undo the other change.
    let page = page_refused(&browser.post("/admin/settings", &old).await, 409, STALE);
    assert!(page.contains(r#"name="exempt_ips" value="192.0.2.1""#));
    let unusable = old.replace("192.0.2.9", "x");
    let page = browser.post("/admin/settings", &unusable).await;
    page_refused(&page, 409, STALE);
    // The same page sent twice did what it says already.
    let twice = form(&browser, "&exempt_ips=192.0.2.2").await;
    for _ in 0..2 {
        went_to(&browser.post("/admin/settings", &twice).await, SAVED);
    }
    let unsaid = old.replace("&loaded=", "&other=");
    page_refused(&browser.post("/admin/settings", &unsaid).await, 409, STALE);
    let kept = r#"["192.0.2.2"]"#;
    assert_eq!(stored(&server, "exempt_ips").await, kept);
    // What another page changes isn't in this form, so it is no reason to refuse.
    let now = form(&browser, "&exempt_ips=192.0.2.9").await;
    let perk = browser.post("/admin/premium/toggle", "feature=themes&value=0");
    assert_eq!(perk.await.status, 303);
    went_to(&browser.post("/admin/settings", &now).await, SAVED);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn of_two_pages_saved_at_once_one_counts() {
    let server = server("").await;
    let (one, two) = (Browser::admin(&server).await, Browser::admin(&server).await);
    let first = form(&one, "&exempt_ips=192.0.2.1").await;
    let second = form(&two, "&exempt_ips=192.0.2.2").await;
    let (first, second) = tokio::join!(
        one.post("/admin/settings", &first),
        two.post("/admin/settings", &second)
    );
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [303, 409]);
    server.stop().await.remove().await;
}

/// Each of these would shut everybody out, admins too, within a few ordinary requests.
#[tokio::test]
async fn no_limit_can_be_so_low_that_it_shuts_everybody_out() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let before = stored(&server, "site_settings").await;
    for low in [
        "rate_limit_per_minute=59",
        "flood_ban_per_minute=119",
        "auth_rate_limit_per_minute=4",
        "login_backoff_threshold=2",
        "login_backoff_account_threshold=4",
        "probe_ban_threshold=4",
        "strike_ban_threshold=2",
    ] {
        let (name, value) = low.split_once('=').expect("a name and a value");
        let least = value.parse::<i32>().expect("a number") + 1;
        let why = format!("{name}: the lowest value is {least}");
        page_refused(&save(&browser, &format!("&{low}")).await, 422, &why);
    }
    let why = "flood_ban_per_minute (600) must be above rate_limit_per_minute (600)";
    let equal = "&rate_limit_per_minute=600&flood_ban_per_minute=600";
    page_refused(&save(&browser, equal).await, 422, why);
    assert_eq!(stored(&server, "site_settings").await, before);
    server.stop().await.remove().await;
}

/// A value from before there was a least one stays until somebody changes it, and is no reason to
/// refuse the rest of the page.
#[tokio::test]
async fn a_stored_limit_below_the_least_one_stops_nothing() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let low = "UPDATE site_settings SET strike_ban_threshold = 1, rate_limit_per_minute = 600,
        flood_ban_per_minute = 500";
    server.schema.run(low).await;
    let page = text(&browser.get("/admin/settings").await);
    let field = r#"name="strike_ban_threshold" value="1" min="1" max="100""#;
    assert!(page.contains(field));
    let same = "&strike_ban_threshold=1&flood_ban_per_minute=500&exempt_ips=192.0.2.1";
    went_to(&save(&browser, same).await, SAVED);
    assert_eq!(stored(&server, "strike_ban_threshold").await, "1");
    assert_eq!(stored(&server, "exempt_ips").await, r#"["192.0.2.1"]"#);
    went_to(&save(&browser, "&strike_ban_threshold=3").await, SAVED);
    let back = save(&browser, "&strike_ban_threshold=1").await;
    assert_eq!(back.status, 422, "it isn't lowered again");
    server.stop().await.remove().await;
}

#[tokio::test]
async fn without_the_confirmation_nobody_waits_for_it() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let waiting = "SELECT count(*)::text FROM users WHERE NOT email_confirmed";
    assert_ne!(server.schema.lines(waiting).await, ["0"]);
    went_to(
        &save(&browser, "&email_confirmation_enabled=on").await,
        SAVED,
    );
    assert_ne!(server.schema.lines(waiting).await, ["0"]);
    went_to(&save(&browser, "").await, SAVED);
    assert_eq!(server.schema.lines(waiting).await, ["0"]);
    let passed = "SELECT id::text FROM users WHERE email_confirmation_bypassed ORDER BY id";
    assert_eq!(server.schema.lines(passed).await, ["5", "6"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_perk_is_switched_for_everyone() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let page = "/admin/premium/toggle";
    refused(
        &browser.post(page, "feature=wings&value=1").await,
        422,
        "Unknown premium feature",
    );
    assert_eq!(browser.post(page, "feature=themes").await.status, 422);
    went_to(
        &browser.post(page, "feature=themes&value=0").await,
        "/admin/premium",
    );
    assert_eq!(stored(&server, "premium_themes_enabled").await, "false");
    assert!(text(&browser.get("/admin/premium").await).contains("8/9 on"));
    went_to(
        &browser.post(page, "feature=themes&value=1").await,
        "/admin/premium",
    );
    assert_eq!(stored(&server, "premium_themes_enabled").await, "true");
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_chore_is_turned_off_and_spaced() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let (switch, space) = (
        "/admin/periodic-tasks/toggle",
        "/admin/periodic-tasks/interval",
    );
    let list = "/admin/periodic-tasks";
    refused(
        &browser.post(switch, "task_key=x&value=1").await,
        422,
        "Unknown periodic task",
    );
    refused(
        &browser.post(space, "task_key=x&minutes=5").await,
        422,
        "Unknown periodic task",
    );
    for minutes in ["0", "10081", "x"] {
        let form = format!("task_key=title_gc&minutes={minutes}");
        assert_eq!(browser.post(space, &form).await.status, 422, "{minutes}");
    }
    went_to(
        &browser.post(space, "task_key=title_gc&minutes=10080").await,
        list,
    );
    went_to(
        &browser.post(switch, "task_key=title_gc&value=0").await,
        list,
    );
    let set = "SELECT enabled || ' ' || interval_minutes FROM periodic_task_runs
        WHERE task_key = 'title_gc'";
    assert_eq!(server.schema.lines(set).await, ["false 10080"]);
    let shown = browser.get(list).await;
    assert!(text(&shown).contains("Disabled") && header(&shown, "location").is_empty());
    server.stop().await.remove().await;
}
