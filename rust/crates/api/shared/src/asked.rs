/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.880985
+ Revised: 	2026/12/28 04:43:51.550798
*/

//! A request, as the layers and the routes see it.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::header::{AsHeaderName, HOST};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use http_body_util::{BodyExt, LengthLimitError, Limited};
use percent_encoding::percent_decode;
use renar_model_guard::Origin;
use tokio::time::timeout;

use crate::places::Place;
use crate::{ApiError, App, Fields};

pub(crate) const TOO_LARGE: &str = "Request body too large";
/// How long a body that takes room from others may take to come in: 20 MB on a line of 1 Mbit/s.
const LONGEST_COMING_IN: Duration = Duration::from_mins(3);
const TOO_SLOW: ApiError = ApiError::Refused(
    StatusCode::REQUEST_TIMEOUT,
    "The upload took too long. Please try again on a faster connection.",
);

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

    /// The host name the request was sent to: lower-case, without port or brackets.
    #[must_use]
    pub fn host_name(&self) -> String {
        let host = self.host().to_lowercase();
        if let Some((address, _)) = host.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
            return address.to_owned();
        }
        let name = host.split_once(':').map_or(host.as_str(), |(name, _)| name);
        name.to_owned()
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
    /// The route's template.
    pub(crate) template: &'static str,
    /// Behind a lock only so that a route may lend the call to a helper that waits; it is never
    /// locked.
    pub(crate) body: Mutex<Body>,
    pub(crate) limit: usize,
    /// Its place among the long bodies in memory, if it has one.
    pub(crate) place: Option<Arc<Place>>,
}

/// `a=1&b=2`, percent-decoded. The last of two with one name wins.
fn pairs(query: &str) -> impl Iterator<Item = (String, String)> {
    let read = |part: &str| {
        let spaced = part.replace('+', " ");
        percent_decode(spaced.as_bytes())
            .decode_utf8_lossy()
            .into_owned()
    };
    let parts = query.split('&').filter(|part| !part.is_empty());
    parts.map(move |part| {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        (read(name), read(value))
    })
}

impl Call {
    /// The fields of the query.
    #[must_use]
    pub fn query(&self) -> Fields {
        Fields::of_texts(
            "query",
            pairs(self.asked.query.as_deref().unwrap_or_default()),
        )
    }

    /// The same, where these names may come more than once: each holds the list of its values.
    #[must_use]
    pub fn query_with_lists(&self, names: &[&str]) -> Fields {
        let query = self.asked.query.as_deref().unwrap_or_default();
        Fields::of_lists("query", (pairs(query), names))
    }

    /// The parts of the path that the route's template leaves open, by their names there.
    #[must_use]
    pub fn path(&self) -> Fields {
        let parts = self.asked.path.split('/').zip(self.template.split('/'));
        let open = parts.filter_map(|(part, wanted)| {
            let name = wanted.strip_prefix('{')?.strip_suffix('}')?;
            Some((name.to_owned(), part.to_owned()))
        });
        Fields::of_texts("path", open)
    }

    /// The whole body.
    ///
    /// # Errors
    ///
    /// When it is too long or too slow, or the caller hangs up.
    pub async fn body(&mut self) -> Result<Bytes, ApiError> {
        let body = std::mem::take(self.body.get_mut().unwrap_or_else(PoisonError::into_inner));
        let coming = Limited::new(body, self.limit).collect();
        let read = if self.place.is_some() {
            timeout(LONGEST_COMING_IN, coming)
                .await
                .map_err(|_| TOO_SLOW)?
        } else {
            coming.await
        };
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
