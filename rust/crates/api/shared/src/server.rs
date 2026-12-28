/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.202183
+ Revised: 	2026/12/28 04:43:52.812045
*/

//! A request's way through the server, from the outside in:
//!
//! 1. a crash becomes a bare 500 (and so does a panic);
//! 2. other origins: preflights are answered, and every answer but the panel's says who may read
//!    it. A preflight isn't counted: a browser sends one before each request that is;
//! 3. the security headers;
//! 4. the guard: bans, bait and limits;
//! 5. a change asked for by another site's page is refused;
//! 6. Cloudflare Access, before the panel;
//! 7. the count of calls;
//! 8. the route is found;
//! 9. its limit on bodies;
//! 10. the route answers.

use std::net::SocketAddr;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::http::header::{ALLOW, HeaderValue, LOCATION};
use axum::response::Response;
use futures_util::FutureExt;
use http_body::Body as _;

use crate::answer::{detail, not_found, plain};
use crate::body_limit::allowed;
use crate::failure::Crashed;
use crate::headers::protect;
use crate::origin::foreign_origin;
use crate::routes::{Found, Route, quoted};
use crate::unread::read_to_the_end;
use crate::{ApiError, App, Asked, Call, Routes, access, cors};

/// The server: its parts and its routes.
pub struct Server {
    app: App,
    routes: Routes,
}

impl Server {
    /// Puts them together.
    #[must_use]
    pub fn new(app: App, routes: Routes) -> Self {
        let routes = routes.with_panel_at(app.settings.admin.root());
        Self { app, routes }
    }

    /// Answers a request that came through `socket`.
    pub async fn answer(&self, socket: SocketAddr, request: Request) -> Response {
        let (parts, body) = request.into_parts();
        let asked = Arc::new(Asked::new(
            (parts.method, &parts.uri, parts.headers),
            socket,
        ));
        let answered = self.shared(&asked, read_to_the_end(body)).await;
        let response = answered.unwrap_or_else(|Crashed| {
            let status = StatusCode::INTERNAL_SERVER_ERROR;
            plain(status, "text/plain; charset=utf-8", "Internal Server Error")
        });
        access::log(&asked, response.status());
        response
    }

    async fn shared(&self, asked: &Arc<Asked>, body: Body) -> Result<Response, Crashed> {
        if let Some(mut answer) = cors::preflight(&self.app, asked) {
            protect(&self.app, &asked.path, &mut answer);
            return Ok(answer);
        }
        let mut response = self.protected(asked, body).await?;
        cors::share(&self.app, asked, &mut response);
        Ok(response)
    }

    async fn protected(&self, asked: &Arc<Asked>, body: Body) -> Result<Response, Crashed> {
        let ip = self.app.client_ip(asked);
        let exempt = self.app.site().exempt_ips.contains(&ip);
        let mut response = if exempt || !self.app.settings.abuse_guard_enabled {
            self.dispatched(asked, body).await?
        } else {
            self.guarded(asked, (&ip, body)).await?
        };
        protect(&self.app, &asked.path, &mut response);
        Ok(response)
    }

    async fn guarded(
        &self,
        asked: &Arc<Asked>,
        (ip, body): (&str, Body),
    ) -> Result<Response, Crashed> {
        if let Some(refusal) = self.app.turned_away(asked, ip).await {
            return Ok(refusal);
        }
        let response = self.dispatched(asked, body).await?;
        // Only paths no route has count: a deleted title or an old link is no scanner's walk, and
        // neither is an old app asking for a route that is gone while signed in.
        let is_probe = response.status() == StatusCode::NOT_FOUND
            && !self.routes.knows(&asked.path)
            && self.app.token_user(asked).is_none();
        if is_probe {
            self.app.note_probe(asked, ip).await;
        }
        Ok(response)
    }

    async fn dispatched(&self, asked: &Arc<Asked>, body: Body) -> Result<Response, Crashed> {
        if let Some(refusal) = foreign_origin(&self.app, asked) {
            return Ok(refusal);
        }
        if let Some(refusal) = self.app.stopped_at_gate(asked).await? {
            return Ok(refusal);
        }
        match self.routes.find(asked) {
            Found::Route(route) => {
                let allowed = match allowed(&self.app, (asked, body.size_hint()), route).await {
                    Ok(allowed) => allowed,
                    Err(refusal) => return self.refused(asked, route, refusal),
                };
                let asked = Arc::clone(asked);
                self.run(
                    route,
                    Call {
                        app: self.app.clone(),
                        asked,
                        template: route.template,
                        body: Mutex::new(body),
                        limit: allowed.limit,
                        place: allowed.place,
                    },
                )
                .await
            }
            Found::OtherMethod(route) => {
                self.app.count_call(asked, route.template);
                Ok(wrong_method(route))
            }
            Found::Slash(path) => Ok(redirect(asked, &path)),
            Found::Nothing => Ok(not_found()),
        }
    }

    async fn run(&self, route: &Route, call: Call) -> Result<Response, Crashed> {
        let asked = Arc::clone(&call.asked);
        let ran = AssertUnwindSafe((route.run)(call)).catch_unwind().await;
        let answer = ran.unwrap_or_else(|_| Err(ApiError::Crash("it panicked".to_owned())));
        let response = match answer {
            Ok(response) => response,
            Err(error) => self.refused(&asked, route, error)?,
        };
        self.app.count_call(&asked, route.template);
        Ok(response)
    }

    fn refused(&self, asked: &Asked, route: &Route, error: ApiError) -> Result<Response, Crashed> {
        if let ApiError::Database(failure) = &error {
            self.app.database.heal(failure);
        }
        error.answer(asked, route.template)
    }
}

fn wrong_method(route: &Route) -> Response {
    let mut response = detail(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
    if let Ok(method) = HeaderValue::from_str(route.method.as_str()) {
        response.headers_mut().insert(ALLOW, method);
    }
    response
}

fn redirect(asked: &Asked, path: &str) -> Response {
    let query = asked
        .query
        .as_ref()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let address = format!("{}://{}{path}{query}", asked.scheme, asked.host());
    let Ok(address) = HeaderValue::from_str(&quoted(&address)) else {
        return not_found();
    };
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::TEMPORARY_REDIRECT;
    response.headers_mut().insert(LOCATION, address);
    response
}
