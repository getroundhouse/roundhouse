use std::collections::HashMap;
use std::fmt;

use super::ids::TargetId;

/// The number `snapshot` gives an element, so an agent can act on it later. It stays the element's while the tab
/// shows the same document, through scrolling and changes to the rest of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ElementNumber(pub u32);

impl fmt::Display for ElementNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Chrome's ID for a node of a document, which stays the node's while it's in the document, whatever is laid out or
/// changed around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct BackendNodeId(pub(crate) i64);

/// A node, in the tab's main frame, or in a frame from another site, which Chrome runs as a separate target.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Node {
    pub(crate) frame: Option<TargetId>,
    pub(crate) backend: BackendNodeId,
}

/// Why a number finds no node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unnumbered {
    /// It was given on a page the tab has since left, or reloaded.
    PageChanged,
    /// No snapshot of this page gave it.
    NeverGiven,
}

/// What a numbered element is, as `snapshot` last listed it, so what's done to it can be said without asking the page
/// again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// As the accessibility tree has it, such as `button`.
    pub role: String,
    /// Empty where the element has none.
    pub name: String,
}

/// The numbers given on the document a tab shows, which are kept in memory with the tab, and start again from 1 on the
/// next document.
#[derive(Default)]
pub(crate) struct Numbers {
    document: u64,
    nodes: Vec<(Node, Named)>,
    by_node: HashMap<Node, ElementNumber>,
}

impl Numbers {
    /// The number of `node` on the tab's `document`, which it's given if it has none yet, with what it's now `named`.
    pub(crate) fn number(&mut self, document: u64, node: Node, named: Named) -> ElementNumber {
        if document != self.document {
            *self = Self { document, ..Self::default() };
        }
        if let Some(&number) = self.by_node.get(&node) {
            if let Some((_, was)) = self.at(number) {
                *was = named;
            }
            return number;
        }
        self.nodes.push((node.clone(), named));
        let number = ElementNumber(u32::try_from(self.nodes.len()).unwrap_or(u32::MAX));
        self.by_node.insert(node, number);
        number
    }

    /// The node `number` was given, while the tab shows `document`.
    pub(crate) fn node(&self, document: u64, number: ElementNumber) -> Result<Node, Unnumbered> {
        if document != self.document {
            return Err(if self.nodes.is_empty() { Unnumbered::NeverGiven } else { Unnumbered::PageChanged });
        }
        let at = usize::try_from(number.0).ok().and_then(|number| number.checked_sub(1));
        at.and_then(|at| self.nodes.get(at)).map(|(node, _)| node.clone()).ok_or(Unnumbered::NeverGiven)
    }

    /// What the element `number` was given to was named as last listed, while the tab shows `document`.
    pub(crate) fn named(&self, document: u64, number: ElementNumber) -> Option<&Named> {
        let at = usize::try_from(number.0).ok()?.checked_sub(1)?;
        self.nodes.get(at).filter(|_| document == self.document).map(|(_, named)| named)
    }

    fn at(&mut self, number: ElementNumber) -> Option<&mut (Node, Named)> {
        self.nodes.get_mut(usize::try_from(number.0).ok()?.checked_sub(1)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(backend: i64) -> Node {
        Node { frame: None, backend: BackendNodeId(backend) }
    }

    fn named(name: &str) -> Named {
        Named { role: "button".into(), name: name.into() }
    }

    #[test]
    fn a_node_keeps_its_number_on_its_document_and_the_next_document_numbers_from_one() {
        let mut numbers = Numbers::default();

        let first = [
            numbers.number(1, node(40), named("Search")),
            numbers.number(1, node(7), named("Go")),
            numbers.number(1, node(40), named("Search again")),
        ];
        let found =
            [numbers.node(1, ElementNumber(2)), numbers.node(1, ElementNumber(3)), numbers.node(1, ElementNumber(0))];
        let names = [numbers.named(1, ElementNumber(1)).cloned(), numbers.named(1, ElementNumber(3)).cloned()];
        let left = (numbers.node(2, ElementNumber(1)), numbers.named(2, ElementNumber(1)).cloned());
        let next = numbers.number(2, node(7), named("Next"));

        assert_eq!(first, [ElementNumber(1), ElementNumber(2), ElementNumber(1)]);
        assert_eq!(found, [Ok(node(7)), Err(Unnumbered::NeverGiven), Err(Unnumbered::NeverGiven)]);
        assert_eq!(names, [Some(named("Search again")), None], "named as last listed");
        assert_eq!(left, (Err(Unnumbered::PageChanged), None));
        assert_eq!(next, ElementNumber(1));
        assert_eq!(numbers.node(1, ElementNumber(1)), Err(Unnumbered::PageChanged));
        assert_eq!(numbers.named(2, ElementNumber(1)), Some(&named("Next")));
    }
}
