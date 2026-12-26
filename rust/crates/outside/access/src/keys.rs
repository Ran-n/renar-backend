/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:49:05.544954
+ Revised: 	2026/12/26 00:42:46.531667
*/

//! The keys Access signs with. They change every few weeks, so they are fetched, and kept for an hour.

use std::time::Duration;

use data_encoding::BASE64URL_NOPAD;
use renar_outside_http::{Client, Extras, Redirects};
use ring::signature::RsaPublicKeyComponents;
use serde_json::Value;
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::Denied;
use crate::token::Key;

const WAIT: Duration = Duration::from_secs(10);
const KEPT: Duration = Duration::from_hours(1);
/// A token that names a key nobody knows has them fetched again, but not more often than this: anyone can send one.
const COOLDOWN: Duration = Duration::from_secs(30);
/// After a failure nobody asks again for this long. The requests that wait meanwhile would each
/// ask in turn, and each be held for as long as the address takes to fail.
const REST: Duration = Duration::from_secs(10);

struct Named {
    id: String,
    /// What it is for: `sig`, or not said.
    is_for_signing: bool,
    modulus: Vec<u8>,
    exponent: Vec<u8>,
}

struct Fetched {
    keys: Vec<Named>,
    at: Instant,
}

struct Failed {
    why: Denied,
    at: Instant,
}

/// What came of asking for the keys.
#[derive(Default)]
struct Known {
    fetched: Option<Fetched>,
    failed: Option<Failed>,
}

/// See the module.
pub(crate) struct Keys {
    client: Client,
    address: String,
    /// Held while they are fetched, so requests that come together ask once.
    known: Mutex<Known>,
}

fn number(key: &Value, name: &str) -> Option<Vec<u8>> {
    let text = key.get(name)?.as_str()?;
    BASE64URL_NOPAD
        .decode(text.trim_end_matches('=').as_bytes())
        .ok()
        .filter(|number| !number.is_empty())
}

/// An RSA key; any other can't have signed a token that is let through.
fn read(key: &Value) -> Option<Named> {
    let text = |name: &str| key.get(name).and_then(Value::as_str);
    if text("kty") != Some("RSA") {
        return None;
    }
    Some(Named {
        id: text("kid").unwrap_or_default().to_owned(),
        is_for_signing: matches!(key.get("use"), None | Some(Value::Null))
            || text("use") == Some("sig"),
        modulus: number(key, "n")?,
        exponent: number(key, "e")?,
    })
}

impl Fetched {
    fn named(&self, id: Option<&str>) -> Option<Key> {
        let id = id.filter(|id| !id.is_empty())?;
        let key = self
            .keys
            .iter()
            .find(|key| key.is_for_signing && key.id == id)?;
        Some(RsaPublicKeyComponents {
            n: key.modulus.clone(),
            e: key.exponent.clone(),
        })
    }
}

impl Known {
    fn named(&self, id: Option<&str>) -> Option<Key> {
        self.fetched.as_ref()?.named(id)
    }
}

impl Keys {
    pub(crate) fn at(address: &str) -> Self {
        Self {
            client: Client::new(WAIT, Redirects::Given),
            address: address.to_owned(),
            known: Mutex::default(),
        }
    }

    /// The key of this name.
    pub(crate) async fn named(&self, id: Option<&str>) -> Result<Key, Denied> {
        let mut known = self.known.lock().await;
        let age = known.fetched.as_ref().map(|fetched| fetched.at.elapsed());
        if age.is_none_or(|age| age > KEPT) {
            self.renew(&mut known).await?;
        }
        if let Some(key) = known.named(id) {
            return Ok(key);
        }
        if age.is_some_and(|age| age >= COOLDOWN && age <= KEPT) {
            // A failure leaves the ones that are known.
            self.renew(&mut known).await?;
        }
        known.named(id).ok_or(Denied::Refused("bad signature"))
    }

    /// Fetches the keys, unless that failed a moment ago: then it still does.
    async fn renew(&self, known: &mut Known) -> Result<(), Denied> {
        let failed = known.failed.as_ref();
        if let Some(failed) = failed.filter(|failed| failed.at.elapsed() < REST) {
            return Err(failed.why.clone());
        }
        match self.fetch().await {
            Ok(fetched) => {
                *known = Known {
                    fetched: Some(fetched),
                    failed: None,
                };
                Ok(())
            }
            Err(why) => {
                known.failed = Some(Failed {
                    why: why.clone(),
                    at: Instant::now(),
                });
                Err(why)
            }
        }
    }

    async fn fetch(&self) -> Result<Fetched, Denied> {
        let asked = self.client.get(&self.address, Extras::default()).await;
        let reply = asked.map_err(|error| Denied::Unavailable(error.to_string()))?;
        if !reply.is_ok() {
            let status = reply.status;
            return Err(Denied::Unavailable(format!("it answered HTTP {status}")));
        }
        let set = reply
            .json()
            .ok_or(Denied::Broken("the keys' address gave no JSON"))?;
        if !set.is_object() {
            return Err(Denied::Refused("bad signature"));
        }
        let keys = set.get("keys").and_then(Value::as_array);
        let keys: Vec<Named> = keys.into_iter().flatten().filter_map(read).collect();
        if keys.is_empty() {
            return Err(Denied::Broken("the keys' address gave no key"));
        }
        Ok(Fetched {
            keys,
            at: Instant::now(),
        })
    }
}
