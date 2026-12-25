/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.799454
+ Revised: 	2026/12/25 18:39:39.616089
*/

//! The admin panel's settings.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::{Env, Secret};

/// The names of the retired shared admin login: the server doesn't start while one is set.
const LEFTOVER_LOGIN: [&str; 4] = [
    "ADMIN_USERNAME",
    "ADMIN_PASSWORD_HASH",
    "ADMIN_PASSWORD",
    "ADMIN_TOTP_SECRET",
];

const SEALING_KEY_BYTES: usize = 32;

/// The admin panel's settings.
#[derive(Debug, Clone)]
pub struct Admin {
    /// Names of the retired shared login that are still set.
    pub leftover_login: Vec<&'static str>,
    /// The token of the scripts that call the panel's routes.
    pub api_token: Secret,
    /// The file with the key that seals authenticator secrets.
    pub key_file: PathBuf,
    /// Where the panel is, as given.
    pub path: String,
    /// Cloudflare Access's team domain, without scheme or slashes.
    pub access_team_domain: String,
    /// Cloudflare Access's audience tag.
    pub access_aud: String,
    /// The Access service token of the paired phones: its id.
    pub access_phone_client_id: Secret,
    /// The Access service token of the paired phones: its secret.
    pub access_phone_client_secret: Secret,
}

/// The key that seals authenticator secrets can't be used.
#[derive(Debug, thiserror::Error)]
pub enum SealingKeyError {
    /// Its file isn't there or can't be read.
    #[error("the admin key file {0} can't be read, restore it from its backup: {1}")]
    File(PathBuf, #[source] io::Error),
    /// Its file holds something else.
    #[error("the admin key file {0} holds {1} bytes, not {SEALING_KEY_BYTES}")]
    Length(PathBuf, usize),
}

impl SealingKeyError {
    /// Whether there is no file at all, as before the first secret is sealed.
    #[must_use]
    pub fn is_missing(&self) -> bool {
        matches!(self, Self::File(_, error) if error.kind() == io::ErrorKind::NotFound)
    }
}

impl Admin {
    /// Reads the key that seals authenticator secrets.
    ///
    /// # Errors
    ///
    /// When its file is missing or isn't one. A new key would open none of the secrets, so whether
    /// one may be made is the caller's to decide.
    pub fn sealing_key(&self) -> Result<Vec<u8>, SealingKeyError> {
        let file = || self.key_file.clone();
        let key = fs::read(&self.key_file).map_err(|error| SealingKeyError::File(file(), error))?;
        if key.len() == SEALING_KEY_BYTES {
            Ok(key)
        } else {
            Err(SealingKeyError::Length(file(), key.len()))
        }
    }

    /// Makes the key and its file, which only the server's user may read, in a folder that may not
    /// be there yet. When another process
    /// made one meanwhile, that one is given.
    ///
    /// # Errors
    ///
    /// When the file can't be written.
    pub fn make_sealing_key(&self) -> Result<Vec<u8>, SealingKeyError> {
        let key: [u8; SEALING_KEY_BYTES] = rand::random();
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let written = self
            .key_file
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| options.open(&self.key_file))
            .and_then(|mut file| file.write_all(&key));
        match written {
            Ok(()) => Ok(key.to_vec()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => self.sealing_key(),
            Err(error) => Err(SealingKeyError::File(self.key_file.clone(), error)),
        }
    }

    pub(crate) fn read(env: &mut Env, root: &Path) -> Self {
        let admin = Self {
            leftover_login: LEFTOVER_LOGIN
                .into_iter()
                .filter(|name| !env.text(name, "").is_empty())
                .collect(),
            api_token: env.secret("ADMIN_API_TOKEN", ""),
            key_file: root.join(env.text("ADMIN_KEY_FILE", "admin.key")),
            path: env.text("ADMIN_PATH", "/admin"),
            access_team_domain: bare_domain(&env.text("CF_ACCESS_TEAM_DOMAIN", "")),
            access_aud: env.text("CF_ACCESS_AUD", "").trim().to_owned(),
            access_phone_client_id: env.secret("CF_ACCESS_PHONE_CLIENT_ID", ""),
            access_phone_client_secret: env.secret("CF_ACCESS_PHONE_CLIENT_SECRET", ""),
        };
        if admin.access_team_domain.is_empty() != admin.access_aud.is_empty() {
            env.refuse(
                "CF_ACCESS_TEAM_DOMAIN and CF_ACCESS_AUD",
                "go together: set both or neither",
            );
        }
        if admin.access_phone_client_id.is_empty() != admin.access_phone_client_secret.is_empty() {
            let both = "CF_ACCESS_PHONE_CLIENT_ID and CF_ACCESS_PHONE_CLIENT_SECRET";
            env.refuse(both, "go together: set both or neither");
        }
        admin
    }

    /// The panel's path without a slash at its end.
    #[must_use]
    pub fn root(&self) -> &str {
        match self.path.trim_end_matches('/') {
            "" => "/admin",
            path => path,
        }
    }
}

/// The domain, also when it was pasted with its scheme or a slash.
fn bare_domain(value: &str) -> String {
    let value = value.trim();
    let value = value.strip_prefix("https://").unwrap_or(value);
    value
        .strip_prefix("http://")
        .unwrap_or(value)
        .trim_matches('/')
        .to_owned()
}
