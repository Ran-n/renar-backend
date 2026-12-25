/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:24:18.036268
+ Revised: 	2026/12/26 00:24:18.036268
*/

//! Getting a release's program: only one that is signed as what it says it is stays on the disk.

use std::path::PathBuf;

use renar_fake_service::{Canned, FakeService, Received};
use renar_outside_forges::{
    BadSignature, Forges, Keys, NoProgram, NotFetched, Release, Statement, program_name,
};
use renar_test_release::{forged_signature, public_key, signature, statement, sum_file};

const PROGRAM: &[u8] = b"an invented program";

/// What the forge has under `/program`, `/sum` and `/signature`.
struct Files {
    program: &'static [u8],
    sum: String,
    signature: String,
}

impl Files {
    fn good() -> Self {
        let name = program_name("1.2.3");
        Self {
            program: PROGRAM,
            sum: sum_file(&name, PROGRAM),
            signature: signature(&statement("1.2.3", &name, PROGRAM), PROGRAM),
        }
    }

    async fn served(self) -> FakeService {
        let answer = move |asked: &Received| match asked.path.as_str() {
            "/program" => Canned::new(200, "application/octet-stream", self.program),
            "/sum" => Canned::new(200, "text/plain", self.sum.clone()),
            "/signature" => Canned::new(200, "text/plain", self.signature.clone()),
            _ => Canned::new(404, "text/plain", ""),
        };
        FakeService::start(answer).await.expect("a port")
    }
}

fn release(tag: &str, forge: &str) -> Release {
    let name = program_name(tag.trim_start_matches('v'));
    let file = |end: &str, path: &str| (format!("{name}{end}"), format!("{forge}/{path}"));
    Release {
        tag: tag.to_owned(),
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

/// Where a test downloads to; the file is gone when the test is over.
struct Place(PathBuf);

impl Place {
    fn new(test: &str) -> Self {
        let name = format!("renar-forges-{}-{test}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        drop(std::fs::remove_file(&self.0));
    }
}

/// Fetches the program of what a forge has, and says what it was asked for.
async fn fetched(files: Files, place: &Place) -> (Result<String, NotFetched>, Vec<String>) {
    let forge = files.served().await;
    let program = release("v1.2.3", forge.address()).program();
    let program = program.expect("all three files");
    let keys = Keys::read(&public_key());
    let fetched = Forges::default().fetch(&program, &keys, &place.0).await;
    let asked = forge.received().into_iter().map(|asked| asked.path);
    (fetched, asked.collect())
}

#[tokio::test]
async fn a_signed_program_is_kept() {
    let place = Place::new("signed");
    let (hash, asked) = fetched(Files::good(), &place).await;
    let expected = blake3::hash(PROGRAM).to_hex().to_string();
    assert_eq!(hash.expect("it is good"), expected);
    assert_eq!(std::fs::read(&place.0).expect("the file"), PROGRAM);
    assert_eq!(asked, ["/sum", "/signature", "/program"]);
}

#[tokio::test]
async fn a_forged_or_borrowed_signature_is_refused_before_the_download() {
    let name = program_name("1.2.3");
    let says = statement("1.2.3", &name, PROGRAM);
    let borrowed = |comment: &str| signature(comment, PROGRAM);
    let wrong = [
        forged_signature(&says, PROGRAM),
        borrowed(&statement("1.2.2", &name, PROGRAM)),
        borrowed(&statement("1.2.3", "renar_backend-1.2.3.tar.gz", PROGRAM)),
        borrowed(&statement("1.2.3", &name, b"another")),
        borrowed(&says).replace("1.2.3", "1.2.4"),
        "nothing".to_owned(),
    ];
    for signature in wrong {
        let place = Place::new("forged");
        let files = Files {
            signature,
            ..Files::good()
        };
        let (fetched, asked) = fetched(files, &place).await;
        assert!(
            matches!(fetched, Err(NotFetched::Signature(_))),
            "{fetched:?}"
        );
        assert_eq!(asked, ["/sum", "/signature"]);
        assert!(!place.0.exists());
    }
}

#[tokio::test]
async fn a_program_with_another_content_isnt_kept() {
    let place = Place::new("damaged");
    let files = Files {
        program: b"something else",
        ..Files::good()
    };
    let (fetched, _) = fetched(files, &place).await;
    assert!(matches!(fetched, Err(NotFetched::Damaged(_))));
    assert!(!place.0.exists());
    let files = Files {
        sum: "what?".to_owned(),
        ..Files::good()
    };
    let refused = self::fetched(files, &place).await.0;
    assert!(matches!(refused, Err(NotFetched::Sumless(_))));
}

#[tokio::test]
async fn a_file_that_isnt_there_or_cant_be_saved_is_told() {
    let place = Place::new("absent");
    let program = release("v1.2.3", "http://127.0.0.1:9").program();
    let keys = Keys::read(&public_key());
    let forges = Forges::default();
    let away = forges
        .fetch(&program.expect("a program"), &keys, &place.0)
        .await;
    assert!(matches!(away, Err(NotFetched::Unanswered(_, _))));
    let nowhere = Place(place.0.join("no/such/folder"));
    let unsaved = fetched(Files::good(), &nowhere).await.0;
    assert!(matches!(unsaved, Err(NotFetched::Disk(_))));
}

#[test]
fn a_release_must_have_all_of_it() {
    let whole = release("v1.2.3", "https://forge.example.org");
    assert_eq!(whole.program().expect("a program").version, "1.2.3");
    let without = |file: usize| {
        let mut release = whole.clone();
        release.files.remove(file);
        release.program().expect_err("a file is missing")
    };
    assert!(matches!(without(0), NoProgram::Missing(_, _)));
    assert!(matches!(without(1), NoProgram::Missing(_, _)));
    assert!(matches!(without(2), NoProgram::Unsigned(_)));
    let odd = release("v1.2/../3", "https://forge.example.org").program();
    assert!(matches!(odd, Err(NoProgram::Unversioned(_))));
}

/// Made by `release_signature.sign`, with which releases are signed.
#[test]
fn a_signature_of_the_signing_tool_is_understood() {
    let made = include_str!("../../../../contract/vectors/release.json");
    let made: serde_json::Value = serde_json::from_str(made).expect("the recorded signature");
    let text = |name: &str| made[name].as_str().expect("a text");
    let keys = Keys::read(text("public_key"));
    let says = Statement {
        version: text("version"),
        file: text("file"),
        blake3: text("blake3"),
    };
    let signed = keys.check(text("minisig"), says).expect("it is good");
    let hash = data_encoding::HEXLOWER.decode(text("blake2b").as_bytes());
    let mut hash = hash.expect("a hash");
    signed.is_of(&hash).expect("the same file");
    hash[0] ^= 1;
    assert_eq!(signed.is_of(&hash), Err(BadSignature::OtherFile));
    let stranger = Keys::built_in().check(text("minisig"), says);
    assert!(matches!(stranger, Err(BadSignature::Stranger)));
}
