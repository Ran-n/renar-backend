/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:05:47.248752
+ Revised: 	2026/12/25 19:30:17.548282
*/

//! Paired phones, from the QR code to a session.

use data_encoding::BASE64URL_NOPAD;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::pkcs8::EncodePublicKey;
use rqrr::PreparedImage;
use serde_json::{Value, json};

use super::browser::{fresh_code, header, text};
use super::{Browser, server};
use crate::running::{Answer, Running};

const HOST: &str = "renar.test:8443";

/// What the QR code in a page says, read as a phone's camera would.
fn scanned(page: &str) -> Value {
    let side = page.split("viewBox=\"0 0 ").nth(1).expect("a code");
    let side: usize = side
        .split(' ')
        .next()
        .expect("a side")
        .parse()
        .expect("a number");
    let dots = page.split("crispEdges\" d=\"").nth(1).expect("its dots");
    let dots = dots.split('"').next().expect("their end");
    let mut is_dark = vec![false; side * side];
    for dot in dots.split('M').skip(1) {
        let (x, rest) = dot.split_once(' ').expect("two numbers");
        let y = rest.split('h').next().expect("the second");
        let [x, y] = [x, y].map(|number| number.parse::<usize>().expect("a number"));
        is_dark[y * side + x] = true;
    }
    let scale = 4;
    let shade = |x: usize, y: usize| {
        if is_dark[y / scale * side + x / scale] {
            0
        } else {
            255
        }
    };
    let mut picture = PreparedImage::prepare_from_greyscale(side * scale, side * scale, shade);
    let grids = picture.detect_grids();
    let (_, said) = grids
        .first()
        .expect("one code")
        .decode()
        .expect("it is readable");
    serde_json::from_str(&said).expect("JSON")
}

pub struct Phone {
    key: SigningKey,
    id: i64,
}

fn read(answer: &Answer) -> Value {
    serde_json::from_slice(&answer.body).expect("JSON")
}

async fn say(server: &Running, step: &str, body: &Value) -> Answer {
    let call = format!("POST /admin/devices/{step}");
    let kind = "Content-Type: application/json\r\n";
    Browser::new(server)
        .send(&call, kind, &body.to_string())
        .await
}

impl Phone {
    pub fn new(seed: u8) -> Self {
        let key = SigningKey::from_slice(&[seed; 32]).expect("a made-up key");
        Self { key, id: 0 }
    }

    pub async fn pair(&mut self, server: &Running, code: &str) -> u16 {
        let key = self.key.verifying_key().to_public_key_der();
        let key = BASE64URL_NOPAD.encode(key.expect("its form").as_bytes());
        let body = json!({ "code": code, "name": "  <b>Pixel</b> ", "public_key": key });
        let answer = say(server, "pair", &body).await;
        self.id = read(&answer)["device_id"].as_i64().unwrap_or_default();
        answer.status
    }

    pub async fn challenge(&self, server: &Running) -> String {
        let answer = say(server, "challenge", &json!({ "device_id": self.id })).await;
        assert_eq!(answer.status, 200);
        read(&answer)["challenge"]
            .as_str()
            .expect("a text")
            .to_owned()
    }

    pub async fn answer(&self, server: &Running, (challenge, host): (&str, &str)) -> Answer {
        let text = format!("renar-admin-phone\0{host}\0{}\0{challenge}", self.id);
        let signature: Signature = self.key.sign(text.as_bytes());
        let signature = BASE64URL_NOPAD.encode(signature.to_der().as_bytes());
        let body = json!({ "device_id": self.id, "challenge": challenge, "signature": signature });
        say(server, "session", &body).await
    }
}

pub async fn pairing_code(browser: &Browser<'_>) -> String {
    let code = format!("code={}", fresh_code(browser.server).await);
    let page = browser.post("/admin/devices/pair-code", &code).await;
    assert_eq!(
        (page.status, header(&page, "cache-control")),
        (200, "no-store, no-transform")
    );
    let said = scanned(&text(&page));
    assert_eq!(said["v"], 1);
    assert_eq!(said["server"], format!("http://{HOST}/admin"));
    said["code"].as_str().expect("a text").to_owned()
}

#[tokio::test]
async fn a_phone_is_paired_signs_in_and_is_cut_off() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let code = pairing_code(&browser).await;
    let mut phone = Phone::new(7);
    assert_eq!(phone.pair(&server, &code).await, 200);
    assert_eq!(
        Phone::new(8).pair(&server, &code).await,
        401,
        "a code is good once"
    );
    let list = text(&browser.get("/admin/devices").await);
    assert!(list.contains("&lt;b&gt;Pixel&lt;/b&gt;") && !list.contains("<b>Pixel"));
    let challenge = phone.challenge(&server).await;
    let opened = phone.answer(&server, (&challenge, HOST)).await;
    assert_eq!((opened.status, read(&opened)), (200, json!({ "ok": true })));
    let its_own = Browser::new(&server);
    let cookie = header(&opened, "set-cookie");
    let cookie = cookie.trim_start_matches("renar_admin=").split(';').next();
    *its_own.cookie.borrow_mut() = cookie.expect("a session").to_owned();
    assert_eq!(its_own.get("/admin").await.status, 200);
    let again = phone.answer(&server, (&challenge, HOST)).await;
    assert_eq!(again.status, 401, "a challenge is good once");
    let remove = format!("/admin/devices/{}/remove", phone.id);
    assert_eq!(browser.post(&remove, "").await.status, 303);
    assert_eq!(its_own.get("/admin").await.status, 303);
    let challenge = phone.challenge(&server).await;
    assert_eq!(phone.answer(&server, (&challenge, HOST)).await.status, 401);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_new_phone_is_named_until_its_owner_confirms_it() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let mut phone = Phone::new(7);
    let code = pairing_code(&browser).await;
    assert_eq!(phone.pair(&server, &code).await, 200);
    let challenge = phone.challenge(&server).await;
    let opened = phone.answer(&server, (&challenge, HOST)).await;
    let its_own = Browser::new(&server);
    let cookie = header(&opened, "set-cookie").trim_start_matches("renar_admin=");
    *its_own.cookie.borrow_mut() = cookie.split(';').next().expect("one").to_owned();
    let notice = "New phone paired: &lt;b&gt;Pixel&lt;/b&gt;";
    let known = format!("/admin/devices/{}/acknowledge", phone.id);
    // The phone can't hide its own notice without a code; the owner's session needs none.
    let page = text(&its_own.get("/admin").await);
    assert!(page.contains(notice) && page.contains(r#"class="notice-code""#));
    assert_eq!(its_own.post(&known, "").await.status, 401);
    let page = text(&browser.get("/admin").await);
    assert!(page.contains(notice) && !page.contains(r#"class="notice-code""#));
    let confirmed = browser.post(&known, "").await;
    assert_eq!(
        (confirmed.status, header(&confirmed, "location")),
        (303, "/admin/")
    );
    assert!(!text(&browser.get("/admin/").await).contains(notice));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn whatever_is_wrong_with_a_phone_gets_one_answer_and_is_an_offence() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let mut phone = Phone::new(7);
    let code = pairing_code(&browser).await;
    let bad_key = json!({ "code": code, "public_key": "AAAA" });
    let refused = say(&server, "pair", &bad_key).await;
    assert_eq!(
        (refused.status, read(&refused)),
        (401, json!({ "detail": "Refused" }))
    );
    let code = pairing_code(&browser).await;
    assert_eq!(phone.pair(&server, &code).await, 200);
    let challenge = phone.challenge(&server).await;
    let elsewhere = phone
        .answer(&server, (&challenge, "evil.example.com"))
        .await;
    assert_eq!(
        (elsewhere.status, header(&elsewhere, "set-cookie")),
        (401, "")
    );
    let challenge = phone.challenge(&server).await;
    let mut other = Phone::new(8);
    other.id = phone.id;
    assert_eq!(other.answer(&server, (&challenge, HOST)).await.status, 401);
    // A phone that isn't there gets a challenge all the same, which is never good.
    other.id = 999;
    let decoy = other.challenge(&server).await;
    assert_eq!(decoy.len(), challenge.len());
    assert_eq!(other.answer(&server, (&decoy, HOST)).await.status, 401);
    let strikes = server.schema.lines("SELECT count::text FROM strikes").await;
    assert!(strikes[0].contains('5'), "{strikes:?}");
    let ban = "UPDATE users SET banned = true WHERE id = 9";
    let challenge = phone.challenge(&server).await;
    server.schema.run(ban).await;
    assert_eq!(phone.answer(&server, (&challenge, HOST)).await.status, 401);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_account_has_five_phones_at_most() {
    let four = "INSERT INTO admin_devices (user_id, name, public_key, created_at)
        SELECT 9, 'a phone', '', now() FROM generate_series(1, 4)";
    let server = server(four).await;
    let browser = Browser::admin(&server).await;
    let codes = [pairing_code(&browser).await, pairing_code(&browser).await];
    assert_eq!(Phone::new(7).pair(&server, &codes[0]).await, 200);
    assert_eq!(Phone::new(8).pair(&server, &codes[1]).await, 401);
    let page = text(&browser.get("/admin/devices").await);
    assert!(page.contains("the most one account can pair") && page.contains("5 of 5"));
    server.stop().await.remove().await;
}
