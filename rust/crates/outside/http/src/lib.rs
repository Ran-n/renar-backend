/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.624826
+ Revised: 	2026/12/25 15:41:05.153928
*/

//! Asking other servers: one client a service, whose failures can be logged. An address is never
//! part of a failure's text, because some carry a key.
//!
//! The environment's proxy settings (`HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`) are kept to.

use std::sync::Once;
use std::time::Duration;

pub use bytes::Bytes;
use reqwest::redirect::Policy;
use reqwest::{Method, RequestBuilder};
use serde::Serialize;
use serde_json::Value;

/// How many redirects are followed, where they are at all.
const REDIRECTS: usize = 20;
static CRYPTOGRAPHY: Once = Once::new();

/// Nothing answered: no connection, no answer in time, or half of one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Unreachable(pub String);

impl From<reqwest::Error> for Unreachable {
    fn from(error: reqwest::Error) -> Self {
        let error = error.without_url();
        let cause = std::error::Error::source(&error).map(|cause| format!(": {cause}"));
        Self(format!("{error}{}", cause.unwrap_or_default()))
    }
}

/// Whether an answer that points elsewhere is followed there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Redirects {
    /// It is.
    Followed,
    /// It is given as it is.
    Given,
}

/// An answer.
#[derive(Debug, Clone)]
pub struct Reply {
    /// Its status.
    pub status: u16,
    /// Its `Content-Type`, if any.
    pub content_type: Option<String>,
    /// Its `Retry-After`, if any.
    pub retry_after: Option<String>,
    /// Its body.
    pub body: Bytes,
}

impl Reply {
    /// Whether the status is a success.
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        self.status >= 200 && self.status < 300
    }

    /// The body's JSON, if it is some.
    #[must_use]
    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }
}

/// What to ask besides the address.
#[derive(Debug, Clone, Copy, Default)]
pub struct Extras<'a> {
    /// The query.
    pub query: &'a [(&'a str, &'a str)],
    /// The headers.
    pub headers: &'a [(&'static str, &'a str)],
}

/// A client whose connections are used again.
#[derive(Debug, Clone)]
pub struct Client(reqwest::Client);

/// Another part of the program may have chosen one, which is as good.
#[expect(
    deprecated,
    reason = "it only warns that ring has no post-quantum keys; the other choice needs a C toolchain"
)]
fn choose_cryptography() {
    drop(rustls::crypto::ring::default_provider().install_default());
}

impl Client {
    /// A client that waits this long for a whole answer.
    ///
    /// # Panics
    ///
    /// When the system has no source of trusted certificates or a broken proxy setting: nothing
    /// could be asked safely.
    #[must_use]
    pub fn new(wait: Duration, redirects: Redirects) -> Self {
        CRYPTOGRAPHY.call_once(choose_cryptography);
        let policy = match redirects {
            Redirects::Followed => Policy::limited(REDIRECTS),
            Redirects::Given => Policy::none(),
        };
        let built = reqwest::Client::builder()
            .timeout(wait)
            .redirect(policy)
            .build();
        Self(built.expect("the system can make TLS connections"))
    }

    /// `GET`.
    ///
    /// # Errors
    ///
    /// When nothing answers; a refusal is an answer.
    pub async fn get(&self, address: &str, extras: Extras<'_>) -> Result<Reply, Unreachable> {
        answered(self.asking(Method::GET, address, extras)).await
    }

    /// `POST` with a JSON body.
    ///
    /// # Errors
    ///
    /// When nothing answers.
    pub async fn post_json(
        &self,
        address: &str,
        body: &impl Serialize,
        extras: Extras<'_>,
    ) -> Result<Reply, Unreachable> {
        let request = self.asking(Method::POST, address, extras).json(body);
        answered(request).await
    }

    /// `POST` with a form.
    ///
    /// # Errors
    ///
    /// When nothing answers.
    pub async fn post_form(
        &self,
        address: &str,
        form: &[(&str, &str)],
    ) -> Result<Reply, Unreachable> {
        let request = self.asking(Method::POST, address, Extras::default());
        answered(request.form(form)).await
    }

    fn asking(&self, method: Method, address: &str, extras: Extras<'_>) -> RequestBuilder {
        let mut request = self.0.request(method, address);
        if !extras.query.is_empty() {
            request = request.query(extras.query);
        }
        for (name, value) in extras.headers {
            request = request.header(*name, *value);
        }
        request
    }
}

async fn answered(request: RequestBuilder) -> Result<Reply, Unreachable> {
    let answer = request.send().await?;
    let header = |name: &str| {
        let value = answer.headers().get(name)?;
        value.to_str().ok().map(str::to_owned)
    };
    let (content_type, retry_after) = (header("content-type"), header("retry-after"));
    Ok(Reply {
        status: answer.status().as_u16(),
        content_type,
        retry_after,
        body: answer.bytes().await?,
    })
}
