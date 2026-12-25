/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:39:39.059855
+ Revised: 	2026/12/25 20:36:56.548163
*/

//! HTTPS, when the certificate is there. `certbot` keeps it in `certs` beside the server and
//! restarts the server when it renews it, so it is read once.

use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::serve::Listener;
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::pki_types::pem::{Error as PemError, PemObject};
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::rustls::{self, ServerConfig, crypto::CryptoProvider, crypto::ring};
use tokio_rustls::server::TlsStream;

use crate::port::Port;
use crate::stalled::Steady;

/// Where `certbot` leaves the certificate, from the folder the server is started in.
const FOLDER: &str = "certs/certbot-config/live/api.renar.app";
/// The longest a caller may take to agree on the encryption.
const HANDSHAKE: Duration = Duration::from_mins(1);

/// The certificate is there and can't be used. The server doesn't start then: without
/// encryption the apps would send passwords in the open.
#[derive(Debug, thiserror::Error)]
pub enum CertificateError {
    /// A file can't be read.
    #[error("the certificate file {0} can't be read: {1}")]
    File(PathBuf, #[source] PemError),
    /// One of the two files is missing, or the disk doesn't say whether it is.
    #[error("{0} belongs with the other certificate file and can't be found: {1}")]
    Missing(PathBuf, #[source] io::Error),
    /// They were read and don't make a certificate with its key.
    #[error("the certificate in {0} can't be used: {1}")]
    Unusable(PathBuf, #[source] rustls::Error),
}

/// A certificate with its key.
pub struct Certificate(TlsAcceptor);

#[expect(
    deprecated,
    reason = "it only warns that ring has no post-quantum keys; the other choice needs a C toolchain"
)]
fn cryptography() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

fn read(folder: &Path) -> Result<ServerConfig, CertificateError> {
    let wrong = |file: PathBuf| |error| CertificateError::File(file, error);
    let (chain_file, key_file) = files(folder);
    let chain = CertificateDer::pem_file_iter(&chain_file)
        .and_then(Iterator::collect)
        .map_err(wrong(chain_file))?;
    let key = PrivateKeyDer::from_pem_file(&key_file).map_err(wrong(key_file))?;
    ServerConfig::builder_with_provider(cryptography())
        .with_safe_default_protocol_versions()
        .and_then(|settings| settings.with_no_client_auth().with_single_cert(chain, key))
        .map_err(|error| CertificateError::Unusable(folder.to_owned(), error))
}

fn files(folder: &Path) -> (PathBuf, PathBuf) {
    (folder.join("fullchain.pem"), folder.join("privkey.pem"))
}

impl Certificate {
    /// The certificate under `root`, the folder the server is started in. None when neither file
    /// is there, as on a developer's machine: the server speaks plain HTTP then.
    ///
    /// # Errors
    ///
    /// [`CertificateError`], when it is there and can't be used.
    pub fn of(root: &Path) -> Result<Option<Self>, CertificateError> {
        let folder = root.join(FOLDER);
        let (chain, key) = files(&folder);
        // Asked of the files themselves, which are links: one that leads nowhere is there.
        let found = [&chain, &key].map(std::fs::symlink_metadata);
        let is_absent = |file: &io::Result<_>| matches!(file, Err(error) if error.kind() == io::ErrorKind::NotFound);
        if found.iter().all(is_absent) {
            return Ok(None);
        }
        for (file, found) in [chain, key].into_iter().zip(found) {
            found.map_err(|error| CertificateError::Missing(file, error))?;
        }
        Ok(Some(Self(TlsAcceptor::from(Arc::new(read(&folder)?)))))
    }

    /// Has everything that goes through a port encrypted.
    #[must_use]
    pub fn guard(self, port: Port) -> Guarded {
        Guarded {
            port,
            acceptor: self.0,
            greeting: JoinSet::new(),
        }
    }
}

/// A port that speaks HTTPS only.
pub struct Guarded {
    port: Port,
    acceptor: TlsAcceptor,
    /// The callers it is agreeing on the encryption with, all at once: a slow one holds no other
    /// up. They end with the port.
    greeting: JoinSet<Option<(TlsStream<Steady>, SocketAddr)>>,
}

async fn greet(
    acceptor: TlsAcceptor,
    (caller, from): (Steady, SocketAddr),
) -> Option<(TlsStream<Steady>, SocketAddr)> {
    match tokio::time::timeout(HANDSHAKE, acceptor.accept(caller)).await {
        Ok(Ok(caller)) => Some((caller, from)),
        // Scanners and plain HTTP: every day, and nothing to do about it.
        Ok(Err(error)) => {
            tracing::debug!("{from} speaks no HTTPS: {error}");
            None
        }
        Err(_) => None,
    }
}

impl Listener for Guarded {
    type Io = TlsStream<Steady>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            tokio::select! {
                caller = Listener::accept(&mut self.port) => {
                    self.greeting.spawn(greet(self.acceptor.clone(), caller));
                }
                Some(greeted) = self.greeting.join_next() => {
                    if let Ok(Some(ready)) = greeted {
                        return ready;
                    }
                }
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.port.local_addr()
    }
}
