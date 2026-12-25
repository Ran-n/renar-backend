/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.659303
+ Revised: 	2026/12/25 20:36:55.476956
*/

//! A JSON reader that finds the same mistakes as Python's, at the same places.

use serde_json::{Map, Number, Value};

use super::Broken;

/// Python gives up a little below a thousand levels, depending on its stack.
pub(super) const DEEPEST: usize = 500;
/// The most values in one text. The longest list any route takes has 2000, and each value takes
/// far more memory than the two characters it can be written with.
pub(super) const MOST_VALUES: usize = 100_000;

type Read<T> = Result<T, Broken>;

/// It walks over bytes, since every sign JSON itself has is one byte; `at` is always where a
/// character begins.
pub(super) struct Reader<'a> {
    pub(super) text: &'a str,
    pub(super) at: usize,
    depth: usize,
    values: usize,
}

/// The value of a JSON text. A mistake's place is counted in characters, as Python counts it.
pub(crate) fn parse(text: &str) -> Read<Value> {
    read(text).map_err(|broken| match broken {
        Broken::At(what, byte) => {
            let before = text.get(..byte).unwrap_or(text);
            Broken::At(what, before.chars().count())
        }
        other => other,
    })
}

fn read(text: &str) -> Read<Value> {
    let mut reader = Reader {
        text,
        at: 0,
        depth: 0,
        values: 0,
    };
    reader.skip_spaces();
    let value = reader.value()?;
    reader.skip_spaces();
    if reader.at < text.len() {
        return Err(Broken::At("Extra data", reader.at));
    }
    Ok(value)
}

impl Reader<'_> {
    pub(super) fn next(&self) -> Option<u8> {
        self.byte(self.at)
    }

    pub(super) fn byte(&self, at: usize) -> Option<u8> {
        self.text.as_bytes().get(at).copied()
    }

    fn skip_spaces(&mut self) {
        while matches!(self.next(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    /// Whether the word comes next; if so, goes past it.
    fn word(&mut self, word: &str) -> bool {
        let rest = self.text.get(self.at..);
        let found = rest.is_some_and(|rest| rest.starts_with(word));
        if found {
            self.at += word.len();
        }
        found
    }

    fn value(&mut self) -> Read<Value> {
        let start = self.at;
        self.values += 1;
        if self.values > MOST_VALUES {
            return Err(Broken::TooMany);
        }
        match self.next() {
            Some(b'"') => Ok(Value::String(self.text()?)),
            Some(b'{') => self.nested(Self::object),
            Some(b'[') => self.nested(Self::array),
            _ if self.word("null") => Ok(Value::Null),
            _ if self.word("true") => Ok(Value::Bool(true)),
            _ if self.word("false") => Ok(Value::Bool(false)),
            // Python reads these three, though they aren't JSON and no field takes them.
            _ if self.word("NaN") || self.word("Infinity") || self.word("-Infinity") => {
                Ok(Value::Null)
            }
            _ => self.number().ok_or(Broken::At("Expecting value", start)),
        }
    }

    fn nested(&mut self, read: fn(&mut Self) -> Read<Value>) -> Read<Value> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(Broken::TooDeep);
        }
        self.at += 1;
        self.skip_spaces();
        let value = read(self)?;
        self.at += 1;
        self.depth -= 1;
        Ok(value)
    }

    /// Goes past the comma between two members. False at the end.
    fn goes_on(&mut self, end: u8, trailing: &'static str) -> Read<bool> {
        self.skip_spaces();
        if self.next() == Some(end) {
            return Ok(false);
        }
        let comma = self.at;
        if self.next() != Some(b',') {
            return Err(Broken::At("Expecting ',' delimiter", comma));
        }
        self.at += 1;
        self.skip_spaces();
        if self.next() == Some(end) {
            Err(Broken::At(trailing, comma))
        } else {
            Ok(true)
        }
    }

    fn array(&mut self) -> Read<Value> {
        let mut items = Vec::new();
        if self.next() == Some(b']') {
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.value()?);
            if !self.goes_on(b']', "Illegal trailing comma before end of array")? {
                return Ok(Value::Array(items));
            }
        }
    }

    fn object(&mut self) -> Read<Value> {
        let mut members = Map::new();
        if self.next() == Some(b'}') {
            return Ok(Value::Object(members));
        }
        loop {
            if self.next() != Some(b'"') {
                let what = "Expecting property name enclosed in double quotes";
                return Err(Broken::At(what, self.at));
            }
            let name = self.text()?;
            self.skip_spaces();
            if self.next() != Some(b':') {
                return Err(Broken::At("Expecting ':' delimiter", self.at));
            }
            self.at += 1;
            self.skip_spaces();
            members.insert(name, self.value()?);
            if !self.goes_on(b'}', "Illegal trailing comma before end of object")? {
                return Ok(Value::Object(members));
            }
        }
    }

    /// Goes past digits; how many there were.
    fn digits(&mut self) -> usize {
        let start = self.at;
        while self.next().is_some_and(|byte| byte.is_ascii_digit()) {
            self.at += 1;
        }
        self.at - start
    }

    /// A number, or nothing when none starts here. What can't belong to it is left for later.
    fn number(&mut self) -> Option<Value> {
        let start = self.at;
        self.word("-");
        if !self.word("0") && self.digits() == 0 {
            return None;
        }
        let whole = self.at;
        self.fraction();
        self.exponent();
        let text = &self.text[start..self.at];
        if self.at == whole
            && let Ok(number) = text.parse::<i64>()
        {
            return Some(number.into());
        }
        if self.at == whole
            && let Ok(number) = text.parse::<u64>()
        {
            return Some(number.into());
        }
        // One too large for any type is as good as missing: no field takes it either.
        let number = text.parse().ok().and_then(Number::from_f64);
        Some(number.map_or(Value::Null, Value::Number))
    }

    fn fraction(&mut self) {
        let start = self.at;
        if self.word(".") && self.digits() == 0 {
            self.at = start;
        }
    }

    fn exponent(&mut self) {
        let start = self.at;
        if !(self.word("e") || self.word("E")) {
            return;
        }
        if !self.word("+") {
            self.word("-");
        }
        if self.digits() == 0 {
            self.at = start;
        }
    }
}
