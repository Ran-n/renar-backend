/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:24:16.929677
+ Revised: 	2026/12/26 00:24:16.929677
*/

//! `renar-test-release key` says the public half of the made-up key, and
//! `renar-test-release sign <version> <file>` writes the file's `.b3` and `.minisig` beside it.

use std::io;
use std::path::Path;
use std::process::ExitCode;

use renar_test_release::{public_key, signature, statement, sum_file};

fn beside(file: &str, end: &str, text: &str) -> io::Result<()> {
    std::fs::write(format!("{file}{end}"), text)
}

fn sign(version: &str, file: &str) -> io::Result<()> {
    let content = std::fs::read(file)?;
    let name = Path::new(file).file_name().unwrap_or_default();
    let name = name.to_string_lossy();
    beside(file, ".b3", &sum_file(&name, &content))?;
    let says = statement(version, &name, &content);
    beside(file, ".minisig", &signature(&says, &content))
}

fn main() -> ExitCode {
    let given: Vec<String> = std::env::args().skip(1).collect();
    let given: Vec<&str> = given.iter().map(String::as_str).collect();
    let done = match given[..] {
        ["key"] => io::Write::write_all(&mut io::stdout(), public_key().as_bytes()),
        ["sign", version, file] => sign(version, file),
        _ => Err(io::Error::other("usage: key | sign <version> <file>")),
    };
    done.map_or_else(
        |error| {
            drop(io::Write::write_all(
                &mut io::stderr(),
                format!("renar-test-release: {error}\n").as_bytes(),
            ));
            ExitCode::FAILURE
        },
        |()| ExitCode::SUCCESS,
    )
}
