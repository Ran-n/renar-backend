/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.659303
+ Revised: 	2026/12/25 14:35:50.659303
*/

//! A JSON reader that finds the same mistakes as Python's, at the same places.

use serde_json::{Map, Number, Value};

use super::Broken;

/// Python gives up a little below a thousand levels, depending on its stack.
pub(super) const DEEPEST: usize = 500;

type Read<T> = Result<T, Broken>;

pub(super) struct Reader {
    pub(super) chars: Vec<char>,
    pub(super) at: usize,
    depth: usize,
}

/// The value of a JSON text.
pub(crate) fn parse(text: &str) -> Read<Value> {
    let mut reader = Reader {
        chars: text.chars().collect(),
        at: 0,
        depth: 0,
    };
    reader.skip_spaces();
    let value = reader.value()?;
    reader.skip_spaces();
    if reader.at < reader.chars.len() {
        return Err(Broken::At("Extra data", reader.at));
    }
    Ok(value)
}

impl Reader {
    pub(super) fn next(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn skip_spaces(&mut self) {
        while matches!(self.next(), Some(' ' | '\t' | '\n' | '\r')) {
            self.at += 1;
        }
    }

    /// Whether the word comes next; if so, goes past it.
    fn word(&mut self, word: &str) -> bool {
        let end = self.at + word.len();
        let found = self
            .chars
            .get(self.at..end)
            .is_some_and(|next| word.chars().eq(next.iter().copied()));
        if found {
            self.at = end;
        }
        found
    }

    fn value(&mut self) -> Read<Value> {
        let start = self.at;
        match self.next() {
            Some('"') => Ok(Value::String(self.text()?)),
            Some('{') => self.nested(Self::object),
            Some('[') => self.nested(Self::array),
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
    fn goes_on(&mut self, end: char, trailing: &'static str) -> Read<bool> {
        self.skip_spaces();
        if self.next() == Some(end) {
            return Ok(false);
        }
        let comma = self.at;
        if self.next() != Some(',') {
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
        if self.next() == Some(']') {
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.value()?);
            if !self.goes_on(']', "Illegal trailing comma before end of array")? {
                return Ok(Value::Array(items));
            }
        }
    }

    fn object(&mut self) -> Read<Value> {
        let mut members = Map::new();
        if self.next() == Some('}') {
            return Ok(Value::Object(members));
        }
        loop {
            if self.next() != Some('"') {
                let what = "Expecting property name enclosed in double quotes";
                return Err(Broken::At(what, self.at));
            }
            let name = self.text()?;
            self.skip_spaces();
            if self.next() != Some(':') {
                return Err(Broken::At("Expecting ':' delimiter", self.at));
            }
            self.at += 1;
            self.skip_spaces();
            members.insert(name, self.value()?);
            if !self.goes_on('}', "Illegal trailing comma before end of object")? {
                return Ok(Value::Object(members));
            }
        }
    }

    /// Goes past digits; how many there were.
    fn digits(&mut self) -> usize {
        let start = self.at;
        while self.next().is_some_and(|char| char.is_ascii_digit()) {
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
        let text: String = self.chars[start..self.at].iter().collect();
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
