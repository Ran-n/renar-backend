/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.288056
+ Revised: 	2026/12/28 11:39:54.255629
*/

//! An installed server of the test's own, and a computer on which things go wrong when told to.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use renar_fake_service::{Canned, FakeService, Received};
use renar_outside_forges::{Forges, Keys, NoRelease, Release, program_name};
use renar_platform_database::{BASELINE, Database, History, Migration};
use renar_platform_settings::DatabaseLimits;
use renar_platform_updates::{Status, Updates};
use renar_test_database::{Session, TestSchema};
use renar_test_release::{public_key, signature, statement, sum_file};
use renar_update::{Account, Done, Machine, Needs, NotBegun, Places, Postgres, Trouble, Updater};
use tokio::sync::Notify;

pub const OLD: &str = "1.0.0";
pub const NEW: &str = "1.1.0";
/// What people wrote until the server stopped, one line for each time it did.
pub const WRITTEN: &str = "SELECT name FROM lists ORDER BY id";
/// Everything a schema is made of, in words.
pub const SHAPE: &str = "
    SELECT format('%s.%s %s %s', c.relname, a.attname, format_type(a.atttypid, a.atttypmod), a.attnotnull)
        FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
        WHERE c.relnamespace = current_schema()::regnamespace
    UNION ALL SELECT conname || ' ' || pg_get_constraintdef(oid) FROM pg_constraint
        WHERE connamespace = current_schema()::regnamespace
    UNION ALL SELECT pg_get_triggerdef(t.oid) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid
        WHERE c.relnamespace = current_schema()::regnamespace AND NOT t.tgisinternal
    UNION ALL SELECT pg_get_functiondef(oid) FROM pg_proc
        WHERE pronamespace = current_schema()::regnamespace
    UNION ALL SELECT typname::text FROM pg_type WHERE typnamespace = current_schema()::regnamespace
    ORDER BY 1";
const LIMITS: DatabaseLimits = DatabaseLimits {
    connections: 15,
    connect_s: 30,
    statement_s: 30,
    idle_transaction_s: 30,
};
const PERSON: &str =
    "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now())";
const WRITE: &str = "INSERT INTO lists (user_id, name, created_at, updated_at)
    VALUES (1, 'written at last', now(), now())";

/// A change that throws something away and leaves something new pointing at what was there.
pub const CHANGES: &[Migration] = &[Migration {
    revision: "0001_test",
    statements: "ALTER TABLE users DROP COLUMN email CASCADE;
        CREATE TYPE test_kind AS ENUM ('one');
        CREATE TABLE test_new (user_id int REFERENCES users (id), kind test_kind);
        CREATE FUNCTION test_new(test_kind) RETURNS int LANGUAGE sql AS 'SELECT 1';
        CREATE VIEW test_seen AS SELECT username FROM users;",
}];
pub const BROKEN: &[Migration] = &[
    CHANGES[0],
    Migration {
        revision: "0002_broken",
        statements: "SELECT 1 / 0",
    },
];

/// When something happens to the updater at a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// It dies before the step is done.
    Before,
    /// It dies once it is.
    After,
    /// The step fails.
    Fails,
}

/// See the module. The server is a file that holds its version.
pub struct Computer {
    pub schema: TestSchema,
    program: PathBuf,
    database: Database,
    changes: &'static [Migration],
    /// What happens, at which step, and the how manyeth time of that step.
    pub trouble: Option<(&'static str, usize, When)>,
    /// A version that starts and never answers.
    pub broken: Option<&'static str>,
    pub free: u64,
    /// Whether the server that runs isn't where the updater looks for it.
    pub is_elsewhere: bool,
    /// What a version of the server holds in the database when it begins to answer, and keeps
    /// after its end.
    pub leftover: Option<(&'static str, &'static str)>,
    left: Mutex<Vec<Session>>,
    is_up: Mutex<bool>,
    did: Mutex<Vec<String>>,
    /// Told when the updater would have died.
    died: Notify,
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("nobody panicked")
}

impl Computer {
    /// Does a step, unless something happens at it.
    async fn step(&self, name: &str, work: impl Future<Output = Done>) -> Done {
        let turn = {
            let mut did = held(&self.did);
            did.push(name.to_owned());
            did.iter().filter(|step| *step == name).count()
        };
        let when = self
            .trouble
            .filter(|trouble| (trouble.0, trouble.1) == (name, turn));
        let when = when.map(|(_, _, when)| when);
        if when == Some(When::Fails) {
            return Err(Trouble("it was told to fail".to_owned()));
        }
        if when != Some(When::Before) {
            work.await?;
        }
        if when.is_some() {
            self.died.notify_one();
            std::future::pending::<()>().await;
        }
        Ok(())
    }

    pub fn installed(&self) -> String {
        std::fs::read_to_string(&self.program).expect("there is always a program")
    }

    /// The version that serves, if one does.
    pub fn serves(&self) -> Option<String> {
        held(&self.is_up).then(|| self.installed())
    }

    /// Waits until the updater is at the step at which it would die.
    pub async fn waits(&self) {
        self.died.notified().await;
    }

    pub fn did(&self) -> Vec<String> {
        std::mem::take(&mut held(&self.did))
    }
}

impl Machine for Computer {
    async fn stop(&self) -> Done {
        let stopping = async {
            if self.serves().as_deref() == Some(OLD) {
                self.schema.run(WRITE).await;
            }
            *held(&self.is_up) = false;
            Ok(())
        };
        self.step("stop", stopping).await
    }

    async fn start(&self) -> Done {
        let starting = async {
            *held(&self.is_up) = true;
            Ok(())
        };
        self.step("start", starting).await
    }

    async fn is_found(&self, _version: &str) -> Done {
        let why = || Trouble("nobody answers there".to_owned());
        (!self.is_elsewhere).then_some(()).ok_or_else(why)
    }

    async fn answers(&self, version: &str) -> Done {
        let answering = async {
            if let Some((_, holding)) = self.leftover.filter(|(of, _)| *of == version) {
                let session = self.schema.stay(holding).await;
                held(&self.left).push(session);
            }
            let serves = self.serves();
            let is_well = serves.as_deref() == Some(version) && self.broken != Some(version);
            let why = || Trouble(format!("{version} doesn't answer"));
            is_well.then_some(()).ok_or_else(why)
        };
        self.step("answers", answering).await
    }

    async fn needs(&self, program: &Path) -> Done<Needs> {
        let version = std::fs::read_to_string(program).map_err(Trouble::of)?;
        let history = History::of(self.changes);
        Ok(Needs {
            version,
            revision: history.newest().to_owned(),
            from: history.revisions().map(str::to_owned).collect(),
        })
    }

    async fn migrate(&self, _program: &Path) -> Done {
        let migrating = async {
            let made = self.database.migrate(History::of(self.changes)).await;
            made.map(drop).map_err(Trouble::of)
        };
        self.step("migrate", migrating).await
    }

    fn free_space(&self, _folder: &Path) -> io::Result<u64> {
        Ok(self.free)
    }
}

/// What the forge has.
#[derive(Clone)]
pub struct Served {
    pub version: &'static str,
    pub program: Vec<u8>,
    pub sum: String,
    pub signature: String,
}

impl Served {
    /// A good release of a version, whose program is a file that holds it.
    pub fn good(version: &'static str) -> Self {
        let (name, program) = (program_name(version), version.as_bytes());
        Self {
            version,
            program: program.to_vec(),
            sum: sum_file(&name, program),
            signature: signature(&statement(version, &name, program), program),
        }
    }
}

/// An installed server and its updater.
pub struct Bench {
    pub updater: Updater<Computer>,
    pub folder: PathBuf,
    /// The schema as it was before anything happened.
    shape: Vec<String>,
}

fn answer(served: Served) -> impl Fn(&Received) -> Canned + Send + Sync + 'static {
    move |asked| match asked.path.as_str() {
        "/program" => Canned::new(200, "application/octet-stream", served.program.clone()),
        "/sum" => Canned::new(200, "text/plain", served.sum.clone()),
        "/signature" => Canned::new(200, "text/plain", served.signature.clone()),
        _ => Canned::new(404, "text/plain", ""),
    }
}

fn release(version: &str, forge: &str) -> Release {
    let name = program_name(version);
    let file = |end: &str, path: &str| (format!("{name}{end}"), format!("{forge}/{path}"));
    Release {
        tag: format!("v{version}"),
        forge: "forge.example.org".to_owned(),
        page_url: String::new(),
        notes: String::new(),
        files: vec![
            file("", "program"),
            file(".b3", "sum"),
            file(".minisig", "signature"),
        ],
    }
}

/// Installs the old version there.
fn installed(folder: &Path) -> Places {
    let places = Places {
        program: folder.join("renar-server"),
        updates: Updates::new(folder.join("updates")),
    };
    std::fs::create_dir_all(places.updates.folder()).expect("a folder");
    std::fs::write(&places.program, OLD).expect("a program");
    places
}

/// Makes the old version's database, with a person in it.
async fn filled(schema: &TestSchema) -> Database {
    let database = Database::new(&schema.address(), LIMITS).expect("an address");
    let made = database.prepare(History::of(&[])).await;
    made.expect("an empty schema");
    schema.run(PERSON).await;
    database
}

impl Bench {
    /// A server of the old version, whose next one makes these changes to the database.
    pub async fn new(changes: &'static [Migration]) -> Self {
        let schema = TestSchema::alone().await;
        let folder = std::env::temp_dir().join(schema.name());
        let places = installed(&folder);
        let database = filled(&schema).await;
        let shape = schema.lines(SHAPE).await;
        let postgres = Postgres::new(&schema.address(), database.clone(), Account::Own);
        let mut postgres = postgres.expect("an address");
        postgres.patience = Duration::from_secs(5);
        let machine = Computer {
            schema,
            program: places.program.clone(),
            database,
            changes,
            trouble: None,
            broken: None,
            free: u64::MAX,
            is_elsewhere: false,
            leftover: None,
            left: Mutex::default(),
            is_up: Mutex::new(true),
            did: Mutex::default(),
            died: Notify::new(),
        };
        let updater = Updater {
            running: OLD,
            places,
            postgres,
            machine,
            forges: Forges::default(),
            keys: Keys::read(&public_key()),
        };
        Self {
            updater,
            folder,
            shape,
        }
    }

    /// Updates to what a forge serves.
    pub async fn update_to(&self, served: Served) -> Result<Status, NotBegun> {
        let version = served.version;
        let forge = FakeService::start(answer(served)).await.expect("a port");
        let newest = std::future::ready(Ok(release(version, forge.address())));
        self.updater.update(newest).await
    }

    /// Updates to the good new version, and says how that ended.
    pub async fn update(&self) -> Status {
        let ended = self.update_to(Served::good(NEW)).await;
        ended.expect("it begins")
    }

    /// Lets the updater die at a step of its update, as when the power goes.
    pub async fn die_at(&mut self, step: &'static str, turn: usize, when: When) {
        self.updater.machine.trouble = Some((step, turn, when));
        tokio::select! {
            ended = self.update() => panic!("it ended: {ended:?}"),
            () = self.updater.machine.waits() => {}
        }
        self.updater.machine.trouble = None;
    }

    pub async fn no_forge(&self) -> Status {
        let none = NoRelease::Unanswered("nobody".to_owned());
        let ended = self.updater.update(std::future::ready(Err(none))).await;
        ended.expect("it begins")
    }

    pub async fn lines(&self, query: &str) -> Vec<String> {
        self.updater.machine.schema.lines(query).await
    }

    pub async fn revision(&self) -> String {
        let query = "SELECT version_num FROM alembic_version";
        self.lines(query).await.remove(0)
    }

    /// The names of the files beside the installed program and in the updater's folder.
    pub fn files(&self) -> Vec<String> {
        let folders = [self.folder.clone(), self.folder.join("updates")];
        let names = folders.iter().flat_map(|folder| {
            let entries = std::fs::read_dir(folder).expect("the folder");
            entries.map(|entry| entry.expect("an entry").file_name())
        });
        let mut names: Vec<_> = names
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// The dumps there are.
    pub fn dumps(&self) -> Vec<String> {
        let kept = std::fs::read_dir(self.updater.places.backups()).expect("the backups");
        let names = kept.map(|entry| entry.expect("an entry").file_name());
        names
            .map(|name| name.to_string_lossy().into_owned())
            .collect()
    }

    /// The old version serves on the old database, with all that people wrote.
    pub async fn assert_as_before(&self, writes: usize) {
        let serves = self.updater.machine.serves();
        assert_eq!(serves.as_deref(), Some(OLD));
        assert_eq!(self.revision().await, BASELINE);
        assert_eq!(self.lines(SHAPE).await, self.shape);
        let email = self.lines("SELECT email::text FROM users").await;
        assert_eq!(email, ["ana@example.com"]);
        assert_eq!(self.lines(WRITTEN).await, vec!["written at last"; writes]);
        let files = self.files();
        for left in ["journal.json", "renar-server.new"] {
            assert!(!files.iter().any(|name| name == left), "{files:?}");
        }
    }

    /// The new version serves on its database, with all that people wrote.
    pub async fn assert_updated(&self) {
        let machine = &self.updater.machine;
        assert_eq!(machine.serves().as_deref(), Some(NEW));
        let history = History::of(machine.changes);
        assert_eq!(self.revision().await, history.newest());
        assert_eq!(self.lines(WRITTEN).await, ["written at last"]);
        let old = std::fs::read_to_string(self.updater.places.old_program());
        assert_eq!(old.expect("the old program is kept"), OLD);
        let files = self.files();
        assert!(!files.iter().any(|name| name == "journal.json"));
    }

    pub async fn done(self) {
        self.updater.postgres.database.close().await;
        self.updater.machine.schema.remove().await;
        std::fs::remove_dir_all(self.folder).expect("the folder goes");
    }
}
