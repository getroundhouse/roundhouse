//! Where the images a text points to are, found with the same Markdown parser as the transcript's drawing of a text, so
//! the address an image is kept by is the one a client asks for.

use std::collections::{HashMap, HashSet};

use markdown::ParseOptions;
use markdown::mdast::Node;

use super::LinkedImage;

impl LinkedImage {
    /// An image that refers to an address given elsewhere, as `![The board][board]` does, is at every address given
    /// under that name, since what draws the text takes one of them.
    pub fn addresses(text: &str) -> Vec<String> {
        if !Self::might_have(text) {
            return Vec::new();
        }
        // What draws the text also parses `$` as math, but draws math nobody claims as Markdown again, so an image
        // inside it is still an image.
        //
        // The parser panics on some texts, such as `"a\n===\n---\nb\n==="`, which the agent can write. A text it panics
        // on points to none, so the event's other texts keep their images. The transcript has its own catch, in
        // `parser_panics`, since neither crate depends on the other.
        let Ok(Ok(root)) = std::panic::catch_unwind(|| markdown::to_mdast(text, &ParseOptions::gfm())) else {
            return Vec::new();
        };
        let mut given = HashMap::new();
        walk(&root, &mut |node| {
            if let Node::Definition(definition) = node {
                given.entry(definition.identifier.clone()).or_insert_with(Vec::new).push(definition.url.clone());
            }
        });
        let (mut found, mut seen) = (Vec::new(), HashSet::new());
        walk(&root, &mut |node| {
            let addresses: &[String] = if let Node::Image(image) = node {
                std::slice::from_ref(&image.url)
            } else if let Node::ImageReference(image) = node {
                given.get(&image.identifier).map_or(&[], Vec::as_slice)
            } else {
                &[]
            };
            for address in addresses {
                if seen.insert(address.clone()) {
                    found.push(address.clone());
                }
            }
        });
        found
    }
}

fn walk<'a>(node: &'a Node, visit: &mut impl FnMut(&'a Node)) {
    visit(node);
    for child in node.children().into_iter().flatten() {
        walk(child, visit);
    }
}
