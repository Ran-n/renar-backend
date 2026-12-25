/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:54.834061
+ Revised: 	2026/12/25 17:09:54.834061
*/

//! A text as Python's `repr` writes it, which some answers quote.

use std::fmt::Write;

/// Whether Python writes this character as it is.
fn is_printable(one: char) -> bool {
    let shown = format!("{:?}", format!("a{one}"));
    one == '\'' || one == '"' || one == '\\' || !shown.contains("\\u{")
}

/// The text between quotes: single ones, unless it has one and no double one.
#[must_use]
pub fn quoted(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for one in text.chars() {
        let code = u32::from(one);
        match one {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\\' => out.push_str("\\\\"),
            _ if one == quote => out.extend(['\\', one]),
            _ if is_printable(one) => out.push(one),
            // Writing to a text never fails.
            _ if code < 0x100 => drop(write!(out, "\\x{code:02x}")),
            _ if code < 0x1_0000 => drop(write!(out, "\\u{code:04x}")),
            _ => drop(write!(out, "\\U{code:08x}")),
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::quoted;

    /// What `repr` gives for the same texts.
    #[test]
    fn a_text_is_quoted_as_python_quotes_it() {
        for (text, shown) in [
            ("Larkhollow", "'Larkhollow'"),
            ("Ana's", "\"Ana's\""),
            ("\"Ana's\"", "'\"Ana\\'s\"'"),
            ("a\\b\n\u{7}", "'a\\\\b\\n\\x07'"),
            ("é \u{a0}\u{200b}", "'é \\xa0\\u200b'"),
        ] {
            assert_eq!(quoted(text), shown, "{text:?}");
        }
    }
}
