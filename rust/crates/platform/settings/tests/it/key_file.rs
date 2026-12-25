/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:40:37.218125
+ Revised: 	2026/12/25 18:40:37.218125
*/

//! The file with the key that seals authenticator secrets.

use std::fs;
use std::path::PathBuf;

use renar_platform_settings::{Env, SealingKeyError, Settings};

/// A folder of the test's own.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("renar_key_{name}_{}", std::process::id()));
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }

    fn settings(&self) -> Settings {
        let given = [("DATABASE_URL", "x"), ("ADMIN_KEY_FILE", "keys/admin.key")];
        let given = given.map(|(name, value)| (name.to_owned(), value.to_owned()));
        Settings::read(Env::of(given), &self.0).expect("settings")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

#[test]
fn it_is_made_once_and_only_for_the_server() {
    let folder = Folder::new("made");
    let admin = folder.settings().admin;
    let missing = admin.sealing_key().expect_err("there is none yet");
    assert!(missing.is_missing(), "{missing}");
    let key = admin.make_sealing_key().expect("a key");
    assert_eq!(key.len(), 32);
    assert_eq!(admin.sealing_key().expect("the same"), key);
    assert_eq!(admin.make_sealing_key().expect("the one there is"), key);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = fs::metadata(&admin.key_file).expect("the file");
        assert_eq!(file.permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn one_of_another_length_is_refused_and_kept() {
    let folder = Folder::new("short");
    let admin = folder.settings().admin;
    fs::create_dir_all(folder.0.join("keys")).expect("its folder");
    fs::write(&admin.key_file, b"short").expect("a file");
    for refused in [admin.sealing_key(), admin.make_sealing_key()] {
        let refused = refused.expect_err("it holds no key");
        assert!(
            matches!(refused, SealingKeyError::Length(_, 5)),
            "{refused}"
        );
        assert!(!refused.is_missing());
    }
    assert_eq!(fs::read(&admin.key_file).expect("the file"), b"short");
}
