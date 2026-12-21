//! The kit draws each range of a leaf it's given in the colour given with it, so a row doesn't change height as the
//! dimmed part moves.
//!
//! The byte is in the text as written, and a leaf's bytes are in what it shows, which the kit doesn't match up. So the
//! text before the byte is parsed as the whole text is, and ends in the leaf the byte's in, as far into it as the byte.

use std::collections::HashMap;
use std::ops::Range;

use ::transcript::markdown::images_apart;

use super::cache::TextKey;
use super::parse::{Leaf, Parsed, parse_shown};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Dimmed {
    leaf: usize,
    from: usize,
}

impl Dimmed {
    pub(super) fn ranges(self, leaves: &[Leaf]) -> impl Iterator<Item = (u64, Range<usize>)> {
        let shown = leaves.iter().enumerate().skip(self.leaf).map(move |(leaf, shows)| {
            let len = shows.shows().len();
            let from = if leaf == self.leaf { self.from.min(len) } else { 0 };
            (u64::try_from(leaf).unwrap_or(u64::MAX), from..len)
        });
        shown.filter(|(_, range)| !range.is_empty())
    }
}

/// What's parsed of each text before where its dimming starts, by the text, so it's parsed once for each place, rather
/// than on every frame.
#[derive(Default)]
pub(super) struct Dims(HashMap<TextKey, Before>);

struct Before {
    text: String,
    leaves: usize,
    last: Option<Leaf>,
}

impl Dims {
    /// `from` is taken back to a character's start.
    pub(super) fn at(&mut self, known: &TextKey, text: &str, from: usize, parsed: &Parsed) -> Dimmed {
        let before = &text[..text.floor_char_boundary(from)];
        if self.0.get(known).is_none_or(|held| held.text != before) {
            let leaves = parse_shown(images_apart(before).into_owned(), parsed.taken, None).leaves;
            let made = Before { text: before.to_string(), leaves: leaves.len(), last: leaves.last().cloned() };
            self.0.insert(known.clone(), made);
        }
        let held = &self.0[known];
        let Some(last) = &held.last else { return Dimmed { leaf: 0, from: 0 } };
        let leaf = held.leaves - 1;
        let from = parsed.leaves.get(leaf).map_or(0, |whole| {
            let whole = whole.shows();
            let reached = matched(last.shows(), whole);
            // A leaf doesn't end in a space, so one the text before the byte ends with was heard too.
            let space = if before.ends_with(char::is_whitespace) { spaces_at(&whole[reached..]) } else { 0 };
            reached + space
        });
        Dimmed { leaf, from }
    }

    pub(super) fn keep(&mut self, keep: impl Fn(&TextKey) -> bool) {
        self.0.retain(|known, _| keep(known));
    }
}

/// A character of `part` that isn't the next of `whole` is passed over, as a mark left open is.
fn matched(part: &str, whole: &str) -> usize {
    let mut rest = whole.char_indices().peekable();
    let mut reached = 0;
    for c in part.chars() {
        let Some(&(at, next)) = rest.peek() else { break };
        if next == c {
            rest.next();
            reached = at + next.len_utf8();
        }
    }
    reached
}

fn spaces_at(text: &str) -> usize {
    text.len() - text.trim_start().len()
}

#[cfg(test)]
mod tests {
    use gpui_kit::ElementId;

    use super::super::parse::{Taken, parse};
    use super::*;

    fn dimmed(text: &str, from: usize) -> Vec<(u64, String)> {
        let parsed = parse(text.to_string(), Taken::Standard);
        let known = TextKey(ElementId::Name("reply".into()));
        let dimmed = Dims::default().at(&known, text, from, &parsed);
        let shown = dimmed.ranges(&parsed.leaves);
        shown
            .map(|(leaf, range)| (leaf, parsed.leaves[usize::try_from(leaf).unwrap()].shows()[range].to_string()))
            .collect()
    }

    fn leaves(said: &[(u64, &str)]) -> Vec<(u64, String)> {
        said.iter().map(|(leaf, shows)| (*leaf, (*shows).to_string())).collect()
    }

    #[test]
    fn a_text_is_dimmed_from_where_its_byte_is_drawn_without_its_marks() {
        let text = "I'd **keep the badge** and let it shrink, then hide it.\n\nThe name stays.";

        let at_then = text.find("then").unwrap();
        assert_eq!(dimmed(text, at_then), leaves(&[(0, "then hide it."), (1, "The name stays.")]));

        let inside_bold = text.find("the badge").unwrap();
        assert_eq!(
            dimmed(text, inside_bold),
            leaves(&[(0, "the badge and let it shrink, then hide it."), (1, "The name stays.")]),
            "a mark left open before it is passed over"
        );

        assert_eq!(dimmed(text, text.find("The name").unwrap()), leaves(&[(1, "The name stays.")]));
        assert_eq!(
            dimmed(text, 0),
            leaves(&[(0, "I'd keep the badge and let it shrink, then hide it."), (1, "The name stays.")])
        );
    }

    #[test]
    fn a_byte_inside_a_character_is_taken_back_to_its_start() {
        let text = "Café first, then the rest.";

        let inside = text.find('é').unwrap() + 1;

        assert_eq!(dimmed(text, inside), leaves(&[(0, "é first, then the rest.")]));
    }

    #[test]
    fn the_text_before_the_byte_is_parsed_once_for_each_place() {
        let text = "Heard so far, and not yet.";
        let parsed = parse(text.to_string(), Taken::Standard);
        let known = TextKey(ElementId::Name("reply".into()));
        let mut dims = Dims::default();
        assert_eq!(dims.at(&known, text, 6, &parsed), Dimmed { leaf: 0, from: 6 });

        dims.0.get_mut(&known).unwrap().last = Some(Leaf::text("Heard so".to_string()));

        assert_eq!(dims.at(&known, text, 6, &parsed), Dimmed { leaf: 0, from: 9 }, "what it held is what it goes by");
        assert_eq!(dims.at(&known, text, 3, &parsed), Dimmed { leaf: 0, from: 3 }, "until the place moves");
    }
}
