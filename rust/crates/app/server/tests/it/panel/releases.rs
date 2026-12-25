/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:45:15.637810
+ Revised: 	2026/12/25 18:59:33.541922
*/

//! Publishing the files that installed apps update themselves with.

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::accounts::{refused, went_to};
use super::browser::{API_TOKEN, Browser, server, text};
use crate::running::{Answer, Running};

const PAGE: &str = "/admin/app-releases";
const APP: &[u8] = b"PK\x03\x04an invented package of an app";
const MEBIBYTE: usize = 1024 * 1024;

/// A form in parts, the file before the fields as a script may well send them.
fn parts(file: &[u8], fields: &[(&str, &str)]) -> Vec<u8> {
    let mut body =
        b"--edge\r\nContent-Disposition: form-data; name=\"file\"; filename=\"renar.apk\"\
        \r\nContent-Type: application/octet-stream\r\n\r\n"
            .to_vec();
    body.extend_from_slice(file);
    for (name, value) in fields {
        let part =
            format!("\r\n--edge\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}");
        body.extend_from_slice(part.as_bytes());
    }
    body.extend_from_slice(b"\r\n--edge--\r\n");
    body
}

/// Sends a form in parts to a page, with these further headers.
async fn send(server: &Running, (page, more): (&str, &str), body: &[u8]) -> Answer {
    let mut request = format!(
        "POST {page} HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\n{more}\
         Content-Type: multipart/form-data; boundary=edge\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    request.extend_from_slice(body);
    server.send(&request).await
}

fn token() -> String {
    format!("Authorization: Bearer {API_TOKEN}\r\n")
}

fn fields(version: &str) -> [(&'static str, &str); 3] {
    [
        ("platform", "android-arm64-v8a"),
        ("version", version),
        ("notes", " <b>new</b> "),
    ]
}

fn files(server: &Running) -> usize {
    let folder = server.folder.join("media/app-releases");
    std::fs::read_dir(folder).map_or(0, Iterator::count)
}

#[tokio::test]
async fn a_script_publishes_a_release_and_removes_it() {
    let server = server("").await;
    let token = token();
    let upload = async |body: &[u8]| send(&server, (PAGE, &token), body).await;
    let published = upload(&parts(APP, &fields("1.2.3"))).await;
    let told = text(&published);
    assert_eq!(published.status, 201, "{told}");
    assert!(told.contains(r#""notes":"<b>new</b>""#) && told.contains(r#""signature":null"#));
    assert_eq!(upload(&parts(APP, &fields("1.2.3"))).await.status, 200);
    let other = upload(&parts(b"PK\x03\x04other", &fields("1.2.3"))).await;
    let why = "Version already published with different content; bump the version";
    refused(&other, 409, why);
    assert_eq!(files(&server), 1, "nothing is left of what was refused");
    let browser = Browser::admin(&server).await;
    let shown = text(&browser.get(PAGE).await);
    assert!(shown.contains("&lt;b&gt;new&lt;/b&gt;") && !shown.contains("<b>new"));
    assert!(shown.contains("pill-latest\">Latest") && shown.contains("pill-unsigned\">unsigned"));
    let id = server
        .schema
        .lines("SELECT id::text FROM app_releases")
        .await
        .remove(0);
    let page = format!("{PAGE}/{id}/delete");
    let call = format!("POST {page}");
    let gone = Browser::new(&server).send(&call, &token, "").await;
    went_to(&gone, PAGE);
    assert_eq!(files(&server), 0);
    refused(&browser.post(&page, "").await, 404, "No such release");
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_form_that_is_wrong_leaves_nothing_behind() {
    let server = server("").await;
    let token = token();
    let upload = async |body: &[u8]| send(&server, (PAGE, &token), body).await;
    let nul = [fields("1.2.3")[0], fields("1.2.3")[1], ("notes", "a\0b")];
    let answer = upload(&parts(APP, &nul)).await;
    refused(&answer, 422, "Notes must not contain NUL characters");
    refused(
        &upload(&parts(b"MZ", &fields("1.2.3"))).await,
        422,
        "Not an APK",
    );
    for body in [
        parts(APP, &fields("1.2")),
        parts(APP, &[("version", "1.2.3")]),
    ] {
        assert_eq!(upload(&body).await.status, 422);
    }
    let named = String::from_utf8(parts(APP, &fields("1.2.3"))).expect("a text");
    let answer = upload(named.replace("; filename=\"renar.apk\"", "").as_bytes()).await;
    let told = text(&answer);
    assert_eq!(answer.status, 422);
    assert!(told.contains("Value error, Expected UploadFile, received: <class 'str'>"));
    assert_eq!(files(&server), 0);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn only_an_admin_or_the_right_token_publishes() {
    let server = server("").await;
    let body = parts(APP, &fields("1.2.3"));
    let wrong = "Authorization: Bearer another\r\n";
    let answer = send(&server, (PAGE, wrong), &body).await;
    refused(&answer, 401, "Invalid admin API token");
    let answer = send(&server, (PAGE, ""), &body).await;
    assert!(answer.status == 401 && text(&answer).contains("Session expired"));
    let moderator = Browser::moderator(&server).await;
    let cookie = format!("Cookie: renar_admin={}\r\n", moderator.cookie.borrow());
    // The role comes before the token, as it does everywhere.
    for more in [cookie.clone(), format!("{cookie}{}", token())] {
        let answer = send(&server, (PAGE, &more), &body).await;
        assert!(answer.status == 403 && text(&answer).contains("Admins only"));
    }
    let admin = Browser::admin(&server).await;
    let cookie = format!("Cookie: renar_admin={}\r\n", admin.cookie.borrow());
    let both = format!("{cookie}{wrong}");
    let answer = send(&server, (PAGE, &both), &body).await;
    refused(&answer, 401, "Invalid admin API token");
    assert_eq!(files(&server), 0);
    assert_eq!(send(&server, (PAGE, &cookie), &body).await.status, 201);
    server.stop().await.remove().await;
}

/// Only says how long its body will be: a longer one than allowed is refused before it comes.
async fn announce(server: &Running, (page, more): (&str, &str), mebibytes: usize) -> Answer {
    let length = mebibytes * MEBIBYTE;
    let request = format!(
        "POST {page} HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\n{more}\
         Content-Type: multipart/form-data; boundary=edge\r\nContent-Length: {length}\r\n\r\n"
    );
    // The body never comes, and the server would wait for it: the answer is all that is read.
    let mut connection = TcpStream::connect(server.address)
        .await
        .expect("a connection");
    let sent = connection.write_all(request.as_bytes()).await;
    sent.expect("it takes the headers");
    let mut answer = Vec::new();
    while !answer.ends_with(b"}") {
        let read = connection.read_buf(&mut answer).await;
        assert_ne!(read.expect("an answer"), 0, "it ends early");
    }
    Answer::read(&answer)
}

#[tokio::test]
async fn only_this_route_takes_a_large_body_and_only_from_who_may_send_it() {
    let server = server("").await;
    let token = token();
    let elsewhere = "/admin/app-releases/1/delete";
    for (page, more, mebibytes) in [
        (elsewhere, token.as_str(), 21),
        ("/admin/settings", token.as_str(), 21),
        (PAGE, "", 21),
        (PAGE, "Authorization: Bearer another\r\n", 21),
        (PAGE, token.as_str(), 211),
    ] {
        let answer = announce(&server, (page, more), mebibytes).await;
        refused(&answer, 413, "Request body too large");
    }
    let mut large = APP.to_vec();
    large.resize(21 * MEBIBYTE, 0);
    let body = parts(&large, &fields("1.2.3"));
    let answer = send(&server, (PAGE, &token), &body).await;
    assert_eq!(answer.status, 201);
    server.stop().await.remove().await;
}
