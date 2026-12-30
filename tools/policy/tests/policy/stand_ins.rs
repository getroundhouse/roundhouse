//! Stand-ins in `tools/stand-ins/` are built by Cargo through artifact dev-dependencies (`bindeps`), never by running
//! `cargo` from inside a test.

use std::collections::BTreeSet;
use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

use super::rust_standards::{add_rust_files, covered_crates};
use super::workspace::workspace;

/// Only CI's test runner, the iOS and release build tools and policy's read-only queries may spawn `cargo`.
const ALLOWED_CARGO_SPAWNERS: &[&str] = &[
    "tools/ci-tests/src/run.rs",
    "tools/iphone/src/cargo.rs",
    "tools/policy/tests/policy/workspace.rs",
    "tools/publish/src/build.rs",
];

/// Finds `Command::new(env!("CARGO"))` and `Command::new("cargo")` in a file's tokens, ignoring comments and strings.
fn spawns_cargo(code: TokenStream) -> bool {
    let tokens: Vec<TokenTree> = code.into_iter().collect();
    for (at, token) in tokens.iter().enumerate() {
        if let TokenTree::Group(group) = token
            && spawns_cargo(group.stream())
        {
            return true;
        }
        let TokenTree::Ident(name) = token else { continue };
        if name != "new" {
            continue;
        }
        let Some(TokenTree::Group(args)) = tokens.get(at + 1) else { continue };
        if args.delimiter() == Delimiter::Parenthesis && is_command_new(&tokens[..at]) && is_cargo_arg(args.stream()) {
            return true;
        }
    }
    false
}

fn is_command_new(before: &[TokenTree]) -> bool {
    matches!(
        before,
        [.., TokenTree::Ident(ty), TokenTree::Punct(first), TokenTree::Punct(second)]
            if ty == "Command" && first.as_char() == ':' && second.as_char() == ':'
    )
}

fn is_cargo_arg(args: TokenStream) -> bool {
    let tokens: Vec<TokenTree> = args.into_iter().collect();
    match tokens.as_slice() {
        [TokenTree::Literal(lit)] => lit.to_string() == r#""cargo""#,
        [TokenTree::Ident(macro_name), TokenTree::Punct(bang), TokenTree::Group(inner)]
            if (macro_name == "env" || macro_name == "option_env") && bang.as_char() == '!' =>
        {
            inner.stream().to_string() == r#""CARGO""#
        }
        _ => false,
    }
}

#[test]
fn every_stand_in_is_a_binary_artifact_behind_testing() {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let root_manifest: toml::Table = std::fs::read_to_string(root.join("Cargo.toml")).unwrap().parse().unwrap();
    let workspace_deps = root_manifest["workspace"]["dependencies"].as_table().unwrap();

    let stand_ins_dir = root.join("tools/stand-ins");
    let mut packages = BTreeSet::new();
    for entry in std::fs::read_dir(&stand_ins_dir).unwrap().map(Result::unwrap) {
        if !entry.file_type().unwrap().is_dir() {
            continue;
        }
        let manifest_path = entry.path().join("Cargo.toml");
        let manifest: toml::Table = std::fs::read_to_string(&manifest_path).unwrap().parse().unwrap();
        let name = manifest["package"]["name"].as_str().unwrap().to_string();
        packages.insert(name.clone());

        assert!(
            !entry.path().join("examples").exists(),
            "{name} still has examples/; stand-ins are [[bin]] targets built via artifact dev-dependencies"
        );
        let bins = manifest.get("bin").and_then(toml::Value::as_array).expect("stand-in declares [[bin]] targets");
        assert!(!bins.is_empty(), "{name} declares no [[bin]] targets");
        for bin in bins {
            let features = bin.get("required-features").and_then(toml::Value::as_array);
            let required: Vec<_> = features.into_iter().flatten().filter_map(toml::Value::as_str).collect();
            assert_eq!(
                required,
                ["testing"],
                "{name}'s bin {:?} must set required-features = [\"testing\"] so product clippy skips it",
                bin.get("name")
            );
        }
        let dep = workspace_deps
            .get(&name)
            .and_then(toml::Value::as_table)
            .unwrap_or_else(|| panic!("{name} must be declared in [workspace.dependencies]"));
        assert_eq!(
            dep.get("artifact").and_then(toml::Value::as_str),
            Some("bin"),
            "{name} in [workspace.dependencies] must set artifact = \"bin\""
        );
    }
    assert!(packages.len() >= 10, "found only {} stand-ins, so this isn't looking in the right place", packages.len());
}

#[test]
fn no_test_runs_cargo() {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let mut files = Vec::new();
    for dir in covered_crates(metadata) {
        add_rust_files(&dir, &mut files);
    }
    assert!(files.len() > 100, "found only {} files, so this isn't looking in the right place", files.len());

    let mut found = Vec::new();
    for file in files {
        let relative = file.strip_prefix(root).unwrap().display().to_string().replace('\\', "/");
        if ALLOWED_CARGO_SPAWNERS.contains(&relative.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        if !text.contains("\"cargo\"") && !text.contains("\"CARGO\"") {
            continue;
        }
        let code: TokenStream = text.parse().unwrap();
        if spawns_cargo(code) {
            found.push(relative);
        }
    }
    assert!(
        found.is_empty(),
        "a test never runs Cargo to build a program: declare the stand-in under tools/stand-ins/ as an artifact \
         dev-dependency and read CARGO_BIN_FILE_... instead, as docs/standards/testing.md says: {found:#?}"
    );
}

#[test]
fn cargo_spawns_are_found_in_code_but_not_in_strings_or_comments() {
    let detects = |code: &str| spawns_cargo(code.parse().unwrap());

    assert!(detects(r#"fn f() { Command::new(env!("CARGO")).arg("build"); }"#));
    assert!(detects(r#"fn f() { std::process::Command::new("cargo"); }"#));
    assert!(detects(r#"fn f() { let _ = Command::new(option_env!("CARGO")); }"#));
    for fine in [
        r#"const NOTE: &str = "Command::new(\"cargo\")"; fn f() {}"#,
        "// Command::new(env!(\"CARGO\"))\nfn f() {}",
        r#"fn f() { Command::new("git").arg("status"); }"#,
    ] {
        assert!(!detects(fine), "{fine}");
    }
}
