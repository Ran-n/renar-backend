/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:34.902523
+ Revised: 	2026/12/29 19:45:26.580198
*/

//! What the recorded contract doesn't show of this area: what an import makes of a file's rows,
//! files made to do harm, who may do what when, and what an export holds.

use std::io::{Cursor, Write};
use std::time::Duration;

use chrono::Utc;
use renar_model_auth::access_token;
use serde_json::{Value, json};
use sevenz_rust2::{ArchiveEntry, ArchiveWriter};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::around::nobody;
use crate::running::{Answer, KEY, Running};

mod badges;
mod books;
mod bounds;
mod broken_off;
mod claims;
mod exports;
mod hostile;
mod meetings;
mod pictures;
mod places;
mod renar_library;
mod renar_people;
mod renar_titles;
mod shared;
mod shared_numbers;
mod shown;
mod tv_time;
mod tv_time_lists;
mod unaired;
mod whole;

/// Accounts of the seed: two ordinary ones, one that is premium and may write reviews, and one
/// that is suspended.
const PLAIN: i32 = 1;
const FULL: i32 = 2;
const OTHER: i32 = 3;
const SUSPENDED: i32 = 4;

const LONGEST_IMPORT: Duration = Duration::from_mins(1);
const BOUNDARY: &str = "a-made-up-boundary";

/// A server that reaches nobody, with these rows.
async fn server(first: &str) -> Running {
    Running::beside(nobody(), first).await
}

fn token(user: i32) -> String {
    access_token(user, KEY, (Utc::now(), 5))
}

/// Asks as an account and gives the status with the body, null when there is none.
async fn ask(server: &Running, user: i32, (call, body): (&str, &str)) -> (u16, Value) {
    let answer = server.ask(call, &token(user), body).await;
    let body = serde_json::from_slice(&answer.body).unwrap_or(Value::Null);
    (answer.status, body)
}

/// A 7z archive of these files, packed as Renar's are.
fn seven(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut archive = ArchiveWriter::new(Cursor::new(Vec::new())).expect("an archive");
    for (name, content) in files {
        let entry = ArchiveEntry::new_file(name);
        let packed = archive.push_archive_entry(entry, Some(*content));
        packed.expect("a file");
    }
    archive.finish().expect("an end").into_inner()
}

/// A ZIP archive of these files.
fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        archive
            .start_file(*name, SimpleFileOptions::default())
            .expect("a file");
        archive.write_all(content).expect("its bytes");
    }
    archive.finish().expect("an end").into_inner()
}

/// An export of Renar's with these parts, by the names of their files: `library`, `lists`…
fn renar(parts: &Value) -> Vec<u8> {
    renar_with(parts, &[])
}

/// The same with pictures.
fn renar_with(parts: &Value, pictures: &[(&str, &[u8])]) -> Vec<u8> {
    let mut parts = parts.as_object().expect("parts").clone();
    parts
        .entry("manifest")
        .or_insert_with(|| json!({"format": "renar-export", "version": 3}));
    parts.entry("profile").or_insert_with(|| json!({}));
    let named = parts
        .iter()
        .map(|(name, part)| (format!("{name}.json"), part.to_string()));
    let named: Vec<(String, String)> = named.collect();
    let mut files: Vec<(&str, &[u8])> = named
        .iter()
        .map(|(name, part)| (name.as_str(), part.as_bytes()))
        .collect();
    files.extend_from_slice(pictures);
    seven(&files)
}

/// The request that uploads a file, with the fields besides it.
fn upload(user: i32, file: &[u8], fields: &[(&str, &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .bytes(),
        );
    }
    body.extend(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a\"\r\n\r\n"
        )
        .bytes(),
    );
    body.extend_from_slice(file);
    body.extend(format!("\r\n--{BOUNDARY}--\r\n").bytes());
    let head = format!(
        "POST /import HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\nAuthorization: Bearer \
         {}\r\nContent-Type: multipart/form-data; boundary={BOUNDARY}\r\nContent-Length: {}\r\n\r\n",
        token(user),
        body.len()
    );
    [head.into_bytes(), body].concat()
}

fn read(answer: &Answer) -> (u16, Value) {
    let body = serde_json::from_slice(&answer.body).unwrap_or(Value::Null);
    (answer.status, body)
}

/// Uploads a file and gives the answer.
async fn send(server: &Running, user: i32, file: &[u8]) -> (u16, Value) {
    read(&server.send(&upload(user, file, &[])).await)
}

/// The status of someone's import once it ended.
async fn ended(server: &Running, user: i32) -> Value {
    let until_ended = async {
        loop {
            let (status, told) = ask(server, user, ("GET /import/status", "")).await;
            assert_eq!(status, 200, "{told}");
            if told["finished"] == true {
                return told;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let ended = tokio::time::timeout(LONGEST_IMPORT, until_ended).await;
    ended.expect("it ends")
}

/// Imports a file that is taken. Gives how that ended.
async fn run(server: &Running, user: i32, file: &[u8]) -> Value {
    let (status, told) = send(server, user, file).await;
    assert_eq!(status, 202, "{told}");
    ended(server, user).await
}

/// Imports a good file and gives what it did, without what it did none of.
async fn import(server: &Running, user: i32, file: &[u8]) -> Value {
    let told = run(server, user, file).await;
    assert_eq!(
        (&told["error"], &told["stage"]),
        (&Value::Null, &json!("Done"))
    );
    let summary = told["summary"].as_object().expect("a summary");
    let done = summary.iter().filter(|(_, count)| **count != json!(0));
    Value::Object(
        done.map(|(name, count)| (name.clone(), count.clone()))
            .collect(),
    )
}
