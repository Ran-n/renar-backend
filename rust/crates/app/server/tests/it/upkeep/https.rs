/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.393983
+ Revised: 	2026/12/27 18:12:53.503982
*/

//! HTTPS with a certificate made for the test.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use renar_server::{Certificate, listen, serve};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
use tokio_rustls::rustls::{ClientConfig, RootCertStore};

use super::bench::Bench;
use crate::around::nobody;

const HOST: &str = "api.renar.app";
const LONGEST: Duration = Duration::from_secs(20);
const REQUEST: &[u8] = b"GET /health HTTP/1.1\r\nHost: api.renar.app\r\nConnection: close\r\n\r\n";

/// The folder a server is started in.
struct Root(PathBuf);

impl Root {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("renar_tls_{name}_{}", std::process::id()));
        std::fs::create_dir_all(live(&root)).expect("a folder");
        Self(root)
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(live(&self.0).join(file), text).expect("a file");
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}

fn live(root: &Path) -> PathBuf {
    root.join("certs/certbot-config/live").join(HOST)
}

/// Someone who trusts this certificate only.
#[expect(
    deprecated,
    reason = "it only warns that ring has no post-quantum keys; the other choice needs a C toolchain"
)]
fn client(certificate: CertificateDer<'static>) -> TlsConnector {
    let mut roots = RootCertStore::empty();
    roots.add(certificate).expect("a certificate");
    let settings = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(settings))
}

async fn ask(address: SocketAddr, client: &TlsConnector) -> String {
    let caller = TcpStream::connect(address).await.expect("a connection");
    let host = ServerName::try_from(HOST).expect("a name");
    let mut caller = client.connect(host, caller).await.expect("they agree");
    caller.write_all(REQUEST).await.expect("it is sent");
    let mut answer = String::new();
    caller.read_to_string(&mut answer).await.expect("an answer");
    answer
}

#[tokio::test]
async fn it_speaks_https_only_and_a_silent_caller_holds_nobody_up() {
    let root = Root::new("good");
    let made = rcgen::generate_simple_self_signed([HOST.to_owned()]).expect("a certificate");
    root.write("fullchain.pem", &made.cert.pem());
    root.write("privkey.pem", &made.signing_key.serialize_pem());
    let bench = Bench::new(nobody(), "").await;
    let port = listen((Ipv4Addr::LOCALHOST, 0).into(), 100)
        .await
        .expect("a port");
    let address = port.local_addr().expect("its address");
    let certificate = Certificate::of(&root.0).expect("it is usable");
    let port = certificate.expect("it is there").guard(port);
    let (stop, stopped) = oneshot::channel::<()>();
    let stopped = async { drop(stopped.await) };
    let serving = tokio::spawn(serve(bench.app.clone(), (port, Vec::new()), stopped));

    let _silent = TcpStream::connect(address).await.expect("a connection");
    let client = client(made.cert.der().clone());
    let answer = tokio::time::timeout(LONGEST, ask(address, &client)).await;
    let answer = answer.expect("in time");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    let mut plain = TcpStream::connect(address).await.expect("a connection");
    plain.write_all(REQUEST).await.expect("it is sent");
    let mut told = Vec::new();
    // It hangs up, with or without a last word of its own.
    drop(tokio::time::timeout(LONGEST, plain.read_to_end(&mut told)).await);
    assert!(!told.starts_with(b"HTTP"), "it answered without encryption");
    stop.send(()).expect("it runs");
    serving.await.expect("it ends").expect("without a failure");
    bench.end().await;
}

#[test]
fn without_a_certificate_there_is_none_and_a_broken_one_is_refused() {
    let root = Root::new("bad");
    assert!(Certificate::of(&root.0).expect("no certificate").is_none());
    let made = rcgen::generate_simple_self_signed([HOST.to_owned()]).expect("a certificate");
    root.write("fullchain.pem", &made.cert.pem());
    let missing = |root: &Root| {
        Certificate::of(&root.0)
            .err()
            .expect("a refusal")
            .to_string()
    };
    assert!(missing(&root).contains("privkey.pem"), "{}", missing(&root));
    let other = rcgen::generate_simple_self_signed([HOST.to_owned()]).expect("a certificate");
    for key in ["not a key", &other.signing_key.serialize_pem()] {
        root.write("privkey.pem", key);
        let refused = Certificate::of(&root.0)
            .err()
            .expect("a refusal")
            .to_string();
        assert!(!refused.contains("PRIVATE"), "{refused}");
    }
    std::fs::remove_file(live(&root.0).join("fullchain.pem")).expect("it goes");
    assert!(
        missing(&root).contains("fullchain.pem"),
        "{}",
        missing(&root)
    );
}
