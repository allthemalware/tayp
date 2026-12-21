//! The third-party notices shipped with the plugin name every crate it is built with.

use std::collections::HashSet;
use std::process::Command;

/// Not in the notices: Tayp and vhs-phys are under Tayp's own licence, and `zerocopy-derive` is
/// listed by cargo for a target that does not exist (`cfg(any())`), so it is never built.
const OWN_OR_UNUSED: [&str; 3] = ["tayp", "vhsphys-core", "zerocopy-derive"];

#[test]
fn the_third_party_notices_cover_every_crate() {
    let tree = Command::new(env!("CARGO"))
        .args(["tree", "--locked", "--target", "all", "--edges", "normal,build", "--prefix", "none", "--format", "{p}"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(tree.status.success(), "{}", String::from_utf8_lossy(&tree.stderr));
    let tree = String::from_utf8(tree.stdout).unwrap();
    // "name v1.2.3 (...)"
    let built: HashSet<(&str, &str)> = tree
        .lines()
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            Some((words.next()?, words.next()?.strip_prefix('v')?))
        })
        .filter(|(name, _)| !OWN_OR_UNUSED.contains(name))
        .collect();
    assert!(built.len() > 100, "cargo tree gave {} crates", built.len());

    let notices = include_str!("../THIRD-PARTY-LICENSES.txt");
    let listed: HashSet<(&str, &str)> = notices
        .lines()
        .filter_map(|l| l.strip_prefix("  "))
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            Some((words.next()?, words.next()?))
        })
        .collect();
    let mut missing: Vec<_> = built.difference(&listed).collect();
    missing.sort();
    assert!(missing.is_empty(), "make THIRD-PARTY-LICENSES.txt again (packaging/README.md); it lacks {missing:?}");
}
