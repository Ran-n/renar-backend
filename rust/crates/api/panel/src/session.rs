/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:58.964243
+ Revised: 	2026/12/28 15:01:06.282598
*/

//! Who a request to the panel comes from.

use axum::http::StatusCode;
use axum::response::Response;
use renar_api_account::Seen;
use renar_api_shared::{ApiError, App, Asked};
use renar_model_auth::{
    PanelSession, PanelStage, issue_panel_session, panel_fingerprint, same_secret,
};
use renar_platform_database::Work;
use renar_platform_database::panel::{Holder, PanelRole};

const NOT_CONFIGURED: &str = "Admin panel not configured: grant an account a role with `sudo renar admin-grant <username> admin`";

/// Who is signed in.
#[derive(Debug, Clone)]
pub struct Admin {
    /// The account's id.
    pub user_id: i32,
    /// Its name.
    pub username: String,
    /// What it may do.
    pub role: PanelRole,
    /// How far the sign-in got.
    pub stage: PanelStage,
    /// The paired phone that signed in, if one did.
    pub phone_id: Option<i32>,
    /// The hash of the password the session depends on.
    password_hash: String,
    /// The version of the authenticator the session depends on.
    pub version: i32,
    /// What the session was opened with ([`fingerprint`]).
    pub fingerprint: String,
}

impl Admin {
    /// The account as this request found it.
    pub fn seen(&self) -> Seen<'_> {
        Seen {
            id: self.user_id,
            password_hash: &self.password_hash,
        }
    }

    /// Whether a password and a code opened the session. A phone's own key opens everything too,
    /// but doesn't prove that the owner is there.
    pub const fn is_strong(&self) -> bool {
        self.phone_id.is_none()
    }
}

/// How a session begins.
#[derive(Debug, Clone, Copy)]
pub struct Opening {
    /// How far the sign-in got.
    pub stage: PanelStage,
    /// The paired phone that signs in, if one does.
    pub phone_id: Option<i32>,
}

impl Opening {
    /// A sign-in with a password that got this far.
    pub const fn at(stage: PanelStage) -> Self {
        let phone_id = None;
        Self { stage, phone_id }
    }
}

/// What stands for the account's password, role and authenticator as they are: another one of any
/// of them gives another fingerprint, and ends what was made under this one.
pub fn fingerprint(app: &App, holder: &Holder) -> String {
    let parts = (holder.version, holder.password_hash.as_str());
    panel_fingerprint(holder.role.name(), parts, app.settings.secret_key.expose())
}

/// Gives the browser a session of the account.
pub fn opened(
    app: &App,
    (asked, response): (&Asked, Response),
    (holder, opening): (&Holder, Opening),
) -> Response {
    let session = PanelSession {
        user_id: holder.user_id,
        stage: opening.stage,
        device_id: opening.phone_id,
        fingerprint: fingerprint(app, holder),
    };
    let key = app.settings.secret_key.expose();
    let token = issue_panel_session(&session, key, chrono::Utc::now());
    app.with_panel_cookie(response, (asked, &token))
}

/// Who the session of a request belongs to, however far its sign-in got. Asked anew each time, so
/// a role taken away, a new password or a removed phone ends it at once.
pub async fn any_session(
    app: &App,
    work: &mut Work,
    asked: &Asked,
) -> Result<Option<Admin>, ApiError> {
    let Some(session) = app.panel_session(asked) else {
        return Ok(None);
    };
    let id = session.user_id;
    let holder = work.holder(id).await?.filter(|holder| holder.may_sign_in);
    let Some(holder) = holder else {
        return Ok(None);
    };
    if !same_secret(&session.fingerprint, &fingerprint(app, &holder)) {
        tracing::debug!(
            "a session of admin {id} ended: its role, authenticator or password changed"
        );
        return Ok(None);
    }
    if let Some(phone_id) = session.device_id
        && !work.owns_phone(id, phone_id).await?
    {
        tracing::debug!("a session of admin {id} ended: its phone {phone_id} was removed");
        return Ok(None);
    }
    Ok(Some(Admin {
        user_id: id,
        username: holder.username,
        role: holder.role,
        stage: session.stage,
        phone_id: session.device_id,
        password_hash: holder.password_hash,
        version: holder.version,
        fingerprint: session.fingerprint,
    }))
}

/// Who is signed in all the way.
pub async fn full_session(
    app: &App,
    work: &mut Work,
    asked: &Asked,
) -> Result<Option<Admin>, ApiError> {
    let admin = any_session(app, work, asked).await?;
    Ok(admin.filter(|admin| admin.stage == PanelStage::Full))
}

/// Refuses everything while no account has a role.
pub async fn require_configured(work: &mut Work) -> Result<(), ApiError> {
    if work.has_role_holders().await? {
        return Ok(());
    }
    let status = StatusCode::SERVICE_UNAVAILABLE;
    Err(ApiError::Refused(status, NOT_CONFIGURED))
}
