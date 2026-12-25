/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.802762
+ Revised: 	2026/12/25 20:36:55.667642
*/

//! Texts in JSON.

use super::Broken;
use super::reader::Reader;

/// Half of a pair of `\u` escapes, for characters past U+FFFF.
const HIGH: std::ops::Range<u32> = 0xD800..0xDC00;
const LOW: std::ops::Range<u32> = 0xDC00..0xE000;

/// Whether the characters of a text go on as they are after this byte.
const fn is_plain(byte: u8) -> bool {
    byte >= b' ' && byte != b'"' && byte != b'\\'
}

impl Reader<'_> {
    /// The text whose opening quote comes next.
    pub(super) fn text(&mut self) -> Result<String, Broken> {
        let start = self.at;
        let mut text = String::new();
        self.at += 1;
        loop {
            text.push_str(self.plain());
            match self.next() {
                None => return Err(Broken::At("Unterminated string starting at", start)),
                Some(b'"') => break,
                Some(b'\\') => text.push(self.escaped(start)?),
                Some(_) => return Err(Broken::At("Invalid control character at", self.at)),
            }
        }
        self.at += 1;
        Ok(text)
    }

    /// Goes past what stands for itself, and gives it.
    fn plain(&mut self) -> &str {
        let rest = self.text.get(self.at..).unwrap_or_default();
        let end = rest.bytes().position(|byte| !is_plain(byte));
        let plain = &rest[..end.unwrap_or(rest.len())];
        self.at += plain.len();
        plain
    }

    /// The character an escape stands for; goes past the escape.
    fn escaped(&mut self, text_start: usize) -> Result<char, Broken> {
        let backslash = self.at;
        self.at += 1;
        let char = match self.next() {
            None => return Err(Broken::At("Unterminated string starting at", text_start)),
            Some(byte @ (b'"' | b'\\' | b'/')) => char::from(byte),
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{C}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => return self.numbered(),
            Some(_) => return Err(Broken::At("Invalid \\escape", backslash)),
        };
        self.at += 1;
        Ok(char)
    }

    /// The character `\uXXXX` stands for, or two of them together. Half a pair on its own is no
    /// character: it becomes the sign for an unreadable one.
    fn numbered(&mut self) -> Result<char, Broken> {
        let first = self
            .hexadecimal(self.at)
            .ok_or(Broken::At("Invalid \\uXXXX escape", self.at))?;
        self.at += 5;
        let is_followed = self.text[self.at..].starts_with("\\u");
        if !HIGH.contains(&first) || !is_followed {
            return Ok(char::from_u32(first).unwrap_or(char::REPLACEMENT_CHARACTER));
        }
        let Some(second) = self
            .hexadecimal(self.at + 1)
            .filter(|second| LOW.contains(second))
        else {
            return Ok(char::REPLACEMENT_CHARACTER);
        };
        self.at += 6;
        let both = 0x1_0000 + ((first - HIGH.start) << 10) + (second - LOW.start);
        Ok(char::from_u32(both).unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    /// The four hexadecimal digits after the `u` at `at`. Something must come after them.
    fn hexadecimal(&self, at: usize) -> Option<u32> {
        self.byte(at + 5)?;
        (at + 1..at + 5).try_fold(0, |number, place| {
            let digit = char::from(self.byte(place)?).to_digit(16)?;
            Some(number * 16 + digit)
        })
    }
}
