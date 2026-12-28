/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.944556
+ Revised: 	2026/12/28 11:39:54.198643
*/

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use renar_api_shared::{App, Outside};
use renar_platform_database::{Database, History};
use renar_platform_settings::{Env, Settings};
use renar_server::{listen, prepare, prepare_with, serve};
use renar_test_database::TestSchema;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

/// The key the recorded server signed with, see `scripts/throwaway.py`.
pub const KEY: &str = "a-made-up-signing-value-for-tests-only";
const SEED: &str = include_str!("../../../../../contract/seed.sql");
const LONGEST_WAIT: Duration = Duration::from_mins(1);
/// How often a new schema is tried.
const CONNECTING: usize = 5;

/// A server of the test's own, on a schema of its own.
pub struct Running {
    pub schema: TestSchema,
    pub address: SocketAddr,
    stop: oneshot::Sender<()>,
    serving: JoinHandle<std::io::Result<()>>,
    app: App,
    /// Where its files are, those of `media` among them.
    pub folder: PathBuf,
}

/// The settings of a test server, whose files are in `folder`.
pub fn settings(schema: &TestSchema, folder: &Path, more: &[(&str, &str)]) -> Settings {
    let address = schema.address();
    let given = [("DATABASE_URL", address.expose()), ("SECRET_KEY", KEY)];
    let given = given.iter().chain(more);
    let env = Env::of(given.map(|(name, value)| ((*name).to_owned(), (*value).to_owned())));
    let mut settings = Settings::read(env, folder).expect("settings");
    settings.database_limits.connect_s = 30; // a busy computer is slow to open one
    settings
}

/// An answer: its status, its headers in order of name, and its body.
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn read(bytes: &[u8]) -> Self {
        let middle = bytes
            .windows(4)
            .position(|four| four == b"\r\n\r\n")
            .expect("a head");
        let head = std::str::from_utf8(&bytes[..middle]).expect("a readable head");
        let (first, lines) = head.split_once("\r\n").expect("headers");
        let pair = |line: &str| {
            let (name, value) = line.split_once(": ").expect("a header");
            (name.to_ascii_lowercase(), value.to_owned())
        };
        let mut headers: Vec<_> = lines.split("\r\n").map(pair).collect();
        headers.retain(|(name, _)| !matches!(name.as_str(), "date" | "connection"));
        headers.sort();
        let status = first
            .split(' ')
            .nth(1)
            .and_then(|status| status.parse().ok());
        Self {
            status: status.expect("a status"),
            headers,
            body: bytes[middle + 4..].to_vec(),
        }
    }
}

/// A database with the recorded accounts, and a folder with the key, before a server has them.
struct Ground {
    schema: TestSchema,
    folder: PathBuf,
}

impl Ground {
    async fn new(first: &str) -> Self {
        let schema = TestSchema::new().await;
        let folder = std::env::temp_dir().join(schema.name());
        std::fs::create_dir_all(&folder).expect("a folder");
        let key: Vec<u8> = (0..32).collect();
        std::fs::write(folder.join("admin.key"), key).expect("a key file");
        let settings = settings(&schema, &folder, &[]);
        let database = Database::new(&settings.database_url, settings.database_limits);
        make_tables(&database.expect("an address")).await;
        schema.run(SEED).await;
        schema.run(first).await;
        Self { schema, folder }
    }
}

/// Makes the tables of an empty schema. On a busy computer the database can take longer to open a connection than the
/// server waits for one, which says nothing about the server: that is tried again.
async fn make_tables(database: &Database) {
    let mut made = database.prepare(History::OURS).await;
    for _ in 1..CONNECTING {
        if made.is_ok() {
            break;
        }
        made = database.prepare(History::OURS).await;
    }
    made.expect("an empty schema");
    database.close().await;
}

/// The header of a token, or nothing without one.
fn signed(token: &str) -> String {
    if token.is_empty() {
        return String::new();
    }
    format!("Authorization: Bearer {token}\r\n")
}

impl Running {
    /// A server on a database with the recorded accounts, after `first` was run there.
    pub async fn new(first: &str, more: &[(&str, &str)]) -> Self {
        let ground = Ground::new(first).await;
        let app = prepare(settings(&ground.schema, &ground.folder, more)).await;
        Self::on(ground, app.expect("it starts")).await
    }

    /// The same with other services outside it.
    pub async fn beside(outside: Outside, first: &str) -> Self {
        let ground = Ground::new(first).await;
        let app = prepare_with(settings(&ground.schema, &ground.folder, &[]), outside).await;
        Self::on(ground, app.expect("it starts")).await
    }

    /// The same with these settings too.
    pub async fn with((outside, first): (Outside, &str), more: &[(&str, &str)]) -> Self {
        let ground = Ground::new(first).await;
        let app = prepare_with(settings(&ground.schema, &ground.folder, more), outside).await;
        Self::on(ground, app.expect("it starts")).await
    }

    async fn on(ground: Ground, app: App) -> Self {
        let port = listen(
            (Ipv4Addr::LOCALHOST, 0).into(),
            app.settings.max_connections,
        )
        .await
        .expect("a free port");
        let address = port.local_addr().expect("its address");
        let (stop, stopped) = oneshot::channel();
        let stopped = async { drop(stopped.await) };
        let serving = tokio::spawn(serve(app.clone(), (port, Vec::new()), stopped));
        Self {
            schema: ground.schema,
            address,
            stop,
            serving,
            app,
            folder: ground.folder,
        }
    }

    /// Sends the bytes and leaves the connection open, for an answer that doesn't end.
    pub async fn connect(&self, request: &[u8]) -> TcpStream {
        let opened = async {
            let mut connection = TcpStream::connect(self.address).await?;
            connection.write_all(request).await?;
            Ok::<_, std::io::Error>(connection)
        };
        let opened = tokio::time::timeout(LONGEST_WAIT, opened).await;
        opened.expect("in time").expect("a connection")
    }

    /// Sends the bytes and reads until the server closes.
    pub async fn send(&self, request: &[u8]) -> Answer {
        let talk = async {
            let mut connection = TcpStream::connect(self.address).await?;
            connection.write_all(request).await?;
            let mut answer = Vec::new();
            connection.read_to_end(&mut answer).await?;
            Ok::<_, std::io::Error>(answer)
        };
        let answer = tokio::time::timeout(LONGEST_WAIT, talk)
            .await
            .expect("an answer in time");
        Answer::read(&answer.expect("an answer"))
    }

    /// Asks in the usual way: a method and a path, a token or none, a JSON body or none.
    pub async fn ask(&self, call: &str, token: &str, body: &str) -> Answer {
        self.ask_with(call, &signed(token), body).await
    }

    /// The same from where the clock is so many minutes ahead of UTC.
    pub async fn ask_there(&self, call: &str, (token, offset): (&str, &str), body: &str) -> Answer {
        let more = format!("{}X-UTC-Offset: {offset}\r\n", signed(token));
        self.ask_with(call, &more, body).await
    }

    async fn ask_with(&self, call: &str, more: &str, body: &str) -> Answer {
        let length = body.len();
        let request = format!(
            "{call} HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\n{more}\
             Content-Type: application/json\r\nContent-Length: {length}\r\n\r\n{body}"
        );
        self.send(request.as_bytes()).await
    }

    /// Waits until it did what it does after its answers, such as working out badges.
    pub async fn settled(&self) {
        self.app.settled().await;
    }

    /// Stops it and gives back the schema, with everything it wrote.
    pub async fn stop(self) -> TestSchema {
        self.stop.send(()).expect("it runs");
        self.serving
            .await
            .expect("it ends")
            .expect("without a failure");
        std::fs::remove_dir_all(self.folder).expect("the folder goes");
        self.schema
    }
}
