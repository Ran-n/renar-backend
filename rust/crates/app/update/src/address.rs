/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 01:46:40.132751
+ Revised: 	2026/12/26 03:14:41.664511
*/

//! The database's address for `PostgreSQL`'s own programs: without its password, because other
//! accounts of the computer see the arguments of a program, but not its environment, and with the
//! server's choice about TLS, so that they don't make another.

use percent_encoding::percent_decode_str;
use renar_platform_settings::Secret;
use url::Url;

/// `DATABASE_URL` can't be used here. It holds a password, so it isn't shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("DATABASE_URL isn't an address that PostgreSQL's own programs understand")]
pub struct NotAnAddress;

fn decoded(text: &str) -> Result<String, NotAnAddress> {
    let text = percent_decode_str(text).decode_utf8();
    text.map(Into::into).map_err(|_| NotAnAddress)
}

/// Takes the last `password=` out of the query, where it counts for more than the one before the
/// host, and every other with it, and gives it this `sslmode` instead of its own.
fn from_query(url: &mut Url, sslmode: &str) -> Result<Option<String>, NotAnAddress> {
    let query = url.query().unwrap_or_default();
    let mut password = None;
    let mut others = Vec::new();
    for part in query.split('&').filter(|part| !part.is_empty()) {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        match decoded(name)?.as_str() {
            // The server reads a plus here as a space, and gets in with that.
            "password" => password = Some(decoded(&value.replace('+', " "))?),
            // Both are names of it to the server, but not to the programs.
            "sslmode" | "ssl-mode" => {}
            // Nothing takes this one but an argument.
            "sslpassword" => return Err(NotAnAddress),
            _ => others.push(part),
        }
    }
    let sslmode = format!("sslmode={sslmode}");
    others.push(&sslmode);
    let others = others.join("&");
    url.set_query(Some(&others));
    Ok(password)
}

/// The address, with this `sslmode`, and its password.
pub fn parted(address: &Secret, sslmode: &str) -> Result<(String, Option<Secret>), NotAnAddress> {
    let (_, rest) = address.expose().split_once("://").ok_or(NotAnAddress)?;
    let mut url = Url::parse(&format!("postgresql://{rest}")).map_err(|_| NotAnAddress)?;
    let before_host = url.password().map(decoded);
    let password = match (from_query(&mut url, sslmode)?, before_host) {
        (Some(password), _) => Some(password),
        (None, Some(password)) => Some(password?),
        (None, None) => None,
    };
    if url.password().is_some() {
        url.set_password(None).map_err(|()| NotAnAddress)?;
    }
    Ok((url.into(), password.map(Secret::new)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(address: &str) -> Option<(String, Option<String>)> {
        let (address, password) = parted(&Secret::new(address.to_owned()), "prefer").ok()?;
        Some((
            address,
            password.map(|password| password.expose().to_owned()),
        ))
    }

    #[test]
    fn a_password_leaves_the_address() {
        let place = "127.0.0.1:5432/renar?options=-cx%3Dy";
        let address = format!("postgresql+psycopg://renar:{}@{place}", "a%2Fb%40c");
        let (address, password) = read(&address).expect("an address");
        assert_eq!(
            address,
            format!("postgresql://renar@{place}&sslmode=prefer")
        );
        assert_eq!(password.as_deref(), Some("a/b@c"));
        let socket = "postgresql:///renar?host=/run/postgresql";
        let (address, password) = read(socket).expect("an address");
        assert_eq!(
            (address, password),
            (format!("{socket}&sslmode=prefer"), None)
        );
        assert!(read("renar").is_none());
    }

    #[test]
    fn one_in_the_query_leaves_it_too() {
        let start = "postgresql://renar@127.0.0.1/renar";
        for (query, left, password) in [
            ("password=a%2Bb+c", "?", "a+b c"),
            ("sslmode=require&password=x&port=1", "?port=1&", "x"),
            ("pass%77ord=x&password=last", "?", "last"),
        ] {
            let read = read(&format!("{start}?{query}")).expect("an address");
            let left = format!("{start}{left}sslmode=prefer");
            assert_eq!(read, (left, Some(password.to_owned())));
        }
        assert!(read(&format!("{start}?sslpassword=x")).is_none());
    }
}
