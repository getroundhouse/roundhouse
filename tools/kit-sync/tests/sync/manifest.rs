//! Upstream's workspace manifest, cut down to the packages the copy keeps.

use kit_sync::{Error, Kept};

use crate::fixture::{CRATES, Stand, kept, workspace, write};

#[test]
fn cutting_the_members_keeps_the_rest_of_upstreams_manifest() {
    let stand = Stand::new();
    write(&stand.upstream, &[("Cargo.toml", &workspace("=0.3.11", "  # Every package"))]);
    let second = stand.release("v2");

    stand.sync("v2", &second).unwrap();

    let manifest: toml::Table = stand.read("Cargo.toml").parse().unwrap();
    assert_eq!(manifest["workspace"]["resolver"].as_str(), Some("2"));
    let package = manifest["workspace"]["package"].as_table().unwrap();
    assert_eq!((package.len(), package["edition"].as_str()), (1, Some("2024")));
    assert_eq!(manifest["workspace"]["members"].as_array().unwrap(), &CRATES.map(toml::Value::from).to_vec());
}

#[test]
fn members_that_cant_be_cut_alone_are_refused() {
    let stand = Stand::new();
    let manifest = workspace("=0.3.11", "").replace("members = [\n", "members = [ # The crates, then [the rest]\n");
    write(&stand.upstream, &[("Cargo.toml", &manifest)]);
    let second = stand.release("v2");

    let refused = stand.sync("v2", &second);

    assert!(matches!(refused, Err(Error::MembersEntangled)), "{refused:?}");
    assert!(!stand.copy.exists());
}

#[test]
fn a_file_left_out_takes_its_target_out_of_its_crates_manifest() {
    let stand = Stand::new();
    let manifest = "[package]\nname = \"gpui-kit\"\nversion = \"0.1.0\"\n\n[[test]]\nname = \"ui\"\n\n\
                    [[test]]\nname = \"rendering\"\n# Needs a GPU.\ntest = false\n\n[[test]]\nname = \"shutdown\"\n";
    write(
        &stand.upstream,
        &[
            ("crates/kit/Cargo.toml", manifest),
            ("crates/kit/tests/ui.rs", "fn main() {}\n"),
            ("crates/kit/tests/rendering.rs", "const FONT: &[u8] = include_bytes!(\"../../web/a.ttf\");\n"),
            ("crates/kit/tests/shutdown/main.rs", "fn main() {}\n"),
        ],
    );
    let second = stand.release("v2");
    let keeping = kept().into_iter().chain([Kept::from("!crates/kit/tests/rendering.rs")]).collect();

    stand.sync_keeping("v2", &second, keeping).unwrap();

    assert!(!stand.copy.join("crates/kit/tests/rendering.rs").exists());
    let cut: toml::Table = stand.read("crates/kit/Cargo.toml").parse().unwrap();
    let tests: Vec<_> = cut["test"].as_array().unwrap().iter().map(|test| test["name"].as_str().unwrap()).collect();
    assert_eq!(tests, ["ui", "shutdown"]);
    assert_eq!(cut["package"]["name"].as_str(), Some("gpui-kit"));
}
