//! Check log events and telemetry registration against the observability and layer rules in `docs/principles/`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};

use super::rust_standards::{add_rust_files, covered_crates};
use super::workspace::workspace;

const LOGGING: &[&str] = &["error", "warn", "info", "debug", "trace"];

fn loose_events(code: TokenStream) -> Vec<String> {
    let tokens: Vec<TokenTree> = code.into_iter().collect();
    let mut found = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        if let TokenTree::Group(group) = token {
            found.extend(loose_events(group.stream()));
        }
        if let TokenTree::Ident(name) = token
            && LOGGING.iter().any(|logging| name == logging)
            && let [TokenTree::Punct(bang), TokenTree::Group(event), ..] = &tokens[at + 1..]
            && bang.as_char() == '!'
            && !keeps_the_rule(event.stream())
        {
            found.push(format!("{name}!({})", event.stream()));
        }
    }
    found
}

fn keeps_the_rule(event: TokenStream) -> bool {
    let tokens: Vec<TokenTree> = event.into_iter().collect();
    let named = match tokens.as_slice() {
        [TokenTree::Ident(name), TokenTree::Punct(colon), TokenTree::Literal(value), ..] => {
            name == "name"
                && colon.as_char() == ':'
                && colon.spacing() == Spacing::Alone
                && is_a_name(&value.to_string())
        }
        _ => false,
    };
    let trailing = |token: &TokenTree| matches!(token, TokenTree::Punct(comma) if comma.as_char() == ',');
    let parts: Vec<&[TokenTree]> = tokens.split(trailing).filter(|part| !part.is_empty()).collect();
    let said = match parts.last() {
        Some([TokenTree::Literal(message)]) => {
            let message = message.to_string();
            message.starts_with('"') && !message.contains(['{', '}'])
        }
        _ => false,
    };
    named && said
}

/// Such as `"github.read.failed"`, which says what happened and to what.
fn is_a_name(literal: &str) -> bool {
    let Some(name) = literal.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) else { return false };
    let part = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    name.contains('.') && name.split('.').all(part)
}

#[test]
fn an_event_keeps_the_rule_with_a_name_a_fixed_message_and_its_values_as_fields() {
    let loose = |code: &str| loose_events(code.parse().unwrap()).len();

    for kept in [
        r#"warn!(name: "github.read.failed", %workspace_id, ?error, tries = 2, "Couldn't read pull requests");"#,
        r#"tracing::info!(name: "app.started", "Started");"#,
        r#"if failed { error!(name: "store.write_failed", error = f(a, b), "Couldn't write",); }"#,
        r#"let text = "info!(said)"; // warn!("{said}")"#,
        "macro_rules! warn { () => {} }",
    ] {
        assert_eq!(loose(kept), 0, "{kept}");
    }
    for broken in [
        r#"warn!("couldn't read pull requests");"#,
        r#"warn!(name: "failed", "Couldn't read");"#,
        r#"warn!(name: "github.read.Failed", "Couldn't read");"#,
        r#"warn!(name: "github.read.failed", "Couldn't read: {error}");"#,
        r#"warn!(name: "github.read.failed", "Couldn't read: {}", error);"#,
        r#"warn!(name: "github.read.failed", %error);"#,
        r#"warn!(name: "github.read.failed");"#,
        r#"match read { Err(e) => tracing::debug!(%e, "couldn't read"), Ok(_) => {} }"#,
    ] {
        assert_eq!(loose(broken), 1, "{broken}");
    }
    assert_eq!(loose(r#"warn!(name: "a.b", "Couldn't", {warn!("inside")});"#), 2, "one in another");
}

#[test]
fn every_event_has_a_name_a_fixed_message_and_its_values_as_fields() {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let mut loose = Vec::new();
    let crates = covered_crates(metadata);
    assert!(crates.len() > 10, "found only {} crates, so this isn't looking in the right place", crates.len());
    for dir in crates {
        let mut files = Vec::new();
        add_rust_files(&dir, &mut files);
        for file in files.iter().filter(|file| !is_a_test(file.strip_prefix(&dir).unwrap())) {
            let text = std::fs::read_to_string(file).unwrap();
            if !text.contains('!') || !LOGGING.iter().any(|name| text.contains(name)) {
                continue;
            }
            let code: TokenStream = text.parse().unwrap();
            let found = loose_events(code);
            if !found.is_empty() {
                loose.push(format!("{}: {found:#?}", file.strip_prefix(root).unwrap().display()));
            }
        }
    }
    assert!(
        loose.is_empty(),
        "give each event a name, a message with no value in it, and its values as fields: {loose:#?}"
    );
}

/// A test can log what it likes.
fn is_a_test(path: &Path) -> bool {
    path.components().any(|part| part.as_os_str() == "tests" || part.as_os_str() == "tests.rs")
}

/// A crate's events are from its library's name, or its program's, which `telemetry_sdk::levels::OURS` has to list at
/// `info`.
#[test]
fn every_crate_that_logs_is_one_of_ours() {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let ours: BTreeSet<_> = string_list(&root.join("crates/telemetry-sdk/src/levels.rs"), "OURS").into_iter().collect();
    let logs = |package: &&serde_json::Value| {
        package["dependencies"].as_array().unwrap().iter().any(|on| on["name"] == "tracing" && on["kind"].is_null())
    };
    let members: BTreeSet<&str> =
        metadata["workspace_members"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect();
    let from: BTreeSet<String> = metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|package| members.contains(package["id"].as_str().unwrap()))
        .filter(logs)
        .flat_map(|package| {
            let targets = package["targets"].as_array().unwrap();
            let of = |kind: &'static str| {
                targets.iter().filter(move |target| target["kind"].as_array().unwrap().iter().any(|is| is == kind))
            };
            // A crate with a library logs from it, and its program only starts it.
            let from: Vec<_> = if of("lib").next().is_some() { of("lib").collect() } else { of("bin").collect() };
            from.into_iter().map(|target| target["name"].as_str().unwrap().replace('-', "_"))
        })
        .collect();
    assert_eq!(ours, from, "`telemetry_sdk::levels::OURS` has each crate that logs, and no other");
}

#[test]
fn every_telemetry_file_is_registered_exactly_once() {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let registry = "crates/client-signals/src/registry.rs";
    let mut registered = BTreeSet::new();
    for path in string_list(&root.join(registry), "DECLARATIONS") {
        assert!(registered.insert(PathBuf::from(&path)), "duplicate {path} in {registry}");
    }

    let mut found = BTreeSet::new();
    for package in covered_crates(metadata) {
        let package = package.strip_prefix(root).unwrap();
        let src = package.join("src");
        if (package.starts_with("apps") || package.starts_with("crates")) && root.join(&src).is_dir() {
            find_declarations(root, &src, &mut found);
        }
    }
    let missing: Vec<_> = found.difference(&registered).collect();
    let stale: Vec<_> = registered.difference(&found).collect();
    assert!(missing.is_empty() && stale.is_empty(), "in {registry}, add {missing:?} and remove {stale:?}");
}

fn find_declarations(root: &Path, dir: &Path, found: &mut BTreeSet<PathBuf>) {
    for entry in std::fs::read_dir(root.join(dir)).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let path = dir.join(entry.file_name());
        if kind.is_dir() {
            find_declarations(root, &path, found);
        } else if kind.is_file() && entry.file_name() == "telemetry.json" {
            found.insert(path);
        }
    }
}

fn string_list(path: &Path, constant: &str) -> Vec<String> {
    let source = std::fs::read_to_string(path).unwrap();
    let tokens: Vec<TokenTree> = source.parse::<TokenStream>().unwrap().into_iter().collect();
    let named = tokens.iter().position(|token| matches!(token, TokenTree::Ident(name) if name == constant)).unwrap();
    let list = tokens[named..].iter().find_map(|token| match token {
        // After the type, which is in brackets too.
        TokenTree::Group(group) if group.delimiter() == Delimiter::Bracket => {
            let strings: Vec<String> = group
                .stream()
                .into_iter()
                .filter_map(|token| match token {
                    TokenTree::Literal(literal) => Some(literal.to_string().trim_matches('"').to_owned()),
                    TokenTree::Group(_) | TokenTree::Ident(_) | TokenTree::Punct(_) => None,
                })
                .collect();
            (!strings.is_empty()).then_some(strings)
        }
        TokenTree::Group(_) | TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => None,
    });
    list.unwrap()
}
