/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.270195
+ Revised: 	2026/12/28 13:19:17.910575
*/

//! The parts of a server on a schema of the test's own, without a port: the tasks and the
//! commands are done on them directly.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use renar_api_shared::{App, Outside, load_chosen_tasks};
use renar_fake_service::{Canned, FakeService};
use renar_server::prepare_with;
use renar_test_database::TestSchema;
use renar_upkeep::tasks;
use serde_json::{Value, json};

use crate::running::settings;

/// Four accounts, all confirmed.
pub const PEOPLE: &str = "INSERT INTO users
        (id, username, username_key, email, password_hash, created_at, email_confirmed)
    SELECT n, name, name, name || '@example.com', 'x', now() - interval '99 days', true
    FROM unnest(ARRAY['ana', 'bea', 'cai', 'dan']) WITH ORDINALITY AS people(name, n);
    SELECT setval('users_id_seq', 100);";

pub struct Bench {
    pub schema: TestSchema,
    pub app: App,
    folder: PathBuf,
}

impl Bench {
    /// The parts, beside `outside`, after `first` was run on the database.
    pub async fn new(outside: Outside, first: &str) -> Self {
        Self::given(outside, first, &[]).await
    }

    /// The same with these settings too.
    pub async fn given(outside: Outside, first: &str, given: &[(&str, &str)]) -> Self {
        let schema = TestSchema::new().await;
        let folder = std::env::temp_dir().join(schema.name());
        std::fs::create_dir_all(&folder).expect("a folder");
        let app = prepare_with(settings(&schema, &folder, given), outside).await;
        let app = app.expect("it starts");
        schema.run(PEOPLE).await;
        schema.run(first).await;
        Self {
            schema,
            app,
            folder,
        }
    }

    /// Has a task take its turn, and gives what the panel would say of it.
    pub async fn turn(&self, key: &str) -> String {
        let task = tasks().into_iter().find(|task| task.key() == key);
        let read = load_chosen_tasks(&self.app).await;
        read.expect("what is chosen");
        task.expect("a task").turn(&self.app).await;
        let told = format!(
            "SELECT last_status || ': ' || last_detail FROM periodic_task_runs
             WHERE task_key = '{key}'"
        );
        self.schema.lines(&told).await.join("")
    }

    /// Asserts what a query gives.
    pub async fn has(&self, query: &str, expected: &[&str]) {
        assert_eq!(self.schema.lines(query).await, expected, "{query}");
    }

    pub async fn end(self) {
        self.app.settled().await;
        self.app.database.close().await;
        std::fs::remove_dir_all(self.folder).expect("the folder goes");
        self.schema.remove().await;
    }
}

/// A catalogue that knows an answer for some paths, and nothing of the others.
pub struct Catalogue {
    pub service: FakeService,
    answers: Arc<Mutex<HashMap<String, (u16, Value)>>>,
}

impl Catalogue {
    pub async fn new(answers: &[(&str, Value)]) -> Self {
        let known = answers.iter();
        let known = known.map(|(path, answer)| ((*path).to_owned(), (200, answer.clone())));
        let known: Arc<Mutex<HashMap<_, _>>> = Arc::new(Mutex::new(known.collect()));
        let answers = Arc::clone(&known);
        let answer = move |asked: &renar_fake_service::Received| {
            let known = known.lock().expect("the answers");
            let (status, body) = known
                .get(&asked.path)
                .cloned()
                .unwrap_or((404, json!({"status_message": "none"})));
            Canned::json(status, &body)
        };
        let service = FakeService::start(answer).await.expect("a port");
        Self { service, answers }
    }

    pub fn address(&self) -> &str {
        self.service.address()
    }

    /// Changes what it says of a path.
    pub fn tell(&self, path: &str, status: u16, answer: Value) {
        let mut answers = self.answers.lock().expect("the answers");
        answers.insert(path.to_owned(), (status, answer));
    }

    /// The paths it was asked for since the last time.
    pub fn asked(&self) -> Vec<String> {
        let received = self.service.received().into_iter();
        received.map(|asked| asked.path).collect()
    }
}
