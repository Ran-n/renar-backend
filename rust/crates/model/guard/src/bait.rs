/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.119906
+ Revised: 	2026/12/25 14:35:53.119906
*/

//! Paths only vulnerability scanners ask for. The server must never grow a real route there.

/// What `/robots.txt` answers. Crawlers that respect it go away; a scanner reading it for
/// "hidden" paths walks into the trap.
pub const ROBOTS_TXT: &str = "User-agent: *\nDisallow: /internal/\nDisallow: /\n";

const PATHS: [&str; 12] = [
    "/.env",
    "/.env.local",
    "/.env.production",
    "/.aws/credentials",
    "/.git/config",
    "/id_rsa",
    "/config.php",
    "/xmlrpc.php",
    "/wp-login.php",
    "/server-status",
    "/mcp",
    "/jsonrpc",
];
const PREFIXES: [&str; 8] = [
    "/wp-admin",
    "/wp-content",
    "/wp-includes",
    "/phpmyadmin",
    "/cgi-bin/",
    "/vendor/",
    "/.git/",
    "/internal/",
];

/// Whether asking for `path` gives a scanner away. The panel's usual place is bait too once the
/// panel is somewhere else (`admin_root`).
#[must_use]
pub fn is_honeypot(path: &str, admin_root: &str) -> bool {
    let moved_panel = admin_root != "/admin" && (path == "/admin" || path.starts_with("/admin/"));
    moved_panel || PATHS.contains(&path) || PREFIXES.iter().any(|start| path.starts_with(start))
}
