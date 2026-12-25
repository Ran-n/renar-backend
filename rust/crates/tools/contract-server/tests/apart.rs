/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:24.530540
+ Revised: 	2026/12/25 15:41:07.231140
*/

//! The proof that no server people run can have the test-only routes: nothing in the workspace is
//! built with this crate.

use std::fs;
use std::path::Path;

const NAME: &str = "renar-contract-server";

#[test]
fn no_other_crate_is_built_with_this_one() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut looked_at = 0;
    for layer in fs::read_dir(crates).expect("the crates") {
        for package in fs::read_dir(layer.expect("a layer").path()).expect("a layer's crates") {
            let manifest = package.expect("a crate").path().join("Cargo.toml");
            let text = fs::read_to_string(&manifest).expect("a manifest");
            if text.contains(&format!("name = \"{NAME}\"")) {
                continue;
            }
            looked_at += 1;
            let found = text.contains("contract-server");
            assert!(!found, "{} names it", manifest.display());
        }
    }
    assert!(looked_at > 10, "the manifests are elsewhere now");
}

#[test]
fn the_workspace_doesnt_offer_it_to_the_others() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../Cargo.toml");
    let text = fs::read_to_string(workspace).expect("the workspace");
    assert!(!text.contains("contract-server"));
}
