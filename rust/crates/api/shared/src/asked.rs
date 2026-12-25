/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.880985
+ Revised: 	2026/12/25 14:35:49.880985
*/

//! A request, as the layers and the routes see it.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::http::header::{AsHeaderName, HOST};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use http_body_util::{BodyExt, LengthLimitError, Limited};
use percent_encoding::percent_decode;
use renar_model_guard::Origin;

use crate::{ApiError, App};

const TOO_LARGE: &str = "Request body too large";

/// A request without its body.
#[derive(Debug, Clone)]
pub struct Asked {
    /// `GET`, `POST`…
    pub method: Method,
    /// The path, percent-decoded.
    pub path: String,
    /// The query as sent, without its `?`.
    pub query: Option<String>,
    /// The headers.
    pub headers: HeaderMap,
    /// The caller's address as the web server sees it. The guard's idea of it is [`App::client_ip`].
    pub peer: String,
    /// The caller's port, 0 when a proxy spoke for it.
    pub port: u16,
    /// `http` or `https`, as the web server sees it.
    pub scheme: String,
}

impl Asked {
    pub(crate) fn new(
        (method, uri, headers): (Method, &Uri, HeaderMap),
        socket: SocketAddr,
    ) -> Self {
        let peer = socket.ip().to_canonical().to_string();
        let every = headers
            .get_all("x-forwarded-for")
            .iter()
            .map(|value| latin1(value.as_bytes()));
        let forwarded = every.collect::<Vec<_>>().join(", ");
        let proto = headers.get_all("x-forwarded-proto").iter().next_back();
        let proto = proto
            .map(|value| latin1(value.as_bytes()))
            .unwrap_or_default();
        let origin = Origin::new(&peer, &forwarded, &proto);
        let port = if origin.client == peer {
            socket.port()
        } else {
            0
        };
        Self {
            method,
            path: percent_decode(uri.path().as_bytes())
                .decode_utf8_lossy()
                .into_owned(),
            query: uri.query().map(str::to_owned),
            headers,
            peer: origin.client,
            port,
            scheme: origin.scheme,
        }
    }

    /// The first header of that name, its bytes read as Latin-1 like the Python server does.
    #[must_use]
    pub fn header(&self, name: impl AsHeaderName) -> Option<String> {
        self.headers.get(name).map(|value| latin1(value.as_bytes()))
    }

    pub(crate) fn host(&self) -> String {
        self.header(HOST).unwrap_or_default()
    }
}

/// Bytes as text, each its own character.
pub(crate) fn latin1(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

/// A request at its route.
pub struct Call {
    /// The server's parts.
    pub app: App,
    /// The request.
    pub asked: Arc<Asked>,
    pub(crate) body: Body,
    pub(crate) limit: usize,
}

impl Call {
    /// The whole body.
    ///
    /// # Errors
    ///
    /// When it is too long, or the caller hangs up.
    pub async fn body(&mut self) -> Result<Bytes, ApiError> {
        let body = std::mem::take(&mut self.body);
        let read = Limited::new(body, self.limit).collect().await;
        read.map(http_body_util::Collected::to_bytes)
            .map_err(|error| {
                if error.is::<LengthLimitError>() {
                    ApiError::Refused(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE)
                } else {
                    ApiError::Refused(StatusCode::BAD_REQUEST, crate::json::UNREADABLE)
                }
            })
    }
}
