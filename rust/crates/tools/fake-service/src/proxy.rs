/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:28:36.416711
+ Revised: 	2026/12/29 19:45:27.452269
*/

//! A stand-in for a SOCKS5 proxy, that takes names as a real one does and leads the ones it knows to
//! services of the same test.

use std::io;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

const VERSION: u8 = 5;
const NO_SECRET: u8 = 0;
/// An address given as a name, and not as numbers.
const A_NAME: u8 = 3;
/// "Host unreachable", and an address nobody reads.
const REFUSED: [u8; 10] = [VERSION, 4, 0, 1, 0, 0, 0, 0, 0, 0];
const REACHED: [u8; 10] = [VERSION, 0, 0, 1, 0, 0, 0, 0, 0, 0];

type Reached = Arc<Mutex<Vec<String>>>;

/// Where each name leads: `subtitles.test` to `http://127.0.0.1:…`.
type Leads = Arc<Vec<(String, String)>>;

/// See the module. It ends when it is let go of.
pub struct FakeProxy {
    address: String,
    reached: Reached,
    serving: JoinHandle<()>,
}

/// The name that is wanted. None when it is given as numbers: then somebody else resolved it.
async fn wanted(client: &mut TcpStream) -> io::Result<Option<String>> {
    let [_version, methods] = [client.read_u8().await?, client.read_u8().await?];
    client.read_exact(&mut vec![0; methods.into()]).await?;
    client.write_all(&[VERSION, NO_SECRET]).await?;
    let mut head = [0; 4];
    client.read_exact(&mut head).await?;
    if head[3] != A_NAME {
        return Ok(None);
    }
    let length = client.read_u8().await?;
    let mut name = vec![0; length.into()];
    client.read_exact(&mut name).await?;
    let _port = client.read_u16().await?;
    Ok(Some(String::from_utf8_lossy(&name).into_owned()))
}

fn note(reached: &Reached, name: String) {
    let mut reached = reached.lock().unwrap_or_else(PoisonError::into_inner);
    reached.push(name);
}

async fn lead(mut client: TcpStream, leads: Leads, reached: Reached) -> io::Result<()> {
    let name = wanted(&mut client).await?;
    let lead = leads
        .iter()
        .find(|(known, _)| Some(known) == name.as_ref())
        .map(|(_, address)| address.trim_start_matches("http://").to_owned());
    let name = name.unwrap_or_else(|| "an address in numbers".to_owned());
    note(&reached, name);
    let Some(address) = lead else {
        return client.write_all(&REFUSED).await;
    };
    let mut service = TcpStream::connect(address).await?;
    client.write_all(&REACHED).await?;
    copy_bidirectional(&mut client, &mut service).await?;
    Ok(())
}

impl FakeProxy {
    /// Starts one that leads each of these names to an address of this PC.
    ///
    /// # Errors
    ///
    /// When it gets no port.
    pub async fn start(leads: &[(&str, &str)]) -> io::Result<Self> {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let address = format!("socks5h://{}", port.local_addr()?);
        let leads = leads.iter();
        let leads = leads.map(|(name, to)| ((*name).to_owned(), (*to).to_owned()));
        let leads: Leads = Arc::new(leads.collect());
        let reached = Reached::default();
        let noted = Arc::clone(&reached);
        let serving = tokio::spawn(async move {
            let mut open = JoinSet::new();
            while let Ok((client, _)) = port.accept().await {
                open.spawn(lead(client, Arc::clone(&leads), Arc::clone(&noted)));
            }
        });
        Ok(Self {
            address,
            reached,
            serving,
        })
    }

    /// Where it is: `socks5h://127.0.0.1:…`.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Takes the names it was asked for so far, one a connection.
    #[must_use]
    pub fn reached(&self) -> Vec<String> {
        std::mem::take(&mut self.reached.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Drop for FakeProxy {
    fn drop(&mut self) {
        self.serving.abort();
    }
}
