/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.981642
+ Revised: 	2026/12/28 04:21:22.504633
*/

//! What an uploaded file may hold. Its bytes are a stranger's: an archive of a few KB can unpack
//! to terabytes, and one cell can ask for billions of rows. Most numbers are the Python server's.

use std::time::Duration;

use renar_api_shared::FILES;

const MIB: u64 = 1024 * 1024;

/// The longest file.
pub const MOST_UPLOADED: u64 = 200 * MIB;
/// All the uploads kept for imports under way, two of the longest.
pub const MOST_KEPT: u64 = 2 * MOST_UPLOADED;
/// All the uploads coming in: they are on the disk before anyone can say what they are.
pub const MOST_COMING_IN: u64 = 4 * MOST_UPLOADED;
/// The slowest line an upload of the longest file still gets through on, in bytes a second: about
/// 1 Mbit/s.
const SLOWEST_LINE: u64 = 125_000;
/// How long an upload may take to come in, half an hour: those that never end would otherwise
/// keep all the room of [`MOST_COMING_IN`] from everybody else.
pub const LONGEST_COMING_IN: Duration = Duration::from_secs(FILES as u64 / SLOWEST_LINE + 60);
/// How many uploads are looked into at once.
pub const LOOKED_INTO_AT_ONCE: usize = 5;

/// What is read out of an archive in one go.
pub const MOST_READ: u64 = 64 * MIB;
/// What a 7z archive may say it unpacks to, all of it.
pub const MOST_UNPACKED: u64 = 512 * MIB;
/// The longest picture in an archive, all of which is in memory at once. An export's take less
/// than a MB, as they are kept at the size they are shown in.
pub const MOST_PICTURE: u64 = 10 * MIB;
/// How many files an archive names.
pub const MOST_ENTRIES: usize = 50_000;
/// The list of files of a 7z archive, as it is stored.
pub const LONGEST_HEADER: u64 = 16 * MIB;
/// The memory of a decoder's dictionary, and that of an archive's list of files, in KiB. A 7z of
/// Renar's needs 16 MiB for the first.
pub const DECODER_KIB: usize = 32 * 1024;
/// How long an archive may take to read.
pub const LONGEST_READING_S: u64 = 60;

/// The cells of all of an export's tables. A row costs some by itself.
pub const MOST_CELLS: u64 = 4_000_000;
/// What a row costs, in cells.
pub const ROW_COST: u64 = 8;
/// The commas in one table: one row can hold them all.
pub const MOST_COMMAS: u64 = 6_000_000;
/// The longest cell: a list of about a thousand titles is in one.
pub const LONGEST_CELL: usize = 4 * 1024 * 1024;
/// The longest row, all of which is in memory at once.
pub const LONGEST_ROW: u64 = 8 * MIB;

/// The values in one JSON file, each of which takes far more than its bytes.
pub const MOST_JSON_VALUES: u64 = 2_000_000;
/// The longest thing of a JSON file that is in memory at once: a series with every episode of
/// decades watched takes a third of it.
pub const LONGEST_JSON: u64 = 8 * MIB;

/// The titles of one file: those of its library, and those its lists name. A large library has a few
/// thousand.
pub const MOST_TITLES: usize = 100_000;
/// The comments of one file.
pub const MOST_COMMENTS: usize = 20_000;
/// How long an import may take in all. One of ten thousand titles, each asked about at a catalogue,
/// takes well under an hour.
pub const LONGEST_IMPORT: Duration = Duration::from_hours(6);
/// How many comments are written in one transaction: whoever reads or answers one waits for no more.
pub const COMMENTS_AT_ONCE: usize = 200;
/// How many questions in a row a catalogue may leave without an answer. Each was asked several times
/// already, so nothing more is asked of it after that.
pub const MOST_UNANSWERED: usize = 3;

/// The rewatches of one episode a file may ask for.
pub const MOST_EPISODE_REWATCHES: i64 = 1000;
/// Those one import adds.
pub const MOST_REWATCHES: usize = 100_000;
/// The titles in one list.
pub const MOST_IN_LIST: usize = 2000;
/// How deep the answers to a comment go.
pub const MOST_DEPTH: usize = 8;
