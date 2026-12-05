use std::path::Path;

use anyhow::{Context as _, Result};
use serde::Serialize;
use syn::{Attribute, Item};

use crate::Link;

/// The folders whose Rust holds the tests, from the repo's root.
const FOLDERS: &[&str] = &["apps", "crates", "design", "tools"];

/// A test that names the rule it holds.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct LinkedTest {
    pub name: String,
    /// From the repo's root, such as `crates/client-core/src/calls/command.rs`.
    pub path: String,
    pub line: usize,
    pub unconfirmed: bool,
}

/// A test, and the rule it names: the rule's file in `docs/spec/`, and its slug.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    pub file: String,
    pub rule: String,
    pub test: LinkedTest,
}

/// Every test in the repo at `repo` that names a rule, a test with several attributes once for each.
pub fn linked_tests(repo: &Path) -> Result<Vec<Found>> {
    let mut found = Vec::new();
    for (path, source) in sources(repo)? {
        found.extend(in_source(&path, &source)?);
    }
    Ok(found)
}

/// Each Rust file that could name a rule from a test, by its path from `repo`, with its text.
pub fn sources(repo: &Path) -> Result<Vec<(String, String)>> {
    sources_with(repo, &["spec("])
}

/// Each Rust file with any of `words` in it, by its path from `repo`, with its text.
pub(crate) fn sources_with(repo: &Path, words: &[&str]) -> Result<Vec<(String, String)>> {
    let mut sources = Vec::new();
    for folder in FOLDERS {
        rust_in(repo, &repo.join(folder), words, &mut sources)?;
    }
    Ok(sources)
}

fn rust_in(repo: &Path, folder: &Path, words: &[&str], sources: &mut Vec<(String, String)>) -> Result<()> {
    for entry in std::fs::read_dir(folder).with_context(|| format!("reading {}", folder.display()))? {
        let path = entry?.path();
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        if path.is_dir() && name != "target" && !name.starts_with('.') {
            rust_in(repo, &path, words, sources)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let source = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            if words.iter().any(|words| source.contains(words)) {
                let relative = path.strip_prefix(repo).unwrap_or(&path);
                sources.push((relative.to_string_lossy().replace('\\', "/"), source));
            }
        }
    }
    Ok(())
}

/// The tests in `source` that name a rule. A test inside a macro's call, such as `proptest!`, isn't found.
pub fn in_source(path: &str, source: &str) -> Result<Vec<Found>> {
    let file = syn::parse_file(source).with_context(|| format!("parsing {path}"))?;
    let mut found = Vec::new();
    in_items(path, &file.items, &mut found)?;
    Ok(found)
}

fn in_items(path: &str, items: &[Item], found: &mut Vec<Found>) -> Result<()> {
    for item in items {
        #[expect(clippy::wildcard_enum_match_arm, reason = "only a function is a test, and a module holds them")]
        match item {
            Item::Fn(function) => {
                for attr in function.attrs.iter().filter(|attr| names_a_rule(attr)) {
                    let said: Link = attr.parse_args().with_context(|| format!("{path}: {}", function.sig.ident))?;
                    let ident = &function.sig.ident;
                    let (name, line) = (ident.to_string(), ident.span().start().line);
                    let test = LinkedTest { name, path: path.to_string(), line, unconfirmed: said.unconfirmed };
                    found.push(Found { file: said.file.value(), rule: said.rule.value(), test });
                }
            }
            Item::Mod(module) => {
                if let Some((_, items)) = &module.content {
                    in_items(path, items, found)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// `#[spec(…)]`, or `#[spec_link::spec(…)]` where it isn't imported.
fn names_a_rule(attr: &Attribute) -> bool {
    let segments: Vec<String> = attr.path().segments.iter().map(|segment| segment.ident.to_string()).collect();
    segments == ["spec"] || segments == ["spec_link", "spec"]
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{in_source, linked_tests, sources};

    #[test]
    fn a_test_is_found_under_each_rule_it_names_however_deep_its_module() {
        let lines = [
            "mod tests {",
            "    mod deeper {",
            r#"        #[spec("chats.md", "one")]"#,
            r#"        #[spec_link::spec("chats.md", "two", unconfirmed)]"#,
            "        #[test]",
            "        fn holds_both() {}",
            "    }",
            "}",
        ];
        let source = lines.join("\n");

        let found = in_source("crates/x/src/lib.rs", &source).unwrap();

        let said: Vec<_> =
            found.iter().map(|f| (f.rule.as_str(), f.test.name.as_str(), f.test.line, f.test.unconfirmed)).collect();
        assert_eq!(said, [("one", "holds_both", 6, false), ("two", "holds_both", 6, true)]);
    }

    /// A link the page can't see would leave a choice out of the owner's review, so every attribute in the repo has to
    /// be one it finds, and not, say, inside a `proptest!`.
    #[test]
    fn every_link_in_the_repo_is_found() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let written: usize = sources(&repo)
            .unwrap()
            .iter()
            .flat_map(|(_, source)| source.lines())
            .filter(|line| ["#[spec(", "#[spec_link::spec("].iter().any(|start| line.trim_start().starts_with(start)))
            .count();

        let found = linked_tests(&repo).unwrap();

        assert!(written > 0, "found no links, so this isn't reading the repo");
        assert_eq!(found.len(), written, "a link inside a macro's call isn't found, so move the test out of it");
    }
}
