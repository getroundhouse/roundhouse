//! Finds `cfg` attributes and `cfg!` calls in a Rust file that differ between macOS and Linux.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use cargo_platform::{Cfg, CfgExpr};
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::visit::{self, Visit};
use syn::{Attribute, Item, Meta};

/// How a file's platform `cfg`s affect the target it belongs to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FileDifference {
    None,
    /// Inner `#![cfg]` or a platform `cfg` inside code other than external `mod foo;` declarations.
    WholeFile,
    /// Only external `mod foo;` declarations carry a platform `cfg`.
    OnlyModules(BTreeSet<String>),
}

/// Parses `source` as Rust and reports whether any `cfg` differs between macOS and Linux.
///
/// Comments and string literals are ignored; `cfg`s inside macro bodies such as `cfg_if!` are scanned.
pub(crate) fn analyze(source: &str) -> Result<FileDifference> {
    if !source.contains("target_os") && !source.contains("target_vendor") {
        return Ok(FileDifference::None);
    }
    let file = syn::parse_file(source).context("parsing Rust source")?;
    if attrs_differ(&file.attrs) {
        return Ok(FileDifference::WholeFile);
    }

    let mut only_modules = BTreeSet::new();
    for item in &file.items {
        if let Item::Mod(item_mod) = item
            && item_mod.content.is_none()
        {
            if attrs_differ(&item_mod.attrs) {
                only_modules.insert(item_mod.ident.to_string());
            }
            continue;
        }
        let mut visitor = PlatformVisitor { found: false };
        visitor.visit_item(item);
        if visitor.found {
            return Ok(FileDifference::WholeFile);
        }
    }

    if only_modules.is_empty() { Ok(FileDifference::None) } else { Ok(FileDifference::OnlyModules(only_modules)) }
}

struct PlatformVisitor {
    found: bool,
}

impl<'ast> Visit<'ast> for PlatformVisitor {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        if self.found {
            return;
        }
        if attr_differs(attr) {
            self.found = true;
            return;
        }
        visit::visit_attribute(self, attr);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if self.found {
            return;
        }
        self.found =
            if mac.path.is_ident("cfg") { predicate_differs(&mac.tokens) } else { tokens_differ(mac.tokens.clone()) };
    }
}

fn attrs_differ(attrs: &[Attribute]) -> bool {
    attrs.iter().any(attr_differs)
}

fn attr_differs(attr: &Attribute) -> bool {
    let Meta::List(list) = &attr.meta else { return false };
    if list.path.is_ident("cfg") {
        predicate_differs(&list.tokens)
    } else if list.path.is_ident("cfg_attr") {
        cfg_attr_differs(list.tokens.clone())
    } else {
        false
    }
}

fn cfg_attr_differs(tokens: TokenStream) -> bool {
    let list: Vec<TokenTree> = tokens.into_iter().collect();
    let mut parts = list.split(|token| matches!(token, TokenTree::Punct(punct) if punct.as_char() == ','));
    let Some(condition) = parts.next() else { return false };
    predicate_differs(&condition.iter().cloned().collect())
        || parts.any(|nested| attr_tokens_differ(nested.iter().cloned().collect()))
}

fn attr_tokens_differ(tokens: TokenStream) -> bool {
    let list: Vec<TokenTree> = tokens.into_iter().collect();
    match list.as_slice() {
        [TokenTree::Ident(name), TokenTree::Group(group)] if group.delimiter() == Delimiter::Parenthesis => {
            if name == "cfg" {
                predicate_differs(&group.stream())
            } else if name == "cfg_attr" {
                cfg_attr_differs(group.stream())
            } else {
                false
            }
        }
        _ => false,
    }
}

/// Scans a macro body's tokens for `#[cfg(...)]`, `#[cfg_attr(...)]` and `cfg!(...)`.
fn tokens_differ(tokens: TokenStream) -> bool {
    let list: Vec<TokenTree> = tokens.into_iter().collect();
    for (at, token) in list.iter().enumerate() {
        let TokenTree::Group(group) = token else { continue };
        let is_attr = matches!(&list[..at], [.., TokenTree::Punct(hash)] if hash.as_char() == '#')
            || matches!(
                &list[..at],
                [.., TokenTree::Punct(hash), TokenTree::Punct(bang)]
                    if hash.as_char() == '#' && bang.as_char() == '!'
            );
        if is_attr && group.delimiter() == Delimiter::Bracket && attr_tokens_differ(group.stream()) {
            return true;
        }
        let is_cfg_macro = matches!(
            &list[..at],
            [.., TokenTree::Ident(name), TokenTree::Punct(bang)] if name == "cfg" && bang.as_char() == '!'
        );
        if (is_cfg_macro && predicate_differs(&group.stream())) || tokens_differ(group.stream()) {
            return true;
        }
    }
    false
}

/// Whether a `cfg` predicate names macOS, iOS, Apple or Linux. `unix` is true on both Mac and Linux, so it doesn't.
fn predicate_differs(tokens: &TokenStream) -> bool {
    tokens.to_string().parse::<CfgExpr>().is_ok_and(|expr| cfg_expr_differs(&expr))
}

fn cfg_expr_differs(expr: &CfgExpr) -> bool {
    match expr {
        CfgExpr::Not(inner) => cfg_expr_differs(inner),
        CfgExpr::All(list) | CfgExpr::Any(list) => list.iter().any(cfg_expr_differs),
        CfgExpr::Value(Cfg::KeyPair(key, value)) => {
            (key == "target_os" && matches!(value.as_str(), "macos" | "ios" | "linux"))
                || (key == "target_vendor" && value == "apple")
        }
        CfgExpr::Value(Cfg::Name(_)) | CfgExpr::True | CfgExpr::False => false,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{FileDifference, analyze};

    #[test]
    fn ignores_comments_strings_and_unix_cfg() {
        let code = r##"
            // #[cfg(target_os = "macos")]
            const SAMPLE: &str = r#"#[cfg(target_os = "macos")] fn f() {}"#;
            #[cfg(unix)]
            fn spawn() {}
        "##;
        assert_eq!(analyze(code).unwrap(), FileDifference::None);
    }

    #[test]
    fn detects_cfg_attributes_and_cfg_macro() {
        assert_eq!(analyze(r#"#[cfg(target_os = "macos")] fn mac() {}"#).unwrap(), FileDifference::WholeFile);
        assert_eq!(analyze(r#"#![cfg(target_vendor = "apple")]"#).unwrap(), FileDifference::WholeFile);
        assert_eq!(
            analyze(r#"#[cfg_attr(not(target_os = "linux"), inline)] fn f() {}"#).unwrap(),
            FileDifference::WholeFile
        );
        assert_eq!(
            analyze(r#"fn f() -> bool { cfg!(any(target_os = "macos", target_os = "ios")) }"#).unwrap(),
            FileDifference::WholeFile
        );
        assert_eq!(
            analyze(r#"proptest! { #[test] fn p() { let _ = cfg!(target_os = "macos"); } }"#).unwrap(),
            FileDifference::WholeFile
        );
    }

    #[test]
    fn external_mod_declarations_only_name_their_modules() {
        let code = r#"
            mod plain;
            #[cfg(target_os = "macos")]
            mod staying_awake;
            #[cfg(target_os = "linux")]
            mod linux_only;
        "#;
        assert_eq!(
            analyze(code).unwrap(),
            FileDifference::OnlyModules(BTreeSet::from(["linux_only".to_string(), "staying_awake".to_string()]))
        );
    }
}
