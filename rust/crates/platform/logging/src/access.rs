/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.361208
+ Revised: 	2026/12/25 14:35:55.361208
*/

//! The lines that say which requests came in.

/// The target of request lines: `203.0.113.7:0 - "GET /health HTTP/1.1" 200`.
pub const ACCESS: &str = "access";

const SECRET: &str = "token=";
const HIDDEN: &str = "[redacted]";

fn is_word(char: char) -> bool {
    char.is_alphanumeric() || char == '_'
}

/// The line without the value of any `token` in a query.
#[must_use]
pub fn redacted(line: &str) -> String {
    let mut shown = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(SECRET) {
        let (before, value) = rest.split_at(at + SECRET.len());
        shown.push_str(before);
        rest = value;
        if before[..at].ends_with(['?', '&']) {
            shown.push_str(HIDDEN);
            let end = value.find(|char: char| char == '&' || char.is_whitespace());
            rest = &value[end.unwrap_or(value.len())..];
        }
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
