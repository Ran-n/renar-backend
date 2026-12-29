/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:56.166544
+ Revised: 	2026/12/29 17:07:28.277092
*/

//! The settings against what the Python server makes of the same environments (`contract/vectors/settings.json`).

mod key_file;
mod values;

use std::path::Path;

use renar_platform_settings::{Env, Settings};
use serde_json::{Map, Value};

use crate::values::values;

const TRIED: &str = include_str!("../../../../../contract/vectors/settings.json");

fn read(given: &[(&str, &str)]) -> Result<Settings, Vec<String>> {
    let env = Env::of(
        given
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
    );
    let refused = |refused: renar_platform_settings::Refused| {
        refused.0.into_iter().map(|problem| problem.name).collect()
    };
    Settings::read(env, Path::new("/srv/renar")).map_err(refused)
}

fn case(given: &Map<String, Value>) -> Result<Settings, Vec<String>> {
    let given = given
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str().expect("a text")));
    let address = ("DATABASE_URL", "postgresql+psycopg://u@127.0.0.1/d");
    read(&std::iter::once(address).chain(given).collect::<Vec<_>>())
}

/// Callers' addresses are compared in one form, so one in another would exempt nobody.
#[test]
fn addresses_let_off_are_kept_in_one_form() {
    let address = ("DATABASE_URL", "postgresql://u@127.0.0.1/d");
    let with = |given| read(&[address, ("EXEMPT_IPS", given)]);
    let given = r#"["::ffff:203.0.113.7", " 2001:DB8:0::7 "]"#;
    let exempt = with(given).expect("addresses").seeds.exempt_ips;
    assert_eq!(exempt, ["203.0.113.7", "2001:db8::7"]);
    for wrong in [r#"["203.0.113.0/24"]"#, r#"["127.0.0.1", "localhost"]"#] {
        let refused = with(wrong).expect_err("it is no address");
        assert_eq!(refused, ["EXEMPT_IPS"], "{wrong}");
    }
}

#[test]
fn an_environment_means_what_it_means_to_the_python_server() {
    let cases: Vec<Value> = serde_json::from_str(TRIED).expect("the recorded cases");
    for tried in cases {
        let answer = case(tried["env"].as_object().expect("an environment"));
        let Some(expected) = tried["values"].as_object() else {
            let refused = answer.expect_err(&tried["env"].to_string());
            let expected = tried["refused"].as_array().expect("the refused names");
            assert_eq!(
                refused.len(),
                expected.len(),
                "{}: {refused:?}",
                tried["env"]
            );
            continue;
        };
        let answer = answer.unwrap_or_else(|refused| panic!("{}: {refused:?}", tried["env"]));
        let answer = values(&answer);
        for (name, value) in expected.iter().filter(|(name, _)| !is_leftover(name)) {
            assert_eq!(answer.get(name), Some(value), "{name} of {}", tried["env"]);
        }
        assert_eq!(
            answer.len(),
            expected.keys().filter(|name| !is_leftover(name)).count(),
            "a setting is missing"
        );
    }
}

/// The retired login's names, which Rust keeps as a list of the ones still set.
fn is_leftover(name: &str) -> bool {
    matches!(
        name,
        "admin_username" | "admin_password_hash" | "admin_password" | "admin_totp_secret"
    )
}

#[test]
fn an_address_must_be_given() {
    assert_eq!(read(&[]).expect_err("no address"), ["DATABASE_URL"]);
}

const SECRET_NAMES: [&str; 13] = [
    "SECRET_KEY",
    "DATABASE_URL",
    "TMDB_API_KEY",
    "TVDB_API_KEY",
    "OPENSUBTITLES_API_KEY",
    "PROD_TURNSTILE_SECRET_KEY",
    "DEV_TURNSTILE_SECRET_KEY",
    "BREVO_API_KEY",
    "ADMIN_API_TOKEN",
    "INTERNAL_SERVICE_SECRET",
    "CF_ACCESS_PHONE_CLIENT_ID",
    "CF_ACCESS_PHONE_CLIENT_SECRET",
    "ADMIN_PASSWORD",
];

#[test]
fn a_secret_is_never_printed() {
    let hidden = "SENTINEL";
    let settings = read(&SECRET_NAMES.map(|name| (name, hidden))).expect("they are all fine");
    assert_eq!(settings.admin.leftover_login, ["ADMIN_PASSWORD"]);
    assert!(!format!("{settings:?}").contains(hidden));
    let refused = Settings::read(
        Env::of([("LOG_LEVEL".into(), hidden.into())]),
        Path::new("/"),
    );
    let refused = refused.expect_err("no such level");
    assert!(!refused.to_string().contains(hidden));
}

#[test]
fn a_key_anyone_could_guess_stops_the_server() {
    let forgeable = |key: &str| {
        let settings =
            read(&[("DATABASE_URL", "x"), ("SECRET_KEY", key)]).expect("it is read all the same");
        settings.forgeable_key().is_some()
    };
    assert!(
        read(&[("DATABASE_URL", "x")])
            .expect("defaults")
            .forgeable_key()
            .is_some()
    );
    assert!(forgeable("change-me-to-a-long-random-string"));
    assert!(forgeable(&"é".repeat(31)));
    assert!(!forgeable(&"é".repeat(32)));
}

#[test]
fn a_relative_folder_is_beside_the_server() {
    let settings = read(&[("DATABASE_URL", "x"), ("ADMIN_PATH", "/panel/")]).expect("defaults");
    assert!(settings.media_dir.starts_with("/srv/renar"));
    assert_eq!(
        settings.admin.key_file,
        Path::new("/srv/renar").join("admin.key")
    );
    assert_eq!(settings.admin.root(), "/panel");
    assert_eq!(
        read(&[("DATABASE_URL", "x"), ("ADMIN_PATH", "/")])
            .expect("fine")
            .admin
            .root(),
        "/admin"
    );
}

#[test]
fn the_server_listens_where_it_is_told() {
    let listen = |given: &[(&str, &str)]| {
        let given = [&[("DATABASE_URL", "x")], given].concat();
        read(&given).map(|settings| settings.listen.to_string())
    };
    assert_eq!(listen(&[]).expect("defaults"), "0.0.0.0:8000");
    let set = [("SERVER_HOST", "::1"), ("SERVER_PORT", "81")];
    assert_eq!(listen(&set).expect("both are fine"), "[::1]:81");
    for wrong in [("SERVER_HOST", "localhost"), ("SERVER_PORT", "0")] {
        assert_eq!(listen(&[wrong]).expect_err("it can't be"), [wrong.0]);
    }
}

#[test]
fn leaks_are_looked_for_through_a_proxy_that_resolves_names() {
    let leaks = |given: &[(&str, &str)]| {
        let given = [&[("DATABASE_URL", "x")], given].concat();
        read(&given).map(|settings| settings.leaks)
    };
    let none = leaks(&[]).expect("defaults");
    assert!(none.proxy_url.is_empty() && none.opensubtitles_api_key.is_empty());
    assert!(!none.xrel_enabled);
    let hidden = "socks5h://SENTINEL.example:1080";
    let set = leaks(&[("LEAKS_PROXY_URL", hidden), ("XREL_ENABLED", "true")]).expect("it is fine");
    assert_eq!(set.proxy_url.expose(), hidden);
    assert!(set.xrel_enabled && !format!("{set:?}").contains("SENTINEL"));
    for other in [
        "socks5://proxy.example:1080",
        "http://proxy.example",
        "proxy.example:1080",
    ] {
        let refused = leaks(&[("LEAKS_PROXY_URL", other)]);
        assert_eq!(
            refused.expect_err("it can't be"),
            ["LEAKS_PROXY_URL"],
            "{other}"
        );
    }
}

#[test]
fn how_many_connect_at_once_can_be_set() {
    let most = |given: &[(&str, &str)]| {
        let given = [&[("DATABASE_URL", "x")], given].concat();
        read(&given).map(|settings| {
            let database = settings.database_limits.connections;
            (settings.max_connections, database)
        })
    };
    assert_eq!(most(&[]).expect("defaults"), (2000, 15));
    let set = [
        ("SERVER_MAX_CONNECTIONS", "50000"),
        ("DB_MAX_CONNECTIONS", "1"),
    ];
    assert_eq!(most(&set).expect("both are fine"), (50_000, 1));
    for (name, _) in set {
        for wrong in ["0", "-1", "many", "4294967296"] {
            assert_eq!(most(&[(name, wrong)]).expect_err("it can't be"), [name]);
        }
    }
}
