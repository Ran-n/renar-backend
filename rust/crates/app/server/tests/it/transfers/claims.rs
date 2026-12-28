/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.239567
+ Revised: 	2026/12/28 04:21:24.098180
*/

//! One import at a time for each account, and what is refused before a file is read.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use super::exports::folder;
use super::tv_time::{films, table, tv_time};
use super::{
    FULL, LONGEST_IMPORT, PLAIN, SUSPENDED, ask, ended, import, read, renar, send, server, upload,
};
use crate::running::{Answer, Running};

#[tokio::test]
async fn an_account_has_one_import_at_a_time_and_another_account_its_own() {
    let server = server("").await;
    let file = renar(&json!({}));
    let request = upload(PLAIN, &file, &[]);
    let (sent, rest) = request.split_at(request.len() - 40);
    let mut slow = server.connect(sent).await;
    // The first upload holds its account's place while its body is still coming.
    let coming = folder(&server.schema).join("media").join("transfers");
    let has_place = async {
        while !coming.exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let waited = tokio::time::timeout(LONGEST_IMPORT, has_place).await;
    waited.expect("it begins");
    let refused = send(&server, PLAIN, &file).await;
    let running = json!({"detail": "An import is already running"});
    assert_eq!(refused, (409, running));
    import(&server, FULL, &file).await;
    slow.write_all(rest).await.expect("the rest");
    let mut answer = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut slow, &mut answer)
        .await
        .expect("an answer");
    assert!(
        answer.starts_with(b"HTTP/1.1 202"),
        "it was only waited for"
    );
    ended(&server, PLAIN).await;
    import(&server, PLAIN, &file).await;
    server.stop().await.remove().await;
}

/// Moves the clock on at once.
pub(super) async fn later(time: Duration) {
    tokio::time::pause();
    tokio::time::advance(time).await;
    tokio::time::resume();
}

/// The route itself ends an upload that never does. A byte comes every 20 seconds, because one that
/// goes silent is ended sooner, for that.
#[tokio::test]
async fn an_upload_that_never_ends_is_let_go() {
    let server = server("").await;
    let file = renar(&json!({}));
    let request = upload(PLAIN, &[b'x'; 4096], &[]);
    let (sent, rest) = request.split_at(request.len() - 200);
    let mut slow_one = server.connect(sent).await;
    let coming = folder(&server.schema).join("media").join("transfers");
    let begins = async {
        while !coming.exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let begun = tokio::time::timeout(LONGEST_IMPORT, begins).await;
    begun.expect("it begins");
    // 29 minutes, and then the last one: what is sent after the answer would lose it
    for byte in rest.chunks(1).take(88) {
        slow_one.write_all(byte).await.expect("it is still taken");
        tokio::time::sleep(Duration::from_millis(10)).await;
        later(Duration::from_secs(20)).await;
    }
    later(Duration::from_secs(70)).await;
    // The answer is there before the connection ends: the server waits a little for the rest.
    let mut answer = Vec::new();
    let read_out = async {
        while !answer.ends_with(b"}") {
            let read = tokio::io::AsyncReadExt::read_buf(&mut slow_one, &mut answer).await;
            assert_ne!(read.expect("an answer"), 0, "it hung up");
        }
    };
    let ended = tokio::time::timeout(Duration::from_secs(20), read_out).await;
    ended.expect("it is let go");
    drop(slow_one);
    let slow =
        json!({"detail": "The upload took too long. Please try again on a faster connection."});
    assert_eq!(read(&Answer::read(&answer)), (408, slow));
    import(&server, PLAIN, &file).await;
    server.stop().await.remove().await;
}

/// Uploads a file when the place is free: the server may meet the upload that was cut off at any moment of the test.
async fn send_once_free(server: &Running, file: &[u8]) -> (u16, Value) {
    let until_free = async {
        loop {
            let answer = send(server, PLAIN, file).await;
            if answer.0 != 409 {
                return answer;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let answer = tokio::time::timeout(LONGEST_IMPORT, until_free).await;
    answer.expect("the place is given back")
}

#[tokio::test]
async fn an_upload_that_is_cut_off_or_refused_gives_its_place_back() {
    let server = server("").await;
    let file = renar(&json!({}));
    let request = upload(PLAIN, &file, &[]);
    drop(server.connect(&request[..request.len() - 40]).await);
    for _ in 0..3 {
        let answer = send_once_free(&server, b"no archive at all").await;
        assert_eq!(answer, (422, json!({"detail": "Unrecognized export file"})));
    }
    let (status, told) = send_once_free(&server, &file).await;
    assert_eq!(status, 202, "{told}");
    ended(&server, PLAIN).await;
    server.stop().await.remove().await;
}

#[tokio::test]
async fn who_sends_a_file_and_what_it_is_said_to_be_are_checked() {
    let server = server("").await;
    let file = renar(&json!({}));
    let (status, _) = send(&server, SUSPENDED, &file).await;
    assert_eq!(
        status, 403,
        "a suspended account takes its data out, but brings none in"
    );
    let claimed = upload(PLAIN, &file, &[("claimed_kind", "tvtime")]);
    let told = json!({"detail": "This looks like a Renar export, not TV Time."});
    assert_eq!(read(&server.send(&claimed).await), (422, told));
    let claimed = upload(PLAIN, &file, &[("claimed_kind", "netflix")]);
    let told = json!({"detail": "This looks like a Renar export, not netflix."});
    assert_eq!(read(&server.send(&claimed).await), (422, told));
    let claimed = upload(PLAIN, &file, &[("claimed_kind", "renar")]);
    let (status, _) = read(&server.send(&claimed).await);
    assert_eq!(status, 202);
    ended(&server, PLAIN).await;
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_import_a_restart_cut_off_is_told_as_that() {
    let cut_off = "INSERT INTO import_jobs (user_id, kind, finished, updated_at)
        VALUES (1, 'tvtime', false, now());
        INSERT INTO import_jobs (user_id, kind, finished, error, summary, updated_at)
        VALUES (2, 'renar', true, NULL, '{\"library_entries\": 3}', now());";
    let server = server(cut_off).await;
    let (_, told) = ask(&server, PLAIN, ("GET /import/status", "")).await;
    let why = "Import was interrupted by a server restart. Please re-run it.";
    assert_eq!(
        (&told["stage"], &told["error"]),
        (&json!("Failed"), &json!(why))
    );
    assert_eq!(
        (&told["finished"], &told["kind"]),
        (&json!(true), &json!("tvtime"))
    );
    let (_, told) = ask(&server, FULL, ("GET /import/status", "")).await;
    assert_eq!(told["summary"], json!({"library_entries": 3}));
    assert_eq!(told["stage"], "Done");
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_import_leaves_nothing_on_the_disk_and_its_outcome_in_the_database() {
    let server = server("").await;
    import(&server, PLAIN, &renar(&json!({"library": []}))).await;
    let old = renar(&json!({"manifest": {"format": "renar-export", "version": 2}}));
    let why = "This export is from an older version of Renar and can't be imported";
    assert_eq!(
        send(&server, PLAIN, &old).await,
        (422, json!({"detail": why}))
    );
    let schema = server.stop().await;
    let job = "SELECT kind || ' ' || finished || ' ' || coalesce(error, '-') FROM import_jobs";
    assert_eq!(schema.lines(job).await, ["renar true -"]);
    schema.remove().await;
}

/// Bans whoever writes a row into the table, as somebody in the panel may at that moment.
fn banned_by_a_row_of(table: &str) -> String {
    format!(
        "CREATE FUNCTION ban_now() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
            UPDATE users SET banned = true WHERE id = NEW.user_id; RETURN NULL; END; $$;
        CREATE TRIGGER ban_now AFTER INSERT ON {table} FOR EACH ROW EXECUTE FUNCTION ban_now();"
    )
}

/// Of each kind, with the table that its import writes to before anything that others read.
fn exports_with_something_public() -> [(&'static str, Vec<u8>); 2] {
    let film = |more: Value| {
        let mut film = json!({"source": "films", "ref": null, "title": "Heat"});
        let fields = more.as_object().expect("fields").clone();
        film.as_object_mut().expect("a film").extend(fields);
        film
    };
    let own = renar(&json!({
        "lists": [{"name": "Best", "items": []}, {"name": "Worst", "items": []}],
        "comments": [film(json!({"id": 1, "text": "Grand"}))],
        "social": {"following": ["seed_fresh"]},
    }));
    let theirs = tv_time(&[
        films(&["Heat,watch,,,2020-01-01 10:00:00,a", "Ran,watch,,,,b"]),
        table(
            "comments-prod-comments",
            &[
                "uuid,parent_uuid,type,movie_name,text,created_at",
                "a,,comment,Heat,on a film,",
            ],
        ),
    ]);
    [("lists", own), ("media_items", theirs)]
}

/// What an import would still write is for others to read.
#[tokio::test]
async fn an_import_stops_when_its_account_is_banned() {
    for (table, file) in exports_with_something_public() {
        let first = format!(
            "DELETE FROM comments; DELETE FROM follows; {}",
            banned_by_a_row_of(table)
        );
        let server = server(&first).await;
        let rows = format!("SELECT count(*)::text FROM {table} WHERE user_id = {PLAIN}");
        let before: usize = server.schema.lines(&rows).await[0]
            .parse()
            .expect("a number");
        assert_eq!(send(&server, PLAIN, &file).await.0, 202);
        server.settled().await;
        let job = "SELECT finished || ' ' || error FROM import_jobs";
        let told = ["true This account has been banned."];
        assert_eq!(server.schema.lines(job).await, told, "{table}");
        let after = [(before + 1).to_string()];
        assert_eq!(server.schema.lines(&rows).await, after, "{table}");
        let public =
            "SELECT (SELECT count(*) FROM comments) || ' ' || (SELECT count(*) FROM follows)";
        assert_eq!(server.schema.lines(public).await, ["0 0"], "{table}");
        server.stop().await.remove().await;
    }
}
