/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.624826
+ Revised: 	2026/12/29 17:07:26.088471
*/

//! Asking other servers: one client a service, whose failures can be logged. An address is never
//! part of a failure's text, because some carry a key.
//!
//! The environment's proxy settings (`HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`) are kept to, but by a client
//! that has a proxy of its own ([`Client::through`]).

mod cache;
mod patience;
mod picture;
mod pieces;

use std::sync::Once;
use std::time::Duration;

pub use bytes::Bytes;
use bytes::BytesMut;
use reqwest::redirect::Policy;
use reqwest::{Method, RequestBuilder, Response};
use serde::Serialize;
use serde_json::Value;

pub use cache::Cache;
pub use picture::{NoPicture, picture_of};
pub use pieces::NotTaken;

/// How many redirects are followed, where they are at all.
const REDIRECTS: usize = 20;
/// The largest answer in JSON. The longest one asked for, a thousand editions of a book, takes a
/// few megabytes.
pub const LARGEST_JSON: usize = 8_000_000;
/// The largest picture of a catalogue.
pub const LARGEST_PICTURE: usize = 6_000_000;
static CRYPTOGRAPHY: Once = Once::new();

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unanswered {
    /// There is no connection: the request never reached the service.
    #[error("{0}")]
    NotReached(String),
    /// No answer came in time, or half of one.
    #[error("{0}")]
    CutOff(String),
    /// It is larger than what was asked for can be. The rest of it wasn't read.
    #[error("its answer is over {0} bytes")]
    TooLarge(usize),
}

impl From<reqwest::Error> for Unanswered {
    fn from(error: reqwest::Error) -> Self {
        let error = error.without_url();
        let cause = std::error::Error::source(&error).map(|cause| format!(": {cause}"));
        let text = format!("{error}{}", cause.unwrap_or_default());
        if error.is_connect() {
            Self::NotReached(text)
        } else {
            Self::CutOff(text)
        }
    }
}

/// Why a proxy can't be used. It doesn't say which: its address may hold a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BadProxy {
    /// It is of another kind.
    #[error("it must begin with socks5h://, so that the proxy resolves the names too")]
    Kind,
    /// It is no address.
    #[error("it isn't the address of a proxy")]
    Address,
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
pub struct Client {
    inner: reqwest::Client,
    /// The largest body it takes.
    most: usize,
}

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
        Self::built(reqwest::Client::builder().timeout(wait).redirect(policy))
    }

    /// A client for a server on this same computer, asked at `127.0.0.1`. No proxy is used, and
    /// any certificate is taken: the server's is for its public name.
    ///
    /// # Panics
    ///
    /// As [`Client::new`].
    #[must_use]
    pub fn of_this_computer(wait: Duration) -> Self {
        CRYPTOGRAPHY.call_once(choose_cryptography);
        let builder = reqwest::Client::builder().timeout(wait).no_proxy();
        let builder = builder.redirect(Policy::none());
        Self::built(builder.tls_danger_accept_invalid_certs(true))
    }

    /// A client that asks everything through a SOCKS5 proxy, which also resolves the names. Whatever the
    /// environment says, it never connects directly: with no proxy there is no answer. Redirects are given
    /// as they are.
    ///
    /// # Errors
    ///
    /// When it isn't such a proxy.
    ///
    /// # Panics
    ///
    /// As [`Client::new`].
    pub fn through(proxy: &str, wait: Duration) -> Result<Self, BadProxy> {
        if !proxy.starts_with("socks5h://") {
            return Err(BadProxy::Kind);
        }
        let proxy = reqwest::Proxy::all(proxy).map_err(|_| BadProxy::Address)?;
        CRYPTOGRAPHY.call_once(choose_cryptography);
        let builder = reqwest::Client::builder().timeout(wait).no_proxy();
        let builder = builder.proxy(proxy).redirect(Policy::none());
        Ok(Self::built(builder))
    }

    fn built(builder: reqwest::ClientBuilder) -> Self {
        Self {
            inner: builder
                .build()
                .expect("the system can make TLS connections"),
            most: LARGEST_JSON,
        }
    }

    /// The same for answers of at most so many bytes.
    #[must_use]
    pub const fn at_most(mut self, most: usize) -> Self {
        self.most = most;
        self
    }

    /// `GET`.
    ///
    /// # Errors
    ///
    /// When nothing answers; a refusal is an answer.
    pub async fn get(&self, address: &str, extras: Extras<'_>) -> Result<Reply, Unanswered> {
        self.answered(self.asking(Method::GET, address, extras))
            .await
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
    ) -> Result<Reply, Unanswered> {
        let request = self.asking(Method::POST, address, extras).json(body);
        self.answered(request).await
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
    ) -> Result<Reply, Unanswered> {
        let request = self.asking(Method::POST, address, Extras::default());
        self.answered(request.form(form)).await
    }

    fn asking(&self, method: Method, address: &str, extras: Extras<'_>) -> RequestBuilder {
        let mut request = self.inner.request(method, address);
        if !extras.query.is_empty() {
            request = request.query(extras.query);
        }
        for (name, value) in extras.headers {
            request = request.header(*name, *value);
        }
        request
    }

    async fn answered(&self, request: RequestBuilder) -> Result<Reply, Unanswered> {
        let answer = request.send().await?;
        let retry_after = answer.headers().get("retry-after");
        let retry_after = retry_after.and_then(|value| value.to_str().ok().map(str::to_owned));
        Ok(Reply {
            status: answer.status().as_u16(),
            retry_after,
            body: self.body(answer).await?,
        })
    }

    /// Reads no more than the most it may be: a body that keeps coming can't fill the memory.
    async fn body(&self, mut answer: Response) -> Result<Bytes, Unanswered> {
        let mut body = BytesMut::new();
        while let Some(piece) = answer.chunk().await? {
            body.extend_from_slice(&piece);
            if body.len() > self.most {
                return Err(Unanswered::TooLarge(self.most));
            }
        }
        Ok(body.freeze())
    }
}
