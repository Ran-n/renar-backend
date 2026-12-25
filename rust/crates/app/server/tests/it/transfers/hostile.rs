/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.306089
+ Revised: 	2026/12/25 19:45:13.743209
*/

//! Files made to do harm: each is refused, soon, and the server goes on.

use std::time::Instant;

use serde_json::{Value, json};
use sevenz_rust2::encoder_options::{EncoderOptions, Lzma2Options};
use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod};

use super::{PLAIN, import, read, renar, run, send, server, seven, upload, zipped};

const MIB: usize = 1024 * 1024;
const TOO_LARGE: &str = "This file is too large to import.";
const DAMAGED: &str = "This file is damaged and can't be read.";
const TWICE: &str = "This file is damaged: it holds the same file twice.";

fn refusal(status: u16, why: &str) -> (u16, Value) {
    (status, json!({"detail": why}))
}

/// A 7z of the two files every export has and one more, packed by these methods.
fn packed(methods: Vec<EncoderConfiguration>, (name, content): (&str, &[u8])) -> Vec<u8> {
    let to = std::io::Cursor::new(Vec::new());
    let mut archive = ArchiveWriter::new(to).expect("an archive");
    archive.set_content_methods(methods);
    let manifest = br#"{"format": "renar-export", "version": 3}"#;
    for (name, content) in [
        ("manifest.json", &manifest[..]),
        ("profile.json", b"{}"),
        (name, content),
    ] {
        let entry = ArchiveEntry::new_file(name);
        archive
            .push_archive_entry(entry, Some(content))
            .expect("a file");
    }
    archive.finish().expect("an end").into_inner()
}

#[tokio::test]
async fn a_seven_zip_that_unpacks_to_too_much_is_refused_by_what_it_says_and_by_what_comes_out() {
    let server = server("").await;
    let mut bomb = ArchiveWriter::new(std::io::Cursor::new(Vec::new())).expect("an archive");
    let mut filled = std::io::Read::take(std::io::repeat(b' '), 520 * 1024 * 1024);
    let files: [(&str, &mut dyn std::io::Read); 2] = [
        ("profile.json", &mut b"{}".as_slice()),
        ("images/a.jpg", &mut filled),
    ];
    for (name, content) in files {
        let packed_in = bomb.push_archive_entry(ArchiveEntry::new_file(name), Some(content));
        packed_in.expect("a file");
    }
    let bomb = bomb.finish().expect("an end").into_inner();
    assert!(bomb.len() < MIB, "{} bytes", bomb.len());
    assert_eq!(send(&server, PLAIN, &bomb).await, refusal(413, TOO_LARGE));
    // More than is read at once, though less than an archive may hold.
    let library = [b"[", &vec![b' '; 65 * MIB][..], b"]"].concat();
    let library = packed(
        vec![EncoderMethod::LZMA2.into()],
        ("library.json", &library),
    );
    let told = run(&server, PLAIN, &library).await;
    assert_eq!(
        (&told["stage"], &told["error"]),
        (&json!("Failed"), &json!(TOO_LARGE))
    );
    // Many values weigh far more than their bytes.
    let library = format!("[{}0]", "0,".repeat(2_000_000));
    let library = packed(
        vec![EncoderMethod::LZMA2.into()],
        ("library.json", library.as_bytes()),
    );
    assert_eq!(
        run(&server, PLAIN, &library).await["error"],
        json!(TOO_LARGE)
    );
    import(&server, PLAIN, &renar(&json!({}))).await;
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_seven_zip_of_too_many_files_or_of_one_twice_is_refused() {
    let server = server("").await;
    let names: Vec<String> = (0..50_001).map(|number| format!("{number}")).collect();
    let mut many: Vec<(&str, &[u8])> = names.iter().map(|name| (name.as_str(), &b""[..])).collect();
    many.push(("profile.json", b"{}"));
    assert_eq!(
        send(&server, PLAIN, &seven(&many)).await,
        refusal(413, TOO_LARGE)
    );
    let twice = seven(&[
        ("profile.json", b"{}"),
        ("profile.json", b"{\"theme\": \"dark\"}"),
    ]);
    assert_eq!(send(&server, PLAIN, &twice).await, refusal(422, TWICE));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_seven_zip_packed_another_way_or_with_a_huge_dictionary_is_refused() {
    let server = server("").await;
    let mut huge = Lzma2Options::from_level(1);
    huge.set_dictionary_size(256 * 1024 * 1024);
    let huge =
        EncoderConfiguration::new(EncoderMethod::LZMA2).with_options(EncoderOptions::Lzma2(huge));
    // No more of a dictionary is made than there is to unpack, so this one needs a large file.
    let library = [b"[", &vec![b' '; 40 * MIB][..], b"]"].concat();
    let library = packed(vec![huge], ("library.json", &library));
    let told = run(&server, PLAIN, &library).await;
    assert_eq!(told["error"], json!(TOO_LARGE));
    let twice = vec![EncoderMethod::LZMA2.into(), EncoderMethod::LZMA2.into()];
    for methods in [
        twice,
        vec![
            EncoderMethod::DELTA_FILTER.into(),
            EncoderMethod::LZMA2.into(),
        ],
    ] {
        let file = packed(methods, ("library.json", b"[]"));
        let (status, told) = send(&server, PLAIN, &file).await;
        assert!(matches!(status, 422), "{status} {told}");
    }
    for methods in [
        vec![EncoderMethod::COPY.into()],
        vec![EncoderMethod::LZMA.into()],
    ] {
        import(&server, PLAIN, &packed(methods, ("library.json", b"[]"))).await;
    }
    server.stop().await.remove().await;
}

/// Each byte of a small archive changed, and each place it may be cut off at: whatever the reader
/// makes of it, it answers, and the server is there afterwards.
#[tokio::test]
async fn no_damage_to_an_archive_stops_the_server() {
    let server = server("").await;
    let begun = Instant::now();
    let table = b"tv_show_id,tv_show_name\n,\n";
    let good = [
        renar(&json!({})),
        zipped(&[("gdpr-data/user_tv_show_data.csv", table)]),
    ];
    let every = good
        .iter()
        .flat_map(|good| (0..good.len()).map(move |place| (good, place)));
    for (good, place) in every {
        let mut damaged = good.clone();
        damaged[place] ^= 0xFF;
        if place % 4 == 0 {
            damaged.truncate(place);
        }
        let (status, told) = send(&server, PLAIN, &damaged).await;
        let is_answered = matches!(status, 202 | 409 | 413 | 422);
        assert!(is_answered, "{place} of {}: {status} {told}", good.len());
    }
    assert!(begun.elapsed().as_secs() < 50, "{:?}", begun.elapsed());
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_zip_that_unpacks_to_too_much_is_refused() {
    let server = server("").await;
    let table = "gdpr-data/user_tv_show_data.csv";
    let bomb = zipped(&[(table, &vec![b'a'; 65 * MIB])]);
    assert!(bomb.len() < MIB, "{} bytes", bomb.len());
    assert_eq!(run(&server, PLAIN, &bomb).await["error"], json!(TOO_LARGE));
    // One that lies: the size its list gives is 16 bytes.
    let mut liar = zipped(&[(table, &vec![b'a'; MIB])]);
    let list = liar
        .windows(4)
        .position(|four| four == b"PK\x01\x02")
        .expect("a list");
    liar[list + 24..list + 28].copy_from_slice(&16_u32.to_le_bytes());
    assert_eq!(run(&server, PLAIN, &liar).await["error"], json!(DAMAGED));
    let commas = [b"tv_show_id\n", &vec![b','; 6 * MIB][..]].concat();
    assert_eq!(
        run(&server, PLAIN, &zipped(&[(table, &commas)])).await["error"],
        json!(TOO_LARGE)
    );
    let rows = format!("tv_show_id\n{}", "1\n".repeat(450_000));
    let rows = zipped(&[(table, rows.as_bytes())]);
    assert_eq!(run(&server, PLAIN, &rows).await["error"], json!(TOO_LARGE));
    let open = format!("tv_show_id\n\"{}", "1\n".repeat(5 * MIB));
    let open = zipped(&[(table, open.as_bytes())]);
    assert_eq!(run(&server, PLAIN, &open).await["error"], json!(DAMAGED));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_zip_of_too_many_files_or_damaged_tables_is_refused() {
    let server = server("").await;
    let names: Vec<String> = (0..50_001).map(|number| format!("{number}")).collect();
    let many: Vec<(&str, &[u8])> = names.iter().map(|name| (name.as_str(), &b""[..])).collect();
    assert_eq!(
        send(&server, PLAIN, &zipped(&many)).await,
        refusal(413, TOO_LARGE)
    );
    let table = "gdpr-data/user_tv_show_data.csv";
    let keyless = zipped(&[(table, b"tv_show_name\nDark\n")]);
    assert_eq!(run(&server, PLAIN, &keyless).await["error"], json!(DAMAGED));
    let mut twice = zipped(&[
        (table, b"tv_show_id\n"),
        ("gdpr-data/user_tv_show_dat2.csv", b""),
    ]);
    let mut from = 0;
    while let Some(place) = twice[from..].windows(4).position(|four| four == b"dat2") {
        from += place;
        twice[from + 3] = b'a';
    }
    assert_eq!(run(&server, PLAIN, &twice).await["error"], json!(TWICE));
    server.stop().await.remove().await;
}

/// The names in an archive are only ever compared: none of them is where something is written.
#[tokio::test]
async fn a_name_that_leads_out_of_the_archive_leads_nowhere() {
    let server = server("").await;
    let outside = "../../../outside.json";
    let file = seven(&[
        (
            "manifest.json",
            br#"{"format": "renar-export", "version": 3}"#,
        ),
        ("profile.json", br#"{"avatar": "../../../outside.json"}"#),
        (outside, b"{}"),
        ("images/../../outside.jpg", b"{}"),
    ]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done, json!({"pictures_skipped": 1}));
    assert!(!std::env::temp_dir().join("outside.json").exists());
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_file_or_a_form_that_is_too_long_is_refused() {
    let server = server("").await;
    let too_long = send(&server, PLAIN, &vec![0; 200 * MIB + 1]).await;
    assert_eq!(too_long, refusal(413, "File too large"));
    // The start of a part is kept until it is whole, and this one has no end.
    let name = "x".repeat(4 * MIB);
    let endless = upload(PLAIN, b"", &[(&name, "")]);
    let told = read(&server.send(&endless).await);
    let unreadable = refusal(400, "There was an error parsing the body");
    assert_eq!(told, unreadable);
    // A field nobody asked for costs nothing, one that is too long is refused all the same.
    let long = "x".repeat(MIB + 1);
    let told = read(&server.send(&upload(PLAIN, b"", &[("a", &long)])).await);
    assert_eq!(told, refusal(400, "Part exceeded maximum size of 1024KB."));
    import(&server, PLAIN, &renar(&json!({}))).await;
    server.stop().await.remove().await;
}
