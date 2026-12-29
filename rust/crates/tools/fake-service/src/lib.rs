/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:24.657456
+ Revised: 	2026/12/29 17:07:28.640637
*/

//! A stand-in for a service on the internet, on a port of this PC: it gives the answers a test
//! wrote and remembers what it was asked. The clients under test speak to it over real
//! connections, so nothing but their address differs from the real thing.

mod proxy;

use std::collections::HashMap;
use std::io;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

pub use proxy::FakeProxy;

/// A request it got.
#[derive(Debug, Clone)]
pub struct Received {
    /// `GET`, `POST`…
    pub method: Method,
    /// The path, as sent.
    pub path: String,
    /// The query.
    pub query: HashMap<String, String>,
    /// The headers.
    pub headers: HeaderMap,
    /// The body.
    pub body: Bytes,
}

impl Received {
    /// A value of the query, empty when it isn't there.
    #[must_use]
    pub fn asked(&self, name: &str) -> &str {
        self.query.get(name).map_or("", String::as_str)
    }

    /// A header, empty when it isn't there.
    #[must_use]
    pub fn header(&self, name: &str) -> &str {
        let value = self.headers.get(name);
        value.and_then(|value| value.to_str().ok()).unwrap_or("")
    }
}

/// An answer it gives.
#[derive(Debug, Clone)]
pub struct Canned {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Bytes,
    wait: Duration,
}

impl Canned {
    /// An answer with a body of one type.
    #[must_use]
    pub fn new(status: u16, kind: &str, body: impl Into<Bytes>) -> Self {
        Self {
            status,
            headers: vec![("content-type", kind.to_owned())],
            body: body.into(),
            wait: Duration::ZERO,
        }
    }

    /// An answer in JSON.
    #[must_use]
    pub fn json(status: u16, body: &Value) -> Self {
        Self::new(status, "application/json", body.to_string())
    }

    /// The same with one header more.
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    /// The same, only after a while.
    #[must_use]
    pub fn after(mut self, wait: Duration) -> Self {
        self.wait = wait;
        self
    }

    fn response(self) -> Response {
        let mut response = Response::new(Body::from(self.body));
        *response.status_mut() = StatusCode::from_u16(self.status).unwrap_or_default();
        for (name, value) in self.headers {
            if let Ok(value) = HeaderValue::from_str(&value) {
                response
                    .headers_mut()
                    .insert(HeaderName::from_static(name), value);
            }
        }
        response
    }
}

type Answers = dyn Fn(&Received) -> Canned + Send + Sync;

#[derive(Clone)]
struct Shared {
    answers: Arc<Answers>,
    received: Arc<Mutex<Vec<Received>>>,
}

fn locked(received: &Mutex<Vec<Received>>) -> MutexGuard<'_, Vec<Received>> {
    received.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn answer(State(shared): State<Shared>, request: Request) -> Response {
    let (head, body) = request.into_parts();
    let query = Query::try_from_uri(&head.uri).map(|Query(query)| query);
    let received = Received {
        method: head.method,
        path: head.uri.path().to_owned(),
        query: query.unwrap_or_default(),
        headers: head.headers,
        body: body
            .collect()
            .await
            .map(http_body_util::Collected::to_bytes)
            .unwrap_or_default(),
    };
    let canned = (shared.answers)(&received);
    locked(&shared.received).push(received);
    tokio::time::sleep(canned.wait).await;
    canned.response()
}

/// See the module. It ends when it is let go of.
pub struct FakeService {
    address: String,
    received: Arc<Mutex<Vec<Received>>>,
    serving: JoinHandle<io::Result<()>>,
}

impl FakeService {
    /// Starts one that answers by a function.
    ///
    /// # Errors
    ///
    /// When it gets no port.
    pub async fn start(
        answers: impl Fn(&Received) -> Canned + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let address = format!("http://{}", port.local_addr()?);
        let shared = Shared {
            answers: Arc::new(answers),
            received: Arc::default(),
        };
        let received = Arc::clone(&shared.received);
        let router = Router::new().fallback(answer).with_state(shared);
        let serving = tokio::spawn(async move { axum::serve(port, router).await });
        Ok(Self {
            address,
            received,
            serving,
        })
    }

    /// Where it is: `http://127.0.0.1:…`, without a `/` at the end.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Takes what it was asked so far.
    #[must_use]
    pub fn received(&self) -> Vec<Received> {
        std::mem::take(&mut locked(&self.received))
    }
}

impl Drop for FakeService {
    fn drop(&mut self) {
        self.serving.abort();
    }
}
