//! What's being designed is built in a module named `on_boards`, in the crate it would join, and only boards show it,
//! as `docs/decisions/boards-show-the-app.md` says. So nothing but a board uses it, and a board uses each piece of it,
//! which means a question's options go once it's taken off its board.

use std::collections::BTreeSet;
use std::path::Path;

use proc_macro2::{TokenStream, TokenTree};

use super::rust_standards::{add_rust_files, covered_crates, is_a_board};
use super::workspace::workspace;

const MODULE: &str = "on_boards";

/// Whether a file is part of a crate's `on_boards` module, as `on_boards.rs` or a file in a folder named for it.
fn in_on_boards(file: &Path) -> bool {
    file.file_stem().is_some_and(|stem| stem == MODULE) || file.components().any(|part| part.as_os_str() == MODULE)
}

/// Every token in `code`, with what's in a group, such as a call's arguments, in its place.
fn flattened(code: TokenStream, into: &mut Vec<TokenTree>) {
    for token in code {
        match token {
            TokenTree::Group(group) => flattened(group.stream(), into),
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => into.push(token),
        }
    }
}

fn is_word(token: &TokenTree, word: &str) -> bool {
    matches!(token, TokenTree::Ident(ident) if ident == word)
}

fn is_punct(token: &TokenTree, punct: char) -> bool {
    matches!(token, TokenTree::Punct(found) if found.as_char() == punct)
}

/// How often `code` names `on_boards`, other than as `pub mod on_boards;`, which only declares it. A string or a
/// comment that says it doesn't count.
fn uses(code: TokenStream) -> usize {
    let mut tokens = Vec::new();
    flattened(code, &mut tokens);
    let declares = |at: usize| match (at.checked_sub(2).map(|before| &tokens[before..at]), tokens.get(at + 1)) {
        (Some([public, module]), Some(semicolon)) => {
            is_word(public, "pub") && is_word(module, "mod") && is_punct(semicolon, ';')
        }
        _ => false,
    };
    (0..tokens.len()).filter(|&at| is_word(&tokens[at], MODULE) && !declares(at)).count()
}

/// The functions `code` makes public outside any block, which are what a board calls. A public type, such as what they
/// return, isn't one, since a board needn't name it.
fn pieces(code: TokenStream) -> Vec<String> {
    let tokens: Vec<TokenTree> = code.into_iter().collect();
    let public = |at: usize| match at.checked_sub(1).map(|before| &tokens[before]) {
        Some(constant) if is_word(constant, "const") => {
            at.checked_sub(2).is_some_and(|before| is_word(&tokens[before], "pub"))
        }
        Some(before) => is_word(before, "pub"),
        None => false,
    };
    (0..tokens.len().saturating_sub(1))
        .filter(|&at| is_word(&tokens[at], "fn") && public(at))
        .filter_map(|at| match &tokens[at + 1] {
            TokenTree::Ident(name) => Some(name.to_string()),
            TokenTree::Group(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => None,
        })
        .collect()
}

/// What `code` names as `on_boards::name`.
fn named(code: TokenStream) -> Vec<String> {
    let mut tokens = Vec::new();
    flattened(code, &mut tokens);
    tokens
        .windows(4)
        .filter_map(|four| match four {
            [module, first, second, TokenTree::Ident(name)]
                if is_word(module, MODULE) && is_punct(first, ':') && is_punct(second, ':') =>
            {
                Some(name.to_string())
            }
            _ => None,
        })
        .collect()
}

/// Each Rust file in the workspace that's in `on_boards` or says it, as (path from the repo root, its code).
fn saying_on_boards() -> Vec<(String, TokenStream)> {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let mut files = Vec::new();
    for dir in covered_crates(metadata) {
        add_rust_files(&dir, &mut files);
    }
    assert!(files.len() > 100, "found only {} files, so this isn't looking in the right place", files.len());
    files
        .into_iter()
        .filter_map(|file| {
            let text = std::fs::read_to_string(&file).unwrap();
            let path = file.strip_prefix(root).unwrap().display().to_string();
            (in_on_boards(Path::new(&path)) || text.contains(MODULE)).then(|| (path, text.parse().unwrap()))
        })
        .collect()
}

fn a_board(path: &str) -> bool {
    is_a_board(Path::new(""), Path::new(path))
}

#[test]
fn nothing_but_a_board_uses_on_boards() {
    let using: Vec<String> = saying_on_boards()
        .into_iter()
        .filter(|(path, code)| !a_board(path) && !in_on_boards(Path::new(path)) && uses(code.clone()) > 0)
        .map(|(path, _)| path)
        .collect();

    assert!(
        using.is_empty(),
        "only a board uses `on_boards`, which is what's being designed and isn't decided. Move what's chosen out of \
         `on_boards` to use it here: {using:?}"
    );
}

#[test]
fn a_board_uses_each_piece_of_on_boards() {
    let files = saying_on_boards();
    let on_a_board: BTreeSet<String> =
        files.iter().filter(|(path, _)| a_board(path)).flat_map(|(_, code)| named(code.clone())).collect();
    let unused: Vec<String> = files
        .iter()
        .filter(|(path, _)| in_on_boards(Path::new(path)))
        .flat_map(|(path, code)| pieces(code.clone()).into_iter().map(move |piece| (path, piece)))
        .filter(|(_, piece)| !on_a_board.contains(piece))
        .map(|(path, piece)| format!("{path}: {piece}"))
        .collect();

    assert!(
        unused.is_empty(),
        "no board names these as `on_boards::name`, so their question is answered or gone. Move the option chosen out \
         of `on_boards` and delete the rest: {unused:?}"
    );
}

#[test]
fn a_use_of_on_boards_is_found_in_code_but_not_where_it_is_declared_or_said() {
    let uses = |code: &str| uses(code.parse().unwrap());

    assert_eq!(uses("frame(\"chip\", look::on_boards::chip_as_small_control(ChipSize::Regular))"), 1);
    assert_eq!(uses("pub use on_boards::chip_as_small_control;"), 1);
    assert_eq!(uses("use crate::on_boards; fn f() { on_boards::g() }"), 2);
    assert_eq!(uses("pub(crate) mod on_boards;"), 1);
    assert_eq!(uses("mod on_boards;"), 1);
    for fine in [
        "pub mod on_boards;",
        "#[cfg(test)] pub mod on_boards;",
        "/// Not in `on_boards`.\nfn f() {}",
        "const MODULE: &str = \"on_boards\";",
        "fn uses_on_boards() {}",
    ] {
        assert_eq!(uses(fine), 0, "{fine}");
    }
}

#[test]
fn a_piece_is_a_public_function_a_board_names_by_its_path() {
    let pieces = |code: &str| pieces(code.parse().unwrap());
    let named = |code: &str| named(code.parse().unwrap());

    assert_eq!(
        pieces(
            "/// A chip.\npub fn chip_as_small_control() -> Undecided { x() }
             pub const fn small() -> u8 { 24 }
             pub(crate) fn height() {}
             const fn private() {}
             fn also_private() {}
             impl Undecided { pub fn method(self) {} }
             pub struct Undecided;"
        ),
        ["chip_as_small_control", "small"]
    );
    assert_eq!(
        named("frame(\"chip\", look::on_boards::chip_as_small_control(ChipKind::File, ChipSize::Regular, \"notice\"))"),
        ["chip_as_small_control"]
    );
    assert_eq!(named("look::chip(ChipKind::File, ChipSize::Regular, \"on_boards::chip\")"), Vec::<String>::new());
}
