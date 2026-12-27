/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:58.521649
+ Revised: 	2026/12/27 23:59:17.803283
*/

//! How a request reaches a route of the panel: through the check of its role and its session.
//!
//! Only the steps of the sign-in are made with [`open`] and [`open_form`]; every other way to
//! make a route has the check, so none can lack it. The order is the Python server's: the form is read first, then comes the role, then the
//! session, and only then does the route look at what was sent.

use std::sync::Arc;

use axum::http::header::AUTHORIZATION;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use renar_api_shared::{ApiError, App, Asked, Call, Fields, Route, see_other};
use renar_platform_database::Work;
use renar_platform_database::panel::PanelRole;

use crate::acting::{Acting, Actor};
use crate::pages::{admins_only, session_expired};
use crate::roles::{acts_on_role_holder, may_open};
use crate::session::{Admin, full_session, require_configured};
use crate::stop::{Shown, Stop, answered};

const ROOT: &str = "/admin";
/// What the log calls a script with the API token.
const SCRIPT: &str = "api-token";

/// A request at a route of the panel.
pub struct Visit {
    /// The server's parts.
    pub app: App,
    /// The request.
    pub asked: Arc<Asked>,
    /// The same, for its path and its query.
    pub call: Call,
    /// The form it brings, empty when the route takes none.
    pub form: Fields,
}

/// Whether a route reads a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Brings {
    Nothing,
    Form,
}

impl Visit {
    async fn of(mut call: Call, brings: Brings) -> Result<Self, ApiError> {
        let form = match brings {
            Brings::Form => call.form().await?,
            Brings::Nothing => Fields::none(),
        };
        let (app, asked) = (call.app.clone(), Arc::clone(&call.asked));
        Ok(Self {
            app,
            asked,
            call,
            form,
        })
    }

    /// Where the panel is.
    pub fn root(&self) -> &str {
        self.app.settings.admin.root()
    }

    /// Sends the browser on to a page of the panel.
    pub fn go_to(&self, page: &str) -> Response {
        see_other(&format!("{}{page}", self.root()))
    }

    /// The admin as whoever does what this request asks for.
    pub fn acting<'a>(&'a self, admin: &'a Admin) -> Acting<'a> {
        Acting {
            app: &self.app,
            who: Actor {
                id: Some(admin.user_id),
                name: &admin.username,
            },
        }
    }

    /// The caller's address.
    pub fn ip(&self) -> String {
        self.app.client_ip(&self.asked)
    }
}

/// Text as part of a query, whatever is in it.
pub fn in_query(text: &str) -> String {
    const KEPT: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'_')
        .remove(b'.')
        .remove(b'-')
        .remove(b'~');
    utf8_percent_encode(text, KEPT).to_string()
}

/// The page of a request nobody is signed in for. A form isn't sent on to the sign-in: it would be
/// lost, and look done.
fn signed_out(visit: &Visit) -> Stop {
    let (asked, root) = (&visit.asked, visit.root());
    if asked.method != Method::GET && asked.method != Method::HEAD {
        return session_expired(root).map_or_else(|stop| stop, Stop::from);
    }
    let query = asked.query.as_deref().filter(|query| !query.is_empty());
    let back = query.map_or_else(
        || asked.path.clone(),
        |query| format!("{}?{query}", asked.path),
    );
    visit
        .go_to(&format!("/login?next={}", in_query(&back)))
        .into()
}

/// Who may go on, or the answer to who may not.
pub async fn admitted(visit: &Visit, (method, route): (&Method, &str)) -> Result<Admin, Stop> {
    let mut work = visit.app.database.begin().await?;
    let Some(admin) = full_session(&visit.app, &mut work, &visit.asked).await? else {
        require_configured(&mut work).await?;
        return Err(signed_out(visit));
    };
    check_role(visit, (&mut work, &admin), (method, route)).await?;
    Ok(admin)
}

async fn check_role(
    visit: &Visit,
    (work, admin): (&mut Work, &Admin),
    (method, route): (&Method, &str),
) -> Result<(), Stop> {
    if refused_by_role(work, admin, (&visit.call, method, route)).await? {
        let (id, role, path) = (admin.user_id, admin.role.name(), &visit.asked.path);
        tracing::warn!("admin {id} ({role}) refused: {method} {path}");
        return Err(admins_only(visit.root()).map_or_else(|stop| stop, Stop::from));
    }
    Ok(())
}

/// What the log calls whoever calls a route that scripts may call too: with the panel's API token, or
/// signed in as anywhere else. A token that is wrong is refused, whoever is signed in.
async fn known(visit: &Visit, (method, route): (&Method, &str)) -> Result<String, Stop> {
    let (app, asked) = (&visit.app, &visit.asked);
    if asked.header(AUTHORIZATION).unwrap_or_default().is_empty() {
        let admin = admitted(visit, (method, route)).await?;
        return Ok(admin.user_id.to_string());
    }
    let mut work = app.database.begin().await?;
    if let Some(admin) = full_session(app, &mut work, asked).await? {
        check_role(visit, (&mut work, &admin), (method, route)).await?;
    }
    if app.has_api_token(asked) {
        return Ok(SCRIPT.to_owned());
    }
    let path = &asked.path;
    tracing::warn!("admin API token rejected for {method} {path}");
    let why = "Invalid admin API token";
    Err(ApiError::Refused(StatusCode::UNAUTHORIZED, why).into())
}

async fn refused_by_role(
    work: &mut Work,
    admin: &Admin,
    (call, method, route): (&Call, &Method, &str),
) -> Result<bool, ApiError> {
    if admin.role == PanelRole::Admin {
        return Ok(false);
    }
    let acts = method != Method::GET;
    Ok(!may_open(admin.role, method, route) || (acts && acts_on_role_holder(work, call).await?))
}

fn guarded<F>(
    (method, template): (Method, &'static str),
    brings: Brings,
    run: fn(Visit, Admin) -> F,
) -> Route
where
    F: Future<Output = Shown> + Send + 'static,
{
    let route = template.strip_prefix(ROOT).unwrap_or(template);
    let sent = method.clone();
    Route::new(method, template, move |call| {
        let method = sent.clone();
        async move {
            let visit = Visit::of(call, brings).await?;
            let shown = match admitted(&visit, (&method, route)).await {
                Ok(admin) => run(visit, admin).await,
                Err(stop) => Err(stop),
            };
            answered(shown)
        }
    })
}

/// A page to read.
pub fn page<F>(template: &'static str, run: fn(Visit, Admin) -> F) -> Route
where
    F: Future<Output = Shown> + Send + 'static,
{
    guarded((Method::GET, template), Brings::Nothing, run)
}

/// Where a form is sent.
pub fn form<F>(template: &'static str, run: fn(Visit, Admin) -> F) -> Route
where
    F: Future<Output = Shown> + Send + 'static,
{
    guarded((Method::POST, template), Brings::Form, run)
}

/// Where a form without fields is sent: whatever comes with it isn't read.
pub fn button<F>(template: &'static str, run: fn(Visit, Admin) -> F) -> Route
where
    F: Future<Output = Shown> + Send + 'static,
{
    guarded((Method::POST, template), Brings::Nothing, run)
}

/// Where a script sends something too. The route itself reads what it brings, once it is known
/// who asks.
pub fn scripted<F>(template: &'static str, run: fn(Visit, String) -> F) -> Route
where
    F: Future<Output = Shown> + Send + 'static,
{
    let route = template.strip_prefix(ROOT).unwrap_or(template);
    Route::new(Method::POST, template, move |call| async move {
        let visit = Visit::of(call, Brings::Nothing).await?;
        let shown = match known(&visit, (&Method::POST, route)).await {
            Ok(who) => run(visit, who).await,
            Err(stop) => Err(stop),
        };
        answered(shown)
    })
}

/// A step of the sign-in, open to everyone.
pub fn open<F>(method: Method, template: &'static str, run: fn(Visit) -> F) -> Route
where
    F: Future<Output = Shown> + Send + 'static,
{
    unguarded((method, template), Brings::Nothing, run)
}

/// The same for one that is sent a form.
pub fn open_form<F>(template: &'static str, run: fn(Visit) -> F) -> Route
where
    F: Future<Output = Shown> + Send + 'static,
{
    unguarded((Method::POST, template), Brings::Form, run)
}

fn unguarded<F>(
    (method, template): (Method, &'static str),
    brings: Brings,
    run: fn(Visit) -> F,
) -> Route
where
    F: Future<Output = Shown> + Send + 'static,
{
    Route::new(method, template, move |call| async move {
        answered(run(Visit::of(call, brings).await?).await)
    })
}
