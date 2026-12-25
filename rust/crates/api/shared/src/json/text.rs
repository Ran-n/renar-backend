/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.802762
+ Revised: 	2026/12/25 14:35:50.802762
*/

//! Texts in JSON.

use super::Broken;
use super::reader::Reader;

/// Half of a pair of `\u` escapes, for characters past U+FFFF.
const HIGH: std::ops::Range<u32> = 0xD800..0xDC00;
const LOW: std::ops::Range<u32> = 0xDC00..0xE000;

impl Reader {
    /// The text whose opening quote comes next.
    pub(super) fn text(&mut self) -> Result<String, Broken> {
        let start = self.at;
        let mut text = String::new();
        loop {
            self.at += 1;
            match self.next() {
                None => return Err(Broken::At("Unterminated string starting at", start)),
                Some('"') => break,
                Some('\\') => text.push(self.escaped(start)?),
                Some(char) if char < ' ' => {
                    return Err(Broken::At("Invalid control character at", self.at));
                }
                Some(char) => text.push(char),
            }
        }
        self.at += 1;
        Ok(text)
    }

    /// The character an escape stands for; ends at the escape's last character.
    fn escaped(&mut self, text_start: usize) -> Result<char, Broken> {
        let backslash = self.at;
        self.at += 1;
        Ok(match self.next() {
            None => return Err(Broken::At("Unterminated string starting at", text_start)),
            Some(char @ ('"' | '\\' | '/')) => char,
            Some('b') => '\u{8}',
            Some('f') => '\u{C}',
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('u') => self.numbered()?,
            Some(_) => return Err(Broken::At("Invalid \\escape", backslash)),
        })
    }

    /// The character `\uXXXX` stands for, or two of them together. Half a pair on its own is no
    /// character: it becomes the sign for an unreadable one.
    fn numbered(&mut self) -> Result<char, Broken> {
        let first = self
            .hexadecimal(self.at)
            .ok_or(Broken::At("Invalid \\uXXXX escape", self.at))?;
        self.at += 4;
        if !HIGH.contains(&first) || self.chars.get(self.at + 1..self.at + 3) != Some(&['\\', 'u'])
        {
            return Ok(char::from_u32(first).unwrap_or(char::REPLACEMENT_CHARACTER));
        }
        let Some(second) = self
            .hexadecimal(self.at + 2)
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
        self.chars.get(at + 5)?;
        let digits = self.chars.get(at + 1..at + 5)?;
        digits
            .iter()
            .try_fold(0, |number, digit| Some(number * 16 + digit.to_digit(16)?))
    }
}
