//! A copy whose workspace is in a folder of upstream's repository, rather than at its top.

use std::fs;

use third_party_sync::{CopyPath, Git, Kept, Moves, PatchName, Patched, Pin, Release, Synced};

use crate::fixture::{git, lines, release, write};

const NOTICE: &str = "Changed in Roundhouse's copy of Other, as third_party/README.md lists.";

#[test]
fn a_workspace_in_a_folder_lists_its_kept_members_from_there_and_patches_carry_the_copys_own_notice() {
    let held = tempfile::tempdir().unwrap();
    let work = held.path().canonicalize().unwrap();
    let (upstream, root) = (work.join("upstream"), work.join("root"));
    fs::create_dir(&upstream).unwrap();
    git(&upstream, &["init", "-q"]);
    git(&upstream, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
    let package = |name: &str| format!("[package]\nname = \"{name}\"\nversion.workspace = true\n");
    write(
        &upstream,
        &[
            ("LICENSE.md", "MIT License\n"),
            (
                "libs/rust/Cargo.toml",
                "[workspace]\nmembers = [\n    \"crates/kept\",\n    \"crates/other\",\n]\n\n\
                 [workspace.package]\nversion = \"0.1.0\"\n",
            ),
            ("libs/rust/crates/kept/Cargo.toml", &package("kept")),
            ("libs/rust/crates/kept/src/lib.rs", &lines(12, &[])),
            ("libs/rust/crates/other/Cargo.toml", &package("other")),
            ("libs/rust/crates/other/src/lib.rs", &lines(12, &[])),
            ("site/index.md", "upstream's\n"),
        ],
    );
    let commit = release(&upstream, "v1");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "-q"]);
    write(&root, &[(".gitignore", "target/\n")]);
    let pin = Pin {
        name: "other".to_string(),
        project: "Other".to_string(),
        upstream: format!("file://{}", upstream.display()),
        release: Release::new("v1"),
        commit,
        kept: ["libs/rust/crates/kept", "libs/rust/Cargo.toml", "LICENSE.md"].map(Kept::from).into(),
        manifest: CopyPath::new("libs/rust/Cargo.toml"),
        moves: Moves::Nothing,
    };
    let tool_git = Git::new(std::env::vars_os());

    assert_eq!(
        third_party_sync::sync(&tool_git, &root, &pin).unwrap(),
        Synced::Brought { moved: None, dropped: Vec::new() }
    );
    let copy = root.join("third_party/other/vendor");
    let manifest = fs::read_to_string(copy.join("libs/rust/Cargo.toml")).unwrap();
    assert!(manifest.starts_with(&format!("# {NOTICE}\n")), "{manifest}");
    assert!(manifest.contains("members = [\n    \"crates/kept\",\n]\n"), "{manifest}");
    assert!(copy.join("LICENSE.md").exists() && copy.join("libs/rust/crates/kept/src/lib.rs").exists());
    assert!(!copy.join("libs/rust/crates/other").exists() && !copy.join("site").exists());
    assert!(root.join("third_party/other/other.toml").exists());

    let lib = copy.join("libs/rust/crates/kept/src/lib.rs");
    fs::write(&lib, lines(12, &[(3, "ours")])).unwrap();
    let name = PatchName::parse("ours").unwrap();
    assert_eq!(third_party_sync::patch(&tool_git, &root, &pin, &name).unwrap(), Patched::Added);
    assert_eq!(fs::read_to_string(&lib).unwrap(), format!("// {NOTICE}\n{}", lines(12, &[(3, "ours")])));
    let patch = fs::read_to_string(root.join("third_party/other/patches/ours.patch")).unwrap();
    assert!(patch.contains("a/libs/rust/crates/kept/src/lib.rs") && !patch.contains(NOTICE), "{patch}");
    third_party_sync::verify(&tool_git, &root, &pin).unwrap();
}
