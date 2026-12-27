/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.361208
+ Revised: 	2026/12/27 21:29:41.721097
*/

//! The lines that say which requests came in.

/// The target of request lines: `203.0.113.7:0 - "GET /health HTTP/1.1" 200`.
pub const ACCESS: &str = "access";

/// What a query may carry that is nobody else's business: secrets, names, addresses, and what
/// somebody looks for.
const PRIVATE: [&str; 5] = ["token", "username", "email", "q", "search"];
const HIDDEN: &str = "[redacted]";

/// Whether a query's parameter is private, also when some of its letters are written as `%71`.
fn is_private(name: &str) -> bool {
    let mut bytes = name.bytes();
    let plain: Vec<u8> = std::iter::from_fn(|| {
        let byte = bytes.next()?;
        let mut ahead = bytes.clone();
        let mut digit = || char::from(ahead.next()?).to_digit(16);
        let code = (byte == b'%').then(|| Some(digit()? * 16 + digit()?));
        let Some(code) = code.flatten().and_then(|code| u8::try_from(code).ok()) else {
            return Some(byte);
        };
        bytes.nth(1);
        Some(code)
    })
    .collect();
    PRIVATE.iter().any(|private| private.as_bytes() == plain)
}

fn is_word(char: char) -> bool {
    char.is_alphanumeric() || char == '_'
}

/// The line without the values that a query has of anything private.
#[must_use]
pub fn redacted(line: &str) -> String {
    let mut shown = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(['?', '&']) {
        let (before, parameter) = rest.split_at(at + 1);
        shown.push_str(before);
        let is_end = |char: char| char == '&' || char.is_whitespace();
        let end = parameter.find(is_end).unwrap_or(parameter.len());
        let (parameter, after) = parameter.split_at(end);
        match parameter.split_once('=') {
            Some((name, _)) if is_private(name) => {
                shown.push_str(name);
                shown.push('=');
                shown.push_str(HIDDEN);
            }
            _ => shown.push_str(parameter),
        }
        rest = after;
    }
    shown + rest
}

/// Whether the line is one of the many the app causes on a timer or in bulk: the console leaves
/// them out, the file keeps them.
#[must_use]
pub fn is_quiet(line: &str) -> bool {
    let after = |start: &'static str| {
        line.match_indices(start)
            .map(|(at, _)| &line[at + start.len()..])
    };
    let word_next = |rest: &str| rest.starts_with(is_word);
    let import_status = |rest: &str| {
        let rest = rest.trim_start_matches(is_word);
        rest.strip_prefix("/status")
            .is_some_and(|rest| !word_next(rest))
    };
    after("/auth/me").any(|rest| !word_next(rest))
        || after("/images/")
            .chain(after("/auth/turnstile-token/"))
            .any(word_next)
        || after("/import/").any(import_status)
}
