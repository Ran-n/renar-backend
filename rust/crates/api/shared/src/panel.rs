/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:49:05.840068
+ Revised: 	2026/12/25 20:57:16.453071
*/

//! What the server's layers and the panel both know of a panel session: its cookie, and whether a
//! request may send a large file.

use axum::http::header::{AUTHORIZATION, COOKIE, HeaderValue, SET_COOKIE};
use axum::response::Response;
use chrono::Utc;
use renar_model_auth::{
    PANEL_SESSION_S, PanelSession, PanelStage, read_panel_session, same_secret,
};

use crate::{App, Asked};

const NAME: &str = "renar_admin";

impl Asked {
    /// A cookie of the request. The last of two with one name wins.
    fn cookie(&self, name: &str) -> Option<String> {
        let sent = self.headers.get_all(COOKIE).iter();
        let sent = sent.filter_map(|value| value.to_str().ok());
        let pairs = sent.flat_map(|line| line.split(';'));
        let named = pairs.filter_map(|pair| pair.split_once('='));
        let mut values = named.filter(|(given, _)| given.trim() == name);
        let last = values.next_back().map(|(_, value)| value.trim().to_owned());
        last.filter(|value| !value.is_empty())
    }
}

impl App {
    /// The panel session of a request, as far as its signature and its times say. Whether the
    /// account still has its role, its password and its phone is for the panel to check.
    #[must_use]
    pub fn panel_session(&self, asked: &Asked) -> Option<PanelSession> {
        let token = asked.cookie(NAME)?;
        let read = read_panel_session(&token, self.settings.secret_key.expose(), Utc::now());
        // An expired one is nothing special.
        read.inspect_err(|error| tracing::debug!("an admin session is refused: {error}"))
            .ok()
    }

    /// Whether the request carries the token of the scripts that call the panel. Without one in
    /// the settings, none is right.
    #[must_use]
    pub fn has_api_token(&self, asked: &Asked) -> bool {
        let expected = self.settings.admin.api_token.expose();
        let header = asked.header(AUTHORIZATION).unwrap_or_default();
        let (scheme, token) = header.split_once(' ').unwrap_or((&header, ""));
        !expected.is_empty()
            && scheme.eq_ignore_ascii_case("bearer")
            && same_secret(token.trim(), expected)
    }

    /// Whether a request to the panel may bring a large file: known without asking the database.
    #[must_use]
    pub fn may_upload_to_panel(&self, asked: &Asked) -> bool {
        let is_full = |session: PanelSession| session.stage == PanelStage::Full;
        self.has_api_token(asked) || self.panel_session(asked).is_some_and(is_full)
    }

    /// Gives the browser a panel session.
    #[must_use]
    pub fn with_panel_cookie(
        &self,
        response: Response,
        (asked, token): (&Asked, &str),
    ) -> Response {
        let line = format!("{NAME}={token}; HttpOnly; Max-Age={PANEL_SESSION_S}");
        self.set_cookie(response, asked, &line)
    }

    /// Takes it away.
    #[must_use]
    pub fn without_panel_cookie(&self, response: Response, asked: &Asked) -> Response {
        let now = Utc::now().format("%a, %d %b %Y %H:%M:%S GMT");
        let line = format!("{NAME}=\"\"; expires={now}; HttpOnly; Max-Age=0");
        self.set_cookie(response, asked, &line)
    }

    /// Only the panel's own pages get it back, and only over the connection it was given on.
    fn set_cookie(&self, mut response: Response, asked: &Asked, line: &str) -> Response {
        let path = self.settings.admin.root();
        let secure = match self.request_scheme(asked).as_str() {
            "https" => "; Secure",
            _ => "",
        };
        let line = format!("{line}; Path={path}; SameSite=strict{secure}");
        if let Ok(line) = HeaderValue::from_str(&line) {
            response.headers_mut().append(SET_COOKIE, line);
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    use axum::http::{HeaderMap, Method, Uri};

    use super::*;

    #[test]
    fn a_cookie_is_found_among_others() {
        let read = |lines: &[&'static str]| {
            let mut headers = HeaderMap::new();
            for line in lines {
                headers.append(COOKIE, HeaderValue::from_static(line));
            }
            let socket = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
            Asked::new((Method::GET, &Uri::from_static("/"), headers), socket).cookie(NAME)
        };
        assert_eq!(
            read(&["a=1; renar_admin=x.y ; b=2"]).as_deref(),
            Some("x.y")
        );
        assert_eq!(
            read(&["renar_admin=x; renar_admin=y"]).as_deref(),
            Some("y")
        );
        assert_eq!(read(&["a=1", "renar_admin=z"]).as_deref(), Some("z"));
        assert_eq!(read(&["my_renar_admin=x; renar_admin="]), None);
    }
}
