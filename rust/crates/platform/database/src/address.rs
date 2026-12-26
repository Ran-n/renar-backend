/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 03:14:24.173280
+ Revised: 	2026/12/26 03:14:24.173280
*/

//! What `DATABASE_URL` says of the way to the database, and when that way needs TLS.

use std::net::IpAddr;

use renar_platform_settings::Secret;
use sqlx::ConnectOptions;
use sqlx::postgres::{PgConnectOptions, PgSslMode};
use url::Url;

/// The address isn't one of a Postgres database. It holds a password, so it isn't shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("DATABASE_URL isn't the address of a Postgres database")]
pub struct ConnectError;

/// What the address gives under one of these names, or else the environment, as sqlx reads them.
fn given(address: &Url, names: &[&str], variable: &str) -> Option<String> {
    let pairs = address.query_pairs();
    let last = pairs.filter(|(name, _)| names.contains(&name.as_ref()));
    let last = last.last().map(|(_, value)| value.into_owned());
    let given = last.or_else(|| std::env::var(variable).ok());
    given.filter(|value| !value.is_empty())
}

/// Whether the connection never leaves the computer: a unix socket or a loopback address. An
/// address of its own (`hostaddr`) counts before the host's name.
fn stays_here(options: &PgConnectOptions, address: &Url) -> bool {
    let host = options.get_host();
    if options.get_socket().is_some() || host.starts_with('/') {
        return true;
    }
    let is_loopback = |ip: IpAddr| ip.to_canonical().is_loopback();
    let direct = given(address, &["hostaddr"], "PGHOSTADDR");
    if let Some(ip) = direct.and_then(|ip| ip.parse().ok()) {
        return is_loopback(ip);
    }
    let host = host.trim_matches(['[', ']']);
    host.eq_ignore_ascii_case("localhost") || host.parse().is_ok_and(is_loopback)
}

/// Without a mode, sqlx tries TLS first and, unlike `PostgreSQL`'s own programs, gives up when that
/// fails. On the same computer TLS guards nothing, so it isn't tried there unless it is named.
pub fn options(address: &Secret) -> std::result::Result<PgConnectOptions, ConnectError> {
    // SQLAlchemy names its driver in the scheme: postgresql+psycopg://
    let (scheme, rest) = address.expose().split_once("://").ok_or(ConnectError)?;
    if !matches!(scheme.split('+').next(), Some("postgresql" | "postgres")) {
        return Err(ConnectError);
    }
    let address = Url::parse(&format!("{scheme}://{rest}")).map_err(|_| ConnectError)?;
    let mut options = PgConnectOptions::from_url(&address).map_err(|_| ConnectError)?;
    let named = given(&address, &["sslmode", "ssl-mode"], "PGSSLMODE");
    if named.is_none() && stays_here(&options, &address) {
        options = options.ssl_mode(PgSslMode::Disable);
    }
    Ok(options.disable_statement_logging())
}

/// The name `PostgreSQL`'s own programs have for when TLS is used.
pub fn sslmode(options: &PgConnectOptions) -> &'static str {
    match options.get_ssl_mode() {
        PgSslMode::Disable => "disable",
        PgSslMode::Allow => "allow",
        PgSslMode::Prefer => "prefer",
        PgSslMode::Require => "require",
        PgSslMode::VerifyCa => "verify-ca",
        PgSslMode::VerifyFull => "verify-full",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(address: &str) -> String {
        let options = options(&Secret::new(address.to_owned()));
        format!("{:?}", options.expect("an address").get_ssl_mode())
    }

    #[test]
    fn tls_is_off_only_where_nothing_leaves_the_computer() {
        for near in [
            "postgresql+psycopg://ana:x@127.0.0.1:5432/renar",
            "postgresql://127.8.9.1/renar",
            "postgresql://LocalHost/renar",
            "postgresql://[::1]/renar",
            "postgresql://[::ffff:127.0.0.1]/renar",
            "postgresql:///renar?host=/run/postgresql",
            "postgresql://%2Frun%2Fpostgresql/renar",
            "postgresql://db.example.org/renar?host=127.0.0.1",
            "postgresql://db.example.org/renar?hostaddr=127.0.0.1",
            "postgresql://127.0.0.1/renar?sslrootcert=/ca.pem",
        ] {
            assert_eq!(mode(near), "Disable", "{near}");
        }
        for far in [
            "postgresql://db.example.org/renar",
            "postgresql://192.0.2.1/renar",
            "postgresql://localhost.example.org/renar",
            "postgresql://127.0.0.1/renar?host=db.example.org",
            "postgresql://127.0.0.1/renar?hostaddr=203.0.113.5",
            "postgresql://127.0.0.1/renar?host%61ddr=203.0.113.5",
        ] {
            assert_eq!(mode(far), "Prefer", "{far}");
        }
    }

    #[test]
    fn an_address_that_names_a_mode_is_obeyed() {
        for (named, meant) in [
            ("sslmode=prefer", "Prefer"),
            ("sslmode=require", "Require"),
            ("ssl-mode=verify-full", "VerifyFull"),
            ("ssl%6Dode=verify-ca", "VerifyCa"),
            ("sslmode=disable&sslmode=require", "Require"),
        ] {
            assert_eq!(
                mode(&format!("postgresql://127.0.0.1/renar?{named}")),
                meant
            );
        }
        let far = "postgresql://db.example.org/renar?sslmode=disable";
        assert_eq!(mode(far), "Disable");
    }
}
