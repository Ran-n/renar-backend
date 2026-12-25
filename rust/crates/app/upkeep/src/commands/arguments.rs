/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.399924
+ Revised: 	2026/12/25 20:06:23.092965
*/

//! What a command was called with, read as Python's `argparse` reads it: options before, between or
//! after the other words, `--reason spam` or `--reason=spam`, and any beginning of a name that only
//! one option has.

use std::str::FromStr;

use super::{Refusal, wrong};

/// The options a command takes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Those that are there or not.
    pub switches: &'static [&'static str],
    /// Those that a value follows.
    pub values: &'static [&'static str],
}

/// The arguments, told apart.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Given<'a> {
    words: Vec<&'a str>,
    switches: Vec<&'static str>,
    values: Vec<(&'static str, &'a str)>,
}

enum Kind<'a> {
    Word,
    Switch(&'static str),
    /// With what follows its `=`.
    Value(&'static str, Option<&'a str>),
}

fn is_number(word: &str) -> bool {
    let digits = word.strip_prefix('-').unwrap_or(word);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

impl Options {
    /// The option of this name, or the only one that begins like it.
    fn named(self, name: &str) -> Result<Option<&'static str>, Refusal> {
        let all = || self.switches.iter().chain(self.values).copied();
        if let Some(option) = all().find(|option| *option == name) {
            return Ok(Some(option));
        }
        let like: Vec<_> = all().filter(|option| option.starts_with(name)).collect();
        match like.as_slice() {
            [] => Ok(None),
            [option] => Ok(Some(option)),
            many => {
                let many = many.join(", ");
                Err(wrong(format!(
                    "ambiguous option: {name} could match {many}"
                )))
            }
        }
    }

    fn kind(self, word: &str) -> Result<Kind<'_>, Refusal> {
        if !word.starts_with('-') || word == "-" {
            return Ok(Kind::Word);
        }
        let (name, value) = match word.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (word, None),
        };
        let long = name.starts_with("--").then_some(name);
        match long.map_or(Ok(None), |name| self.named(name))? {
            Some(option) if self.values.contains(&option) => Ok(Kind::Value(option, value)),
            Some(option) => match value {
                None => Ok(Kind::Switch(option)),
                Some(value) => Err(wrong(format!(
                    "argument {option}: ignored explicit argument '{value}'"
                ))),
            },
            None if is_number(word) || word.contains(' ') => Ok(Kind::Word),
            None => Err(wrong(format!("unrecognized arguments: {word}"))),
        }
    }

    /// Tells the arguments apart. After `--` everything is a word.
    ///
    /// # Errors
    ///
    /// When an option isn't one of these, or lacks its value.
    pub fn read(self, arguments: &[String]) -> Result<Given<'_>, Refusal> {
        let mut given = Given::default();
        let mut left = arguments.iter().map(String::as_str);
        while let Some(word) = left.next() {
            if word == "--" {
                given.words.extend(left);
                break;
            }
            match self.kind(word)? {
                Kind::Word => given.words.push(word),
                Kind::Switch(option) => given.switches.push(option),
                Kind::Value(option, Some(value)) => given.values.push((option, value)),
                Kind::Value(option, None) => {
                    let value = left.next().filter(|next| self.is_word(next));
                    let none = || wrong(format!("argument {option}: expected one argument"));
                    given.values.push((option, value.ok_or_else(none)?));
                }
            }
        }
        Ok(given)
    }

    fn is_word(self, word: &str) -> bool {
        word != "--" && matches!(self.kind(word), Ok(Kind::Word))
    }
}

impl<'a> Given<'a> {
    /// Whether the option is there.
    pub fn has(&self, option: &str) -> bool {
        let named = || self.values.iter().map(|(name, _)| name);
        self.switches
            .iter()
            .chain(named())
            .any(|name| *name == option)
    }

    /// The option's value; the last one when it is there more than once.
    pub fn value(&self, option: &str) -> Option<&'a str> {
        let mut values = self.values.iter().rev();
        values
            .find(|(name, _)| *name == option)
            .map(|(_, value)| *value)
    }

    /// Every word that is no option, of which there must be one.
    pub fn all(&self, name: &str) -> Result<&[&'a str], Refusal> {
        needed(name, self.words.first().copied())?;
        Ok(&self.words)
    }

    /// The words that are no options, of which there may be so many at most.
    pub fn at_most<const MOST: usize>(&self) -> Result<[Option<&'a str>; MOST], Refusal> {
        if let Some(more) = self.words.get(MOST) {
            return Err(wrong(format!("unrecognized arguments: {more}")));
        }
        Ok(std::array::from_fn(|at| self.words.get(at).copied()))
    }

    /// The one word that is no option.
    pub fn only(&self, name: &str) -> Result<&'a str, Refusal> {
        let [word] = self.at_most()?;
        needed(name, word)
    }
}

/// An argument that must be there.
pub fn needed<'a>(name: &str, given: Option<&'a str>) -> Result<&'a str, Refusal> {
    given.ok_or_else(|| wrong(format!("the following arguments are required: {name}")))
}

/// An argument that is a number.
pub fn number<T: FromStr>(name: &str, given: Option<&str>) -> Result<T, Refusal> {
    let given = needed(name, given)?;
    let read = given.trim().parse();
    read.map_err(|_| wrong(format!("argument {name}: invalid int value: '{given}'")))
}

/// An argument that is one of these.
pub fn choice<'a>(name: &str, given: &'a str, choices: &[&str]) -> Result<&'a str, Refusal> {
    if choices.contains(&given) {
        return Ok(given);
    }
    let choices = choices.join(", ");
    Err(wrong(format!(
        "argument {name}: invalid choice: '{given}' (choose from {choices})"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOME: Options = Options {
        switches: &["--yes", "--forever"],
        values: &["--reason", "--revision", "--days"],
    };

    fn words(line: &[&str]) -> Vec<String> {
        line.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn options_are_found_anywhere_and_by_their_beginning() {
        let line = words(&[
            "--ye",
            "ada",
            "--reason=a=b",
            "--days",
            "-5",
            "--rea",
            "- c d",
        ]);
        let given = SOME.read(&line).expect("they fit");
        assert_eq!(given.only("username"), Ok("ada"));
        assert!(given.has("--yes") && given.has("--days") && !given.has("--forever"));
        assert_eq!(given.value("--reason"), Some("- c d"), "the last one");
        assert_eq!(given.value("--days"), Some("-5"));
        assert_eq!(given.value("--revision"), None);
    }

    #[test]
    fn after_two_dashes_nothing_is_an_option() {
        let line = words(&["--", "--yes", "-x"]);
        let given = SOME.read(&line).expect("they fit");
        assert_eq!(given.at_most(), Ok([Some("--yes"), Some("-x"), None]));
        assert!(!given.has("--yes"));
    }

    #[test]
    fn what_no_command_takes_is_refused() {
        for (line, why) in [
            (
                vec!["--re", "a"],
                "ambiguous option: --re could match --reason, --revision",
            ),
            (vec!["--no"], "unrecognized arguments: --no"),
            (vec!["-y"], "unrecognized arguments: -y"),
            (
                vec!["--yes=1"],
                "argument --yes: ignored explicit argument '1'",
            ),
            (vec!["--reason"], "argument --reason: expected one argument"),
            (
                vec!["--reason", "--yes"],
                "argument --reason: expected one argument",
            ),
            (
                vec!["--reason", "--", "a"],
                "argument --reason: expected one argument",
            ),
        ] {
            assert_eq!(SOME.read(&words(&line)), Err(wrong(why)), "{line:?}");
        }
        let line = words(&["a", "b"]);
        let given = SOME.read(&line).expect("they fit");
        assert_eq!(given.only("id"), Err(wrong("unrecognized arguments: b")));
    }
}
