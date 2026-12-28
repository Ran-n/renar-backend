/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.791616
+ Revised: 	2026/12/28 05:01:48.484798
*/

//! Asks this server what `scripts/contract.py` asked the Python one, and compares.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use renar_model_auth::current_code;
use serde_json::Value;

use crate::running::{Answer, Running};

/// The authenticator secret of the recorded account, see `scripts/contract_seed.py`.
const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
/// Two runs need not take the same time: a wait may differ by so many seconds.
const RETRY_WITHIN: i64 = 20;
/// What the server writes after its answer is there by then.
const WRITTEN_WITHIN: Duration = Duration::from_secs(30);
/// Times nearer than this to now are of the run, not of the seed.
const RECENT_DAYS: i64 = 60;

struct Conversation {
    server: Running,
    kept: BTreeMap<String, String>,
}

fn text(step: &Value) -> &str {
    step.as_str().expect("a text")
}

/// The body without what differs from one run to the next: tokens, times near now,
/// and the version.
fn steady(body: &str) -> String {
    let mut before = "";
    let mut parts = Vec::new();
    for (place, part) in body.split('"').enumerate() {
        let time = DateTime::parse_from_rfc3339(part).ok();
        let is_recent = time.is_some_and(|time| {
            (Utc::now() - time.to_utc()).num_days().abs() < RECENT_DAYS && part.ends_with('Z')
        });
        let is_token = part.starts_with("ey") && matches!(before, "access_token" | "challenge");
        parts.push(match before {
            _ if is_token => "<token>",
            _ if is_recent => "<recent>",
            "version" if place % 2 == 1 => "<version>",
            _ => part,
        });
        if place % 2 == 1 {
            before = part;
        }
    }
    parts.join("\"")
}

fn shown(answer: &Answer) -> String {
    let is_picture =
        |(name, value): &(String, String)| name == "content-type" && value.starts_with("image/");
    if answer.headers.iter().any(is_picture) {
        return format!("blake3:{}", blake3::hash(&answer.body));
    }
    steady(std::str::from_utf8(&answer.body).expect("a text"))
}

impl Conversation {
    fn filled(&self, text: &str) -> String {
        let code = current_code(SECRET, Utc::now()).expect("a code");
        let filled = text.replace("{code}", &code);
        let fill = |text: String, (name, value): (&String, &String)| {
            text.replace(&format!("{{{name}}}"), value)
        };
        self.kept.iter().fold(filled, fill)
    }

    fn request(&self, step: &Value) -> Vec<u8> {
        let body = step["body"].as_str().map(|body| self.filled(body));
        let is_latin1 = step["encoding"] == "latin-1";
        let bytes = body.as_ref().map(|body| {
            let narrow = |char: char| u8::try_from(char).expect("a Latin-1 character");
            if is_latin1 {
                body.chars().map(narrow).collect()
            } else {
                body.clone().into_bytes()
            }
        });
        let mut request = format!(
            "{} {} HTTP/1.1\r\n",
            text(&step["method"]),
            text(&step["path"])
        );
        let own = [
            ("Host", "renar.test".to_owned()),
            ("Connection", "close".to_owned()),
        ];
        let given = step["headers"].as_object().expect("headers").iter();
        let given = given.map(|(name, value)| (name.as_str(), self.filled(text(value))));
        let length = bytes
            .as_ref()
            .map(|bytes: &Vec<u8>| ("Content-Length", bytes.len().to_string()));
        let lines = own.into_iter().chain(given).chain(length);
        request.extend(lines.map(|(name, value)| format!("{name}: {value}\r\n")));
        [request.as_bytes(), b"\r\n", &bytes.unwrap_or_default()].concat()
    }

    async fn ask(&mut self, step: &Value) {
        let answer = self.server.send(&self.request(step)).await;
        if let Some(keep) = step["keep"].as_object() {
            let body: Value = serde_json::from_slice(&answer.body).expect("a JSON body");
            for (name, field) in keep {
                let value = text(&body[text(field)]).to_owned();
                self.kept.insert(name.clone(), value);
            }
        }
        let asked = format!(
            "{} {} {} {}",
            step["method"], step["path"], step["headers"], step["body"]
        );
        let expected = &step["answer"];
        let body = shown(&answer);
        assert_eq!(
            (answer.status, body.as_str()),
            (status(expected), text(&expected["body"])),
            "{asked}"
        );
        assert_eq!(
            headers(&answer, &body),
            recorded_headers(expected),
            "{asked}"
        );
        let waits = [&answer.headers, &recorded(expected)].map(|headers| retry_after(headers));
        assert!(
            (waits[0] - waits[1]).abs() <= RETRY_WITHIN,
            "{waits:?} {asked}"
        );
    }

    async fn take(&mut self, step: &Value) {
        if let Some(statements) = step["sql"].as_str() {
            self.server.schema.run(statements).await;
        } else if let Some(query) = step["query"].as_str() {
            let mut lines = self.server.schema.lines(query).await;
            let expected: Vec<_> = step["answer"]
                .as_array()
                .expect("lines")
                .iter()
                .map(text)
                .collect();
            // Some of it is written after the answer, later on a PC that is busy.
            let give_up = Instant::now() + WRITTEN_WITHIN;
            while lines != expected && Instant::now() < give_up {
                tokio::time::sleep(Duration::from_millis(250)).await;
                lines = self.server.schema.lines(query).await;
            }
            assert_eq!(lines, expected, "{query}");
        } else if let Some(seconds) = step["wait"].as_u64() {
            tokio::time::sleep(Duration::from_secs(seconds)).await;
        } else if step["new_code"] == true {
            while Utc::now().timestamp() % 30 > 8 {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        } else {
            self.ask(step).await;
        }
    }
}

fn status(answer: &Value) -> u16 {
    answer["status"]
        .as_u64()
        .and_then(|status| u16::try_from(status).ok())
        .expect("a status")
}

fn recorded(answer: &Value) -> Vec<(String, String)> {
    let pairs = answer["headers"].as_array().expect("headers");
    pairs
        .iter()
        .map(|pair| (text(&pair[0]).to_owned(), text(&pair[1]).to_owned()))
        .collect()
}

/// The headers to be the same: all but how long to wait, compared apart.
fn recorded_headers(answer: &Value) -> Vec<(String, String)> {
    recorded(answer)
        .into_iter()
        .filter(|(name, _)| name != "retry-after")
        .collect()
}

/// The same of an answer. What stands in for a token or a time has another length.
fn headers(answer: &Answer, body: &str) -> Vec<(String, String)> {
    let is_changed = body.contains('<');
    let compared = |(name, _): &&(String, String)| {
        name != "retry-after" && !(is_changed && name == "content-length")
    };
    answer.headers.iter().filter(compared).cloned().collect()
}

fn retry_after(headers: &[(String, String)]) -> i64 {
    let found = headers.iter().find(|(name, _)| name == "retry-after");
    found.map_or(0, |(_, seconds)| seconds.parse().expect("seconds"))
}

/// Takes every step of a recorded group.
async fn repeat(recorded: &str) {
    let group: Value = serde_json::from_str(recorded).expect("a recorded group");
    let server = Running::new(text(&group["sql"]), &[]).await;
    let mut conversation = Conversation {
        server,
        kept: BTreeMap::new(),
    };
    for step in group["steps"].as_array().expect("steps") {
        conversation.take(step).await;
    }
    conversation.server.stop().await.remove().await;
}

macro_rules! contract {
    ($($name:ident),*) => {
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $name() {
                repeat(include_str!(concat!("../../../../../contract/", stringify!($name), ".json"))).await;
            }
        )*
    };
}

contract!(
    service, origins, sign_in, session, code_step, budgets, guard, counts
);
