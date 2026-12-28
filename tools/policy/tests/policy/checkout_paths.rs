//! A cached library can run after the checkout that built it has gone. Check where it takes a value from the
//! compiler, including values a build script passes through `cargo::rustc-env`.

use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

use super::rust_standards::add_rust_files;
use super::workspace::workspace;

fn reviewed(package: &str, name: &str) -> bool {
    match name {
        "CARGO_PKG_VERSION"
        | "ROUNDHOUSE_BUILD"
        | "ROUNDHOUSE_BUILD_NUMBER"
        | "ROUNDHOUSE_UPDATE_KEY"
        | "ROUNDHOUSE_UPDATE_URL" => true,
        // The Mac test checks that the path is relative to the program's profile directory.
        "ROUNDHOUSE_NOW_PLAYING" => package == "now-playing",
        // The gallery compares pictures with files in this checkout. Keep this variable verbatim in sccache.
        "CARGO_MANIFEST_DIR" => package == "spec-screens",
        _ => false,
    }
}

fn reads(code: TokenStream, found: &mut Vec<String>) {
    let tokens: Vec<_> = code.into_iter().collect();
    let mut test = false;
    for (at, token) in tokens.iter().enumerate() {
        if matches!(token, TokenTree::Punct(p) if p.as_char() == ';') {
            test = false;
        }
        let TokenTree::Group(group) = token else { continue };
        if group.delimiter() == Delimiter::Bracket
            && matches!(&tokens[..at], [.., TokenTree::Punct(hash)] if hash.as_char() == '#')
        {
            let attribute = group.stream().to_string().replace(' ', "");
            test |= matches!(attribute.as_str(), "test" | "cfg(test)" | r#"cfg(any(test,feature="testing"))"#);
        }
        if test {
            if group.delimiter() == Delimiter::Brace {
                test = false;
            }
            continue;
        }
        if let [.., TokenTree::Ident(name), TokenTree::Punct(bang)] = &tokens[..at]
            && bang.as_char() == '!'
        {
            match name.to_string().as_str() {
                // Only the file's contents reach the library.
                "include" | "include_str" | "include_bytes" => continue,
                "env" | "option_env" => {
                    let input = group.stream().to_string();
                    let variable = match group.stream().into_iter().next() {
                        Some(TokenTree::Literal(lit)) => lit.to_string().split('"').nth(1).map(str::to_owned),
                        _ => None,
                    };
                    found.push(variable.unwrap_or(input));
                    continue;
                }
                _ => {}
            }
        }
        reads(group.stream(), found);
    }
}

#[test]
fn a_library_keeps_no_path_to_the_checkout_that_built_it() {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let mut unreviewed = Vec::new();
    let packages = metadata["packages"].as_array().unwrap();
    for package in packages {
        let name = package["name"].as_str().unwrap();
        let targets = package["targets"].as_array().unwrap();
        let Some(lib) = targets.iter().find(|target| matches!(target["kind"][0].as_str(), Some("lib" | "rlib"))) else {
            continue;
        };
        let src = Path::new(lib["src_path"].as_str().unwrap()).parent().unwrap();
        let mut files = Vec::new();
        add_rust_files(src, &mut files);
        for file in files {
            let path = file.strip_prefix(src).unwrap();
            if path == Path::new("main.rs")
                || path.starts_with("bin")
                || path
                    .iter()
                    .any(|part| matches!(part.to_str(), Some("tests" | "tests.rs" | "testing" | "testing.rs")))
            {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            if !text.contains("env") {
                continue;
            }
            let mut names = Vec::new();
            reads(text.parse().unwrap(), &mut names);
            for variable in names {
                if !reviewed(name, &variable) {
                    unreviewed.push(format!("{} reads {variable}", file.strip_prefix(root).unwrap().display()));
                }
            }
        }
    }
    assert!(
        unreviewed.is_empty(),
        "A cached library can run in another checkout. Resolve paths at runtime. For a new compile-time value, \
         check that it is portable before listing it in checkout_paths.rs.\n{}",
        unreviewed.join("\n")
    );
}

#[test]
fn only_values_kept_by_the_library_need_review() {
    let mut found = Vec::new();
    let source = r##"
        #[cfg(test)] mod tests { fn fixture() { env!("CARGO_MANIFEST_DIR"); } }
        #[cfg(any(test, feature = "testing"))] fn helper() { env!("OUT_DIR"); }
        include!(concat!(env!("OUT_DIR"), "/generated.rs"));
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/icon"));
        include_str!(env!("FILE"));
        // env!("COMMENT")
        let example = r#"env!("TEXT")"#;
        const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data");
        fn path() { std::option_env! { r#"CARGO_MANIFEST_PATH"# }; }
        macro_rules! file { () => { env!("OUT_DIR", "missing") }; }
        let custom = env!("MY_BUILT_LIBRARY");
        let version = env!("CARGO_PKG_VERSION");
    "##;

    reads(source.parse().unwrap(), &mut found);

    found.retain(|name| !reviewed("example", name));
    assert_eq!(found, ["CARGO_MANIFEST_DIR", "CARGO_MANIFEST_PATH", "OUT_DIR", "MY_BUILT_LIBRARY"]);
}
