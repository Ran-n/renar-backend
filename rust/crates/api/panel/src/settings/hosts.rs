/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:34:03.501919
+ Revised: 	2026/12/26 20:20:29.407773
*/

//! The two settings that are lists, typed as one text with commas.
//!
//! What was stored before stays as it is, so an old unusual entry never keeps the rest of the
//! page from being saved.

use renar_api_statistics::canonical_address;
use renar_model_auth::strip;

/// The entries of a text with commas.
pub fn entries(typed: &str) -> impl Iterator<Item = &str> {
    typed
        .split(',')
        .map(strip)
        .filter(|entry| !entry.is_empty())
}

/// A text as Python writes it in a message: between the quotes that need the fewest escapes.
#[must_use]
pub fn quoted(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut written = String::from(quote);
    for sign in text.chars() {
        match sign {
            '\n' => written.push_str("\\n"),
            '\r' => written.push_str("\\r"),
            '\t' => written.push_str("\\t"),
            '\\' => written.push_str("\\\\"),
            sign if sign == quote => written.extend(['\\', sign]),
            sign if sign.is_control() => {
                let code = u32::from(sign);
                written.extend(["\\x".to_owned(), format!("{code:02x}")]);
            }
            sign => written.push(sign),
        }
    }
    written.push(quote);
    written
}

fn is_host_part(part: &str) -> bool {
    let is_edge = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_alphanumeric);
    let bytes = part.as_bytes();
    (1..=63).contains(&bytes.len())
        && is_edge(bytes.first())
        && is_edge(bytes.last())
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
}

/// Host names without a port or a path, which the `Host` of a request would never match.
pub fn checked_hosts(typed: &str, stored: &[&str]) -> Result<Vec<String>, String> {
    let check = |entry: &str| {
        let is_host = entry.len() <= 253 && entry.split('.').all(is_host_part);
        if is_host || stored.contains(&entry) {
            Ok(entry.to_owned())
        } else {
            let entry = quoted(entry);
            Err(format!(
                "Turnstile dev hostnames: {entry} isn't a host name"
            ))
        }
    };
    entries(typed).map(check).collect()
}

/// Addresses in the one form that clients' addresses are compared in.
pub fn checked_addresses(typed: &str, stored: &[&str]) -> Result<Vec<String>, String> {
    let check = |entry: &str| {
        if stored.contains(&entry) {
            return Ok(entry.to_owned());
        }
        canonical_address(entry)
            .ok_or_else(|| format!("Exempt IPs: {} isn't an IP address", quoted(entry)))
    };
    entries(typed).map(check).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_bare() {
        let read = |typed: &str| checked_hosts(typed, &["old:80"]);
        let expected = vec!["api.dev.example".to_owned(), "old:80".to_owned()];
        assert_eq!(read(" api.dev.example ,, old:80,"), Ok(expected));
        for bad in ["a:80", "a/b", "-a.b", "a..b", "a_b", &"a".repeat(64)] {
            let told = format!("Turnstile dev hostnames: '{bad}' isn't a host name");
            assert_eq!(read(bad), Err(told));
        }
        assert_eq!(read(""), Ok(Vec::new()));
    }

    #[test]
    fn an_address_is_written_in_its_one_form() {
        let read = |typed: &str| checked_addresses(typed, &["192.0.2.0/24"]);
        let expected = vec!["::1".to_owned(), "192.0.2.0/24".to_owned()];
        assert_eq!(read("0:0:0:0:0:0:0:1, 192.0.2.0/24"), Ok(expected));
        let told = "Exempt IPs: \"it's\" isn't an IP address".to_owned();
        assert_eq!(read("it's"), Err(told));
    }

    #[test]
    fn a_text_is_quoted_as_python_quotes_it() {
        for (text, expected) in [
            ("a", "'a'"),
            ("a'b", "\"a'b\""),
            ("a'\"b", "'a\\'\"b'"),
            ("a\\b\tc\u{1}", "'a\\\\b\\tc\\x01'"),
        ] {
            assert_eq!(quoted(text), expected);
        }
    }
}
