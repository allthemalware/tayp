//! What saved projects rely on, as it was in the first beta: the plugin's id, each parameter's
//! place, key, range and choices, each preset's place and name, and a saved state. The files in
//! `tests/fixtures` are what users have; a change that fails here breaks their projects, so it is
//! the change that has to go, not the file.

mod common;

use common::*;
use std::path::{Path, PathBuf};
use tayp::params::{Kind, Settings, SPECS};
use tayp::presets::PRESETS;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/0.1.0-beta.1").join(name)
}

fn read(name: &str) -> String {
    // Git may give the files Windows line ends
    std::fs::read_to_string(fixture(name)).unwrap().replace("\r\n", "\n")
}

fn choices(kind: Kind) -> Vec<&'static str> {
    match kind {
        Kind::Enum(labels) => labels.to_vec(),
        _ => vec![],
    }
}

/// One line per parameter: place, key, range, choices.
fn parameters() -> String {
    SPECS.iter().enumerate().map(|(i, s)| format!("{i}\t{}\t{}\t{}\t{}\n", s.key, s.min, s.max, choices(s.kind).join(" | "))).collect()
}

/// A value for every parameter, away from its default.
fn unusual() -> Settings {
    let mut s = Settings::default();
    for (i, spec) in SPECS.iter().enumerate() {
        s.set(i, match spec.kind {
            Kind::Float { .. } => spec.min + 0.37 * (spec.max - spec.min),
            Kind::Bool => 1.0 - spec.default,
            _ => spec.max,
        });
    }
    s
}

/// Writes the files for the release that freezes them:
/// `cargo test --test compatibility -- --ignored`.
#[test]
#[ignore = "writes the fixtures"]
fn freeze() {
    std::fs::create_dir_all(fixture("")).unwrap();
    for (name, text) in [
        ("parameters.txt", parameters()),
        ("presets.txt", PRESETS.iter().map(|p| format!("{}\n", p.name)).collect()),
        ("state.json", String::from_utf8(tayp::state_to_bytes(&unusual())).unwrap()),
    ] {
        assert!(!fixture(name).exists(), "{name} is already frozen");
        std::fs::write(fixture(name), text).unwrap();
    }
}

#[test]
fn the_plugin_keeps_its_id() {
    assert_eq!(tayp::PLUGIN_ID, c"link.allthemalware.tayp");
}

#[test]
fn parameters_keep_their_place_range_and_choices() {
    let frozen = read("parameters.txt");
    assert_eq!(frozen.lines().count(), 56);
    for line in frozen.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let (id, key) = (f[0].parse::<usize>().unwrap(), f[1]);
        let (min, max) = (f[2].parse::<f64>().unwrap(), f[3].parse::<f64>().unwrap());
        let s = SPECS.get(id).unwrap_or_else(|| panic!("{key} is gone"));
        assert_eq!(s.key, key, "parameter {id}");
        assert!(s.min <= min && s.max >= max, "{key}: the range shrank from {min}..{max} to {}..{}", s.min, s.max);
        let now = choices(s.kind);
        for (k, label) in f[4].split(" | ").filter(|l| !l.is_empty()).enumerate() {
            assert_eq!(now.get(k), Some(&label), "{key}: choice {k}");
        }
    }
}

#[test]
fn presets_keep_their_place_and_name() {
    let frozen = read("presets.txt");
    assert_eq!(frozen.lines().count(), 128);
    for (k, name) in frozen.lines().enumerate() {
        assert_eq!(PRESETS.get(k).map(|p| p.name), Some(name), "preset {}", k + 1);
    }
}

#[test]
fn a_project_saved_with_the_first_beta_loads_every_value() {
    let bytes = std::fs::read(fixture("state.json")).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let saved = saved["values"].as_object().unwrap();
    assert_eq!(saved.len(), 56);
    let inst = Instance::new();
    assert!(inst.load(&bytes));
    for (key, value) in saved {
        let id = tayp::params::by_key(key).unwrap_or_else(|| panic!("{key} is gone"));
        assert_eq!(inst.value(id), value.as_f64().unwrap(), "{key}");
    }
}

#[test]
fn a_state_of_a_later_format_is_refused() {
    let inst = Instance::new();
    let now = String::from_utf8(inst.save()).unwrap();
    assert!(now.contains("\"format\":1"));
    assert!(inst.load(now.as_bytes()));
    assert!(!inst.load(now.replace("\"format\":1", "\"format\":2").as_bytes()), "a later format");
    assert!(!inst.load(now.replace("\"format\":1", "\"other\":1").as_bytes()), "no format");
    // a parameter this version does not know is left out, and the rest loads
    assert!(inst.load(now.replace("\"values\":{", "\"values\":{\"from_a_later_version\":1.0,").as_bytes()));
}
