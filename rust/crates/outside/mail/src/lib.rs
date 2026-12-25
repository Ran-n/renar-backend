/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.752108
+ Revised: 	2026/12/25 15:41:05.304974
*/

//! Sending e-mail. The server hands a letter to a [`Mailer`]; [`Brevo`] is the real one.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use renar_outside_http::{Client, Extras, Redirects};
use renar_platform_settings::Secret;
use serde_json::json;

const ADDRESS: &str = "https://api.brevo.com/v3/smtp/email";
const WAIT: Duration = Duration::from_secs(10);

/// Who a letter is from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sender {
    /// The name beside the address.
    pub name: String,
    /// The address.
    pub address: String,
}

/// An e-mail to one person.
#[derive(Clone, PartialEq, Eq)]
pub struct Letter {
    /// Who it is from.
    pub from: Sender,
    /// The address it goes to.
    pub to: String,
    /// The subject.
    pub subject: String,
    /// The text as a page.
    pub html: String,
    /// The text on its own.
    pub text: String,
}

/// What became of a letter. The names are those the database keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailStatus {
    /// The service took it.
    Sent,
    /// It didn't; the log says why.
    Failed,
    /// There is no key of a service to send it with.
    NotConfigured,
}

impl MailStatus {
    /// The name the database keeps.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Failed => "failed",
            Self::NotConfigured => "not_configured",
        }
    }
}

/// The end of a sending.
pub type Sending<'a> = Pin<Box<dyn Future<Output = MailStatus> + Send + 'a>>;

/// Sends letters. It never fails: every trouble is logged and told as a status.
pub trait Mailer: Send + Sync {
    /// Sends one.
    fn send(&self, letter: Letter) -> Sending<'_>;
}

/// The Brevo e-mail service.
pub struct Brevo {
    client: Client,
    address: String,
    key: Secret,
}

impl Brevo {
    /// The service at its own address.
    #[must_use]
    pub fn new(key: Secret) -> Self {
        Self::at(ADDRESS, key)
    }

    /// The service at another address.
    #[must_use]
    pub fn at(address: &str, key: Secret) -> Self {
        Self {
            client: Client::new(WAIT, Redirects::Given),
            address: address.to_owned(),
            key,
        }
    }

    /// The address a letter goes to is never logged: the caller knows whose it is.
    async fn deliver(&self, letter: Letter) -> MailStatus {
        let subject = &letter.subject;
        if self.key.is_empty() {
            tracing::info!("e-mail not sent, BREVO_API_KEY is empty: {subject}");
            return MailStatus::NotConfigured;
        }
        let body = json!({
            "sender": { "name": letter.from.name, "email": letter.from.address },
            "to": [{ "email": letter.to }],
            "subject": subject,
            "htmlContent": letter.html,
            "textContent": letter.text,
        });
        let extras = Extras {
            headers: &[("api-key", self.key.expose())],
            ..Extras::default()
        };
        match self.client.post_json(&self.address, &body, extras).await {
            Ok(answer) if answer.is_ok() => MailStatus::Sent,
            Ok(answer) => {
                // The body stays out: the service's error text can repeat the address.
                let status = answer.status;
                tracing::error!("Brevo refused the e-mail {subject:?}: HTTP {status}");
                MailStatus::Failed
            }
            Err(error) => {
                tracing::error!("the e-mail {subject:?} can't be sent through Brevo: {error}");
                MailStatus::Failed
            }
        }
    }
}

impl Mailer for Brevo {
    fn send(&self, letter: Letter) -> Sending<'_> {
        Box::pin(self.deliver(letter))
    }
}
