/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.503583
+ Revised: 	2026/12/25 15:40:59.965542
*/

//! The routes that say the server is there: its root, its health and its pictures.

mod images;

pub use images::images;

use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, HeaderValue};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use renar_api_shared::{Answer, Call, Route, json};
use serde::Serialize;

const FAVICON: &[u8] = include_bytes!("../../../../../src/renar_backend/static/favicon.ico");
/// The publisher's logo, for the panel.
const LOGO: &[u8] = include_bytes!("../../../../../src/renar_backend/static/breren-logo.svg");
/// They almost never change, and a browser would fetch them again and again.
const FOR_A_DAY: HeaderValue = HeaderValue::from_static("public, max-age=86400");

#[derive(Serialize)]
struct Root {
    status: &'static str,
    message: &'static str,
    version: &'static str,
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
}

/// The routes of this area.
#[must_use]
pub fn routes() -> Vec<Route> {
    vec![
        Route::new(Method::GET, "/", root),
        Route::new(Method::GET, "/breren-logo.svg", async |_| {
            Ok(picture("image/svg+xml", LOGO))
        }),
        Route::new(Method::GET, "/favicon.ico", async |_| {
            Ok(picture("image/x-icon", FAVICON))
        }),
        Route::new(Method::GET, "/health", async |_| {
            json(StatusCode::OK, &Health { status: "ok" })
        }),
    ]
}

/// Lets someone who types the server's address in a browser see that it is there.
async fn root(call: Call) -> Answer {
    let message = "Connection to Renar OK";
    json(
        StatusCode::OK,
        &Root {
            status: "ok",
            message,
            version: call.app.version,
        },
    )
}

fn picture(kind: &'static str, bytes: &'static [u8]) -> Response {
    let mut response = Response::new(bytes.into());
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    response.headers_mut().insert(CACHE_CONTROL, FOR_A_DAY);
    response
}
