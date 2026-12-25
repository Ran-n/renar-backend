/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:45:15.682360
+ Revised: 	2026/12/25 18:54:10.445840
*/

//! What the pages about the site's use count.

use super::browser::{Browser, server, text};

#[tokio::test]
async fn the_busiest_routes_are_shown_with_their_callers() {
    let used = "DELETE FROM endpoint_stats;
        INSERT INTO endpoint_stats (user_id, method, path, count, last_at)
            SELECT 1, 'GET', '/r' || n, n, now() FROM generate_series(1, 26) AS n;
        INSERT INTO endpoint_stats (user_id, method, path, count, last_at)
            VALUES (2, 'GET', '/r26', 30, now()), (NULL, 'GET', '/r26', 4, now())";
    let server = server(used).await;
    let browser = Browser::admin(&server).await;
    let shown = text(&browser.get("/admin/usage").await);
    let summary = "requests across 26 endpoints, the busiest 25 shown";
    assert!(shown.contains(summary), "{shown}");
    assert!(shown.contains(">/r26<") && !shown.contains(">/r1<"));
    let page = "/admin/usage/endpoint?method=GET&path=%2Fr26";
    let callers = text(&browser.get(page).await);
    assert!(callers.contains("60 requests &middot; 3 distinct callers"));
    let order = ["seed_full", "seed_plain", "anonymous"].map(|name| callers.find(name));
    assert!(order[0] < order[1] && order[1] < order[2]);
    let long = format!("/admin/usage/endpoint?method=GET&path={}", "a".repeat(201));
    assert_eq!(browser.get(&long).await.status, 422);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_library_is_counted_by_status_in_the_order_people_go_through_them() {
    let library = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
            SELECT n, 'film', 'T' || n, now(), now() FROM generate_series(1, 5) AS n;
        INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite,
                created_at, updated_at)
            SELECT 1, n, (ARRAY['dropped', 'paused', 'completed', 'watching',
                'want_to_watch'])[n]::watchstatus, 0, false, now(), now()
            FROM generate_series(1, 5) AS n";
    let server = server(library).await;
    let page = text(&Browser::admin(&server).await.get("/admin/users/1").await);
    let order = [
        "want_to_watch",
        "watching",
        "paused",
        "completed",
        "dropped",
    ];
    let places = order.map(|status| page.find(&format!("library?status={status}\"")));
    assert!(places.iter().all(Option::is_some) && places.is_sorted());
    server.stop().await.remove().await;
}
