//! Every shipped binary under `apps/` refuses release builds with `testing` enabled, so enabling workspace feature
//! unification locally can't silently ship test code.

use std::collections::HashSet;
use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

use super::workspace::workspace;

fn has_unconditional_release_guard(code: TokenStream, expects_self_testing: bool) -> bool {
    let tokens: Vec<TokenTree> = code.into_iter().collect();
    let mut gated = false;
    let mut at = 0;
    while at < tokens.len() {
        if let Some(next) = skip_outer_attribute(&tokens, at, &mut gated) {
            at = next;
            continue;
        }
        if !gated && is_release_guard_at(&tokens[at..], expects_self_testing) {
            return true;
        }
        if matches!(&tokens[at], TokenTree::Punct(p) if p.as_char() == ';')
            || matches!(&tokens[at], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
        {
            gated = false;
        }
        at += 1;
    }
    false
}

/// Advances past an outer `#[...]` attribute, marking `gated` when it's `cfg` or `cfg_attr`. Leaves inner `#![...]`
/// crate attributes untouched so they don't look like guards on the first item.
fn skip_outer_attribute(tokens: &[TokenTree], at: usize, gated: &mut bool) -> Option<usize> {
    let [TokenTree::Punct(hash), TokenTree::Group(bracket), ..] = &tokens[at..] else {
        return None;
    };
    if hash.as_char() != '#' || bracket.delimiter() != Delimiter::Bracket {
        return None;
    }
    if matches!(bracket.stream().into_iter().next(), Some(TokenTree::Ident(name)) if name == "cfg" || name == "cfg_attr")
    {
        *gated = true;
    }
    Some(at + 2)
}

fn is_release_guard_at(slice: &[TokenTree], expects_self_testing: bool) -> bool {
    let [
        TokenTree::Ident(crate_name),
        TokenTree::Punct(colon1),
        TokenTree::Punct(colon2),
        TokenTree::Ident(macro_name),
        TokenTree::Punct(bang),
        TokenTree::Group(args),
        ..,
    ] = slice
    else {
        return false;
    };
    crate_name == "release_guard"
        && colon1.as_char() == ':'
        && colon2.as_char() == ':'
        && macro_name == "forbid_testing_in_release"
        && bang.as_char() == '!'
        && matches_guard_args(args.stream(), expects_self_testing)
}

fn matches_guard_args(args: TokenStream, expects_self_testing: bool) -> bool {
    let tokens: Vec<TokenTree> = args.into_iter().collect();
    if !expects_self_testing {
        return tokens.is_empty();
    }
    matches!(
        tokens.as_slice(),
        [TokenTree::Ident(key), TokenTree::Punct(eq), TokenTree::Literal(val)]
            if key == "feature" && eq.as_char() == '=' && val.to_string() == r#""testing""#
    )
}

#[test]
fn every_shipped_binary_forbids_testing_in_release() {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let apps_dir = root.join("apps");
    let crates_dir = root.join("crates");
    let members: HashSet<&str> =
        metadata["workspace_members"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect();

    let mut app_packages = 0;
    let mut crate_bins = Vec::new();
    let mut missing = Vec::new();
    let mut tripwire_armed = false;
    for package in metadata["packages"].as_array().unwrap() {
        if !members.contains(package["id"].as_str().unwrap()) {
            continue;
        }
        let manifest = Path::new(package["manifest_path"].as_str().unwrap());
        let name = package["name"].as_str().unwrap();
        if enables_release_guard_testing(package) {
            tripwire_armed = true;
        }
        let bins = bin_targets(package);
        if manifest.starts_with(&crates_dir) && !bins.is_empty() {
            crate_bins.push(name.to_owned());
        } else if manifest.starts_with(&apps_dir) {
            app_packages += 1;
            check_app_binaries(root, name, package, &bins, &mut missing);
        }
    }
    assert!(app_packages >= 5, "found only {app_packages} apps under apps/, so this isn't looking in the right place");
    assert!(
        tripwire_armed,
        "at least one non-shipped workspace member (such as test-hub) must depend on `release-guard` with `testing` \
         so workspace feature unification trips the release guard"
    );
    assert!(
        crate_bins.is_empty(),
        "shipped binaries belong under apps/ so release checks cover them; found [[bin]] in crates/: {crate_bins:?}"
    );
    assert!(missing.is_empty(), "shipped binaries missing the release `testing` guard:\n{}", missing.join("\n"));
}

fn bin_targets(package: &serde_json::Value) -> Vec<&serde_json::Value> {
    package["targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|target| target["kind"].as_array().unwrap().iter().any(|kind| kind == "bin"))
        .collect()
}

fn check_app_binaries(
    root: &Path,
    name: &str,
    package: &serde_json::Value,
    bins: &[&serde_json::Value],
    missing: &mut Vec<String>,
) {
    assert!(!bins.is_empty(), "{name} under apps/ declares no [[bin]] target");
    let has_testing = package["features"].as_object().unwrap().contains_key("testing");
    for bin in bins {
        let src_path = Path::new(bin["src_path"].as_str().unwrap());
        let code: TokenStream = std::fs::read_to_string(src_path).unwrap().parse().unwrap();
        if !has_unconditional_release_guard(code, has_testing) {
            let expected = if has_testing {
                r#"release_guard::forbid_testing_in_release!(feature = "testing");"#
            } else {
                "release_guard::forbid_testing_in_release!();"
            };
            let relative = src_path.strip_prefix(root).unwrap().display();
            missing.push(format!("{relative} ({name}) needs `{expected}`"));
        }
    }
}

fn enables_release_guard_testing(package: &serde_json::Value) -> bool {
    package["dependencies"].as_array().unwrap().iter().any(|dep| {
        dep["name"].as_str() == Some("release-guard")
            && dep["kind"].is_null()
            && dep["features"].as_array().unwrap().iter().any(|feature| feature == "testing")
    })
}

#[test]
fn release_guard_is_found_only_as_an_unconditional_top_level_invocation() {
    let has = |code: &str, self_testing: bool| has_unconditional_release_guard(code.parse().unwrap(), self_testing);

    assert!(has("release_guard::forbid_testing_in_release!(); fn main() {}", false));
    assert!(has(
        r#"#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
           release_guard::forbid_testing_in_release!(feature = "testing");
           fn main() {}"#,
        true,
    ));
    assert!(has("#[cfg(unix)] mod m {} release_guard::forbid_testing_in_release!();", false));

    for bad in [
        r#"release_guard::forbid_testing_in_release!(feature = "testing");"#,
        "fn main() { release_guard::forbid_testing_in_release!(); }",
        "#[cfg(unix)] release_guard::forbid_testing_in_release!();",
        "#[cfg_attr(unix, allow(unused))] release_guard::forbid_testing_in_release!();",
        "// release_guard::forbid_testing_in_release!();\nfn main() {}",
        r#"const NOTE: &str = "release_guard::forbid_testing_in_release!();"; fn main() {}"#,
    ] {
        assert!(!has(bad, false), "unexpectedly accepted for self_testing=false: {bad}");
    }
    assert!(!has("release_guard::forbid_testing_in_release!();", true));
}
