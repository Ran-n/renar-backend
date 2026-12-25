/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.270273
+ Revised: 	2026/12/25 19:45:12.892268
*/

//! The JSON files of an export, read a row at a time.
//!
//! As values, a file takes many times its bytes in memory, more than the server has to spare for
//! the longest one. So a list is first looked through as it lies on the disk, and each of its
//! rows is written to a second file with its length before it: an import then has one row at a
//! time in memory.

use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use serde_json::value::RawValue;

use crate::limits::{LONGEST_JSON, MOST_JSON_VALUES};
use crate::refusal::{Refusal, disk};
use crate::values::Row;

const UNREADABLE: &str = "a file of an export can't be read";
const UNWRITTEN: &str = "a file of an export can't be written";
/// What a file may begin with to say it is in UTF-8.
const MARK: &[u8] = b"\xef\xbb\xbf";

/// What a file's bytes say before anything is made of them.
#[derive(Debug, Default, PartialEq, Eq)]
struct Look {
    /// How many values there may be: each object, each list and each comma.
    values: u64,
    /// The longest thing in the outermost list or object.
    longest: u64,
    current: u64,
    depth: u64,
    in_text: bool,
    is_escaped: bool,
}

impl Look {
    const fn byte(&mut self, byte: u8) {
        if matches!(byte, b'{' | b'[' | b',') {
            self.values += 1;
        }
        self.current += 1;
        if self.is_escaped {
            self.is_escaped = false;
        } else if self.in_text {
            match byte {
                b'\\' => self.is_escaped = true,
                b'"' => self.in_text = false,
                _ => {}
            }
        } else {
            self.mark(byte);
        }
        if self.current > self.longest {
            self.longest = self.current;
        }
    }

    /// A byte outside every text.
    const fn mark(&mut self, byte: u8) {
        match byte {
            b'"' => self.in_text = true,
            b'{' | b'[' => {
                self.depth += 1;
                if self.depth == 1 {
                    self.current = 0;
                }
            }
            b'}' | b']' => self.depth = self.depth.saturating_sub(1),
            b',' if self.depth == 1 => self.current = 0,
            _ => {}
        }
    }
}

/// Refuses a file with more values than an import reads, or with one too long to be in memory.
fn look_through(file: &mut (impl Read + Seek)) -> Result<(), Refusal> {
    let (mut look, mut piece) = (Look::default(), vec![0; 64 * 1024]);
    loop {
        let read = file.read(&mut piece).map_err(disk(UNREADABLE))?;
        if read == 0 {
            break;
        }
        for byte in &piece[..read] {
            look.byte(*byte);
        }
    }
    if look.values > MOST_JSON_VALUES || look.longest > LONGEST_JSON {
        return Err(Refusal::TooLarge);
    }
    file.rewind().map_err(disk(UNREADABLE))
}

/// Opens a file that was looked through, past the mark it may begin with.
fn opened(path: &Path) -> Result<BufReader<File>, Refusal> {
    let mut file = File::open(path).map_err(disk(UNREADABLE))?;
    look_through(&mut file)?;
    let mut begin = Vec::new();
    let read = (&mut file).take(3).read_to_end(&mut begin);
    read.map_err(disk(UNREADABLE))?;
    if begin != MARK {
        file.rewind().map_err(disk(UNREADABLE))?;
    }
    Ok(BufReader::new(file))
}

/// What a file that has to be a list turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listed {
    /// A list of so many rows.
    Rows(usize),
    /// Something else.
    Other,
}

/// Writes each thing of a list to a file, with its length before it.
struct Splitter<'a>(&'a mut dyn Write);

impl<'de> Visitor<'de> for Splitter<'_> {
    type Value = Listed;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any JSON")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Listed, A::Error> {
        let mut count = 0;
        while let Some(row) = list.next_element::<Box<RawValue>>()? {
            let row = row.get().as_bytes();
            let length = u32::try_from(row.len()).map_err(serde::de::Error::custom)?;
            let written = self.0.write_all(&length.to_le_bytes());
            let written = written.and_then(|()| self.0.write_all(row));
            written.map_err(|error| serde::de::Error::custom(error.kind()))?;
            count += 1;
        }
        Ok(Listed::Rows(count))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Listed, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(Listed::Other)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Listed, E> {
        Ok(Listed::Other)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Listed, E> {
        Ok(Listed::Other)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Listed, E> {
        Ok(Listed::Other)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Listed, E> {
        Ok(Listed::Other)
    }

    fn visit_str<E>(self, _: &str) -> Result<Listed, E> {
        Ok(Listed::Other)
    }

    fn visit_unit<E>(self) -> Result<Listed, E> {
        Ok(Listed::Other)
    }
}

fn damaged(error: &serde_json::Error) -> Refusal {
    // Its text may quote the file.
    let (line, kind) = (error.line(), error.classify());
    tracing::info!("a file of an export isn't readable JSON: {kind:?} on line {line}");
    Refusal::Damaged
}

/// Takes the rows out of a file that has to be a list.
///
/// # Errors
///
/// When it is no JSON, or too large.
pub fn split(json: &Path, rows: &Path) -> Result<Listed, Refusal> {
    let mut reader = serde_json::Deserializer::from_reader(opened(json)?);
    let mut writer = BufWriter::new(File::create(rows).map_err(disk(UNWRITTEN))?);
    let listed = reader.deserialize_any(Splitter(&mut writer));
    let listed = listed.map_err(|error| damaged(&error))?;
    reader.end().map_err(|error| damaged(&error))?;
    writer.flush().map_err(disk(UNWRITTEN))?;
    Ok(listed)
}

/// Reads a file that has to be an object. None when it is something else.
///
/// # Errors
///
/// When it is no JSON, or too large.
pub fn object(json: &Path) -> Result<Option<Row>, Refusal> {
    let size = json.metadata().map_err(disk(UNREADABLE))?.len();
    if size > LONGEST_JSON {
        return Err(Refusal::TooLarge);
    }
    let read = serde_json::from_reader(opened(json)?);
    let value: Value = read.map_err(|error| damaged(&error))?;
    Ok(match value {
        Value::Object(members) => Some(members),
        _ => None,
    })
}

/// The rows of a file that was split, one after the other.
pub struct Rows {
    file: Option<BufReader<File>>,
    count: usize,
}

impl Rows {
    /// No rows at all.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            file: None,
            count: 0,
        }
    }

    /// Those of a file.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn of(path: &Path, count: usize) -> Result<Self, Refusal> {
        let file = File::open(path).map_err(disk(UNREADABLE))?;
        Ok(Self {
            file: Some(BufReader::new(file)),
            count,
        })
    }

    /// How many there are.
    #[must_use]
    pub const fn count(&self) -> usize {
        self.count
    }

    /// Begins again with the first one.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn rewind(&mut self) -> Result<(), Refusal> {
        let file = self.file.as_mut();
        let begun = file.map_or(Ok(0), |file| file.seek(SeekFrom::Start(0)));
        begun.map(|_| ()).map_err(disk(UNREADABLE))
    }

    /// The next one. One that is no object, or that can't be told what it is, is empty: it is of
    /// no use to anyone and is counted as such.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn read(&mut self) -> Result<Option<Row>, Refusal> {
        let Some(file) = &mut self.file else {
            return Ok(None);
        };
        let mut length = [0; 4];
        match file.read_exact(&mut length) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(error) => return Err(disk(UNREADABLE)(error)),
        }
        let length = usize::try_from(u32::from_le_bytes(length)).unwrap_or_default();
        let mut row = vec![0; length];
        file.read_exact(&mut row).map_err(disk(UNREADABLE))?;
        Ok(Some(serde_json::from_slice(&row).unwrap_or_default()))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use serde_json::json;

    use super::{Listed, Rows, object, split};
    use crate::limits::{LONGEST_JSON, MOST_JSON_VALUES};
    use crate::refusal::Refusal;
    use crate::scratch::Scratch;

    fn written(scratch: &Scratch, bytes: &[u8]) -> PathBuf {
        let path = scratch.file("given.json");
        fs::write(&path, bytes).expect("written");
        path
    }

    fn scratch() -> Scratch {
        Scratch::new(&std::env::temp_dir().join("renar-rows")).expect("a folder")
    }

    fn split_of(bytes: &[u8]) -> Result<Listed, Refusal> {
        let scratch = scratch();
        split(&written(&scratch, bytes), &scratch.file("rows"))
    }

    #[test]
    fn a_list_is_read_row_by_row() {
        let scratch = scratch();
        let given = "\u{feff}[{\"a\": [1, {\"b\": \"],}\\\"\"}]},\n 7, {\"a\": \"\\ud800\"}, {}]";
        let rows = scratch.file("rows");
        let listed = split(&written(&scratch, given.as_bytes()), &rows).expect("a list");
        assert_eq!(listed, Listed::Rows(4));
        let mut read = Rows::of(&rows, 4).expect("rows");
        for _ in 0..2 {
            let first = read.read().expect("read").expect("a row");
            assert_eq!(json!(first), json!({"a": [1, {"b": "],}\""}]}));
            for _ in 0..3 {
                assert_eq!(read.read().expect("read"), Some(serde_json::Map::new()));
            }
            assert_eq!(read.read().expect("read"), None);
            read.rewind().expect("again");
        }
    }

    #[test]
    fn what_is_no_list_is_told_apart_from_what_is_no_json() {
        for other in ["{\"a\": [1]}", "7", "-7", "1.5", "\"a\"", "null", "true"] {
            assert_eq!(
                split_of(other.as_bytes()).expect("JSON"),
                Listed::Other,
                "{other}"
            );
        }
        for broken in ["", "[", "[1,]", "[1] 2", "[1", "{\"a\"}", "[NaN]", "\u{0}"] {
            let read = split_of(broken.as_bytes());
            assert!(
                matches!(read, Err(Refusal::Damaged)),
                "{broken:?}: {read:?}"
            );
        }
        assert!(matches!(split_of(b"[\"\xff\"]"), Err(Refusal::Damaged)));
    }

    #[test]
    fn a_list_nested_without_end_harms_nobody() {
        let deep = 1_000_000;
        let nested = "[".repeat(deep) + &"]".repeat(deep);
        assert_eq!(split_of(nested.as_bytes()).expect("JSON"), Listed::Rows(1));
        let open = split_of("[".repeat(deep).as_bytes());
        assert!(matches!(open, Err(Refusal::Damaged)), "{open:?}");
    }

    #[test]
    fn more_values_or_a_longer_one_than_fit_in_memory_are_too_many() {
        let most = usize::try_from(MOST_JSON_VALUES).expect("fits");
        let many = format!("[{}0]", "0,".repeat(most));
        assert!(matches!(split_of(many.as_bytes()), Err(Refusal::TooLarge)));
        let longest = usize::try_from(LONGEST_JSON).expect("fits");
        let long = format!("[1, \"{}\"]", "a".repeat(longest));
        assert!(matches!(split_of(long.as_bytes()), Err(Refusal::TooLarge)));
        let scratch = scratch();
        let whole = object(&written(&scratch, long.as_bytes()));
        assert!(matches!(whole, Err(Refusal::TooLarge)));
    }

    #[test]
    fn an_object_is_read_whole() {
        let scratch = scratch();
        let read = |bytes: &[u8]| object(&written(&scratch, bytes)).expect("JSON");
        assert_eq!(read(b"{\"a\": 1}").map(|row| row.len()), Some(1));
        assert_eq!(read(b"[{\"a\": 1}]"), None);
    }
}
