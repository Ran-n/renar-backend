/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.759820
+ Revised: 	2026/12/27 23:59:22.500814
*/

use renar_model_guard::{Origin, forwarded_client, is_honeypot, is_trusted_proxy};

fn client(peer: &str, forwarded: &str) -> String {
    Origin::new(peer, forwarded, "").client
}

#[test]
fn a_proxy_on_this_machine_says_who_asks() {
    let here = "127.0.0.1";
    assert_eq!(client(here, ""), here);
    assert_eq!(client(here, "203.0.113.1, 203.0.113.2"), "203.0.113.2");
    assert_eq!(client(here, "203.0.113.1, 127.0.0.1"), "203.0.113.1");
    assert_eq!(client(here, "127.0.0.1, 127.0.0.1:80"), here);
    assert_eq!(client(here, "203.0.113.1:4711"), "203.0.113.1");
    assert_eq!(client(here, "[2001:db8::1]:4711"), "2001:db8::1");
    assert_eq!(client(here, "[2001:db8::1]"), "2001:db8::1");
    assert_eq!(client(here, "[2001:db8::1]x"), "[2001:db8::1]x");
    assert_eq!(client(here, "2001:db8::1"), "2001:db8::1");
    assert_eq!(client(here, "not an address"), "not an address");
    assert_eq!(client(here, "203.0.113.1, "), here);
    assert_eq!(client("203.0.113.9", "203.0.113.1"), "203.0.113.9");
}

#[test]
fn a_proxy_on_this_machine_says_which_scheme() {
    let scheme = |peer, proto| Origin::new(peer, "", proto).scheme;
    assert_eq!(scheme("127.0.0.1", " https "), "https");
    assert_eq!(scheme("127.0.0.1", "HTTPS"), "http");
    assert_eq!(scheme("127.0.0.1", ""), "http");
    assert_eq!(scheme("203.0.113.9", "https"), "http");
}

#[test]
fn only_cloudflare_and_this_machine_are_trusted_proxies() {
    let trusted = [
        "127.0.0.1",
        "127.8.9.1",
        "::1",
        "::ffff:127.0.0.1",
        "2606:4700::1",
    ];
    assert!(trusted.into_iter().all(is_trusted_proxy));
    // The last address of one Cloudflare range, and the first one after it.
    let after = |last_two: [u8; 2]| format!("173.245.{}.{}", last_two[0], last_two[1]);
    assert!(is_trusted_proxy(&after([63, 255])));
    assert!(!is_trusted_proxy(&after([64, 0])));
    assert!(is_trusted_proxy("2a06:98c7:ffff::1") && !is_trusted_proxy("2a06:98c8::1"));
    assert!(
        !["203.0.113.9", "2001:db8::1", "unknown", ""]
            .into_iter()
            .any(is_trusted_proxy)
    );
}

#[test]
fn the_last_forwarded_address_counts_in_its_usual_form() {
    let long = "1".repeat(65);
    assert_eq!(
        forwarded_client("x, 203.0.113.1 ").as_deref(),
        Some("203.0.113.1")
    );
    assert_eq!(
        forwarded_client("2001:DB8:0::1").as_deref(),
        Some("2001:db8::1")
    );
    assert_eq!(
        forwarded_client("::ffff:203.0.113.1").as_deref(),
        Some("203.0.113.1")
    );
    for not_an_address in ["", "203.0.113.1,", "203.0.113.1:80", "x", &long] {
        assert_eq!(forwarded_client(not_an_address), None, "{not_an_address}");
    }
}

#[test]
fn bait_is_what_scanners_ask_for() {
    let bait = |path| is_honeypot(path, "/admin");
    assert!(bait("/.env") && bait("/wp-admin/x") && bait("/wp-administrator"));
    assert!(!bait("/.env/x") && !bait("/health") && !bait("/admin"));
    assert!(is_honeypot("/admin/x", "/panel") && !is_honeypot("/administrator", "/panel"));
}
