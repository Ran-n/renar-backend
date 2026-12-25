/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.820901
+ Revised: 	2026/12/25 15:41:05.362798
*/

//! What Brevo is sent, and what becomes of a letter, against a stand-in of this PC.

use renar_fake_service::{Canned, FakeService};
use renar_outside_mail::{Brevo, Letter, MailStatus, Mailer, Sender};
use renar_platform_settings::Secret;
use serde_json::{Value, json};

fn letter() -> Letter {
    Letter {
        from: Sender {
            name: "Renar".to_owned(),
            address: "hello@example.org".to_owned(),
        },
        to: "amberfox@example.org".to_owned(),
        subject: "Your code".to_owned(),
        html: "<p>123456</p>".to_owned(),
        text: "123456".to_owned(),
    }
}

async fn sent(key: &str, status: u16) -> (MailStatus, FakeService) {
    let service = FakeService::start(move |_| Canned::json(status, &json!({})))
        .await
        .expect("a port");
    let brevo = Brevo::at(service.address(), Secret::new(key.to_owned()));
    (brevo.send(letter()).await, service)
}

#[tokio::test]
async fn a_letter_is_sent_as_the_service_wants_it() {
    let (status, service) = sent("a made-up key", 201).await;
    assert_eq!(status, MailStatus::Sent);
    let received = service.received();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].header("api-key"), "a made-up key");
    let body: Value = serde_json::from_slice(&received[0].body).expect("JSON");
    let expected = json!({
        "sender": { "name": "Renar", "email": "hello@example.org" },
        "to": [{ "email": "amberfox@example.org" }],
        "subject": "Your code",
        "htmlContent": "<p>123456</p>",
        "textContent": "123456",
    });
    assert_eq!(body, expected);
}

#[tokio::test]
async fn a_refusal_or_a_missing_key_is_told_and_never_fails() {
    assert_eq!(sent("a made-up key", 401).await.0, MailStatus::Failed);
    let (status, service) = sent("", 201).await;
    assert_eq!(status, MailStatus::NotConfigured);
    assert!(
        service.received().is_empty(),
        "nothing is asked without a key"
    );
    let nowhere = Brevo::at(
        "http://127.0.0.1:9/",
        Secret::new("a made-up key".to_owned()),
    );
    assert_eq!(nowhere.send(letter()).await, MailStatus::Failed);
}
