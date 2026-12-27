/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.535554
+ Revised: 	2026/12/27 05:44:20.175884
*/

//! The headers that tell a browser how little an answer may do.

use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, HeaderValue, REFERRER_POLICY,
    STRICT_TRANSPORT_SECURITY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::response::Response;

use crate::App;
use crate::answer::set;

const NOTHING: &str = "default-src 'none'; frame-ancestors 'none'";
/// The one answer people open in a tab: Firefox asks its policy before showing the tab's icon.
const ROOT: &str = "default-src 'none'; img-src 'self'; frame-ancestors 'none'";
const PANEL: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; \
    script-src 'self' 'unsafe-inline'; frame-ancestors 'none'";
/// The sign-up check, which the app shows inside its own page.
const WIDGET: &str = "default-src 'none'; style-src 'unsafe-inline'; \
    script-src 'unsafe-inline' https://challenges.cloudflare.com; \
    frame-src https://challenges.cloudflare.com; \
    connect-src 'self' https://challenges.cloudflare.com; frame-ancestors *";
const DELETION: &str = "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; \
    frame-ancestors 'none'";

/// A title's page for everyone, which other sites may be asked to show: its poster comes from this server, whatever
/// name the page was opened under.
const TITLE: &str =
    "default-src 'none'; img-src *; style-src 'unsafe-inline'; frame-ancestors 'none'";

/// Whether a path is the panel's.
pub(crate) fn is_admin(app: &App, path: &str) -> bool {
    let rest = path.strip_prefix(app.settings.admin.root());
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Keeps a proxy from rewriting the panel's pages: Cloudflare would hide every address in them.
fn forbid_rewrites(response: &mut Response) {
    let present = response
        .headers()
        .get(CACHE_CONTROL)
        .and_then(|value| value.to_str().ok());
    let present = present.unwrap_or_default();
    if present.contains("no-transform") {
        return;
    }
    let start = if present.is_empty() {
        String::new()
    } else {
        format!("{present}, ")
    };
    if let Ok(value) = HeaderValue::from_str(&format!("{start}no-transform")) {
        response.headers_mut().insert(CACHE_CONTROL, value);
    }
}

/// Adds them.
pub(crate) fn protect(app: &App, path: &str, response: &mut Response) {
    set(response, X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(
        response,
        STRICT_TRANSPORT_SECURITY,
        "max-age=31536000; includeSubDomains",
    );
    set(response, X_FRAME_OPTIONS, "DENY");
    // A page that posts a form to itself must send its Origin, which `no-referrer` hides.
    let (referrer, policy) = match path {
        _ if is_admin(app, path) => ("same-origin", PANEL),
        "/auth/account-deletion" => ("same-origin", DELETION),
        "/" => ("no-referrer", ROOT),
        _ if path.starts_with("/auth/turnstile-widget/") => ("no-referrer", WIDGET),
        _ if path.starts_with("/t/") => ("no-referrer", TITLE),
        _ => ("no-referrer", NOTHING),
    };
    set(response, REFERRER_POLICY, referrer);
    set(response, CONTENT_SECURITY_POLICY, policy);
    if policy == PANEL {
        forbid_rewrites(response);
    }
    if policy == WIDGET {
        response.headers_mut().remove(X_FRAME_OPTIONS);
    }
}
