use std::ops::Range;

use crate::find::Needle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typos {
    Literal,
    Swap,
    SwapOrMissingLetter,
    OneEdit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Spelling {
    Whole,
    Partial,
    Corrected,
}

#[derive(Clone, Debug)]
pub struct Term {
    pub(super) literal: Needle,
    pub(super) typos: Typos,
    whole: bool,
}

impl Term {
    pub(super) fn new(literal: Needle, whole: bool) -> Self {
        // Replacing one letter of a short word brings in unrelated words like "hub" and "sub".
        // A code fragment, a number or punctuation should keep its spelling.
        let typos = if literal.query().chars().all(char::is_alphabetic) {
            match literal.folded.len() {
                0..=2 => Typos::Literal,
                3..=4 => Typos::Swap,
                5 => Typos::SwapOrMissingLetter,
                _ => Typos::OneEdit,
            }
        } else {
            Typos::Literal
        };
        Self { literal, typos, whole }
    }

    pub fn folded(&self) -> &[char] {
        &self.literal.folded
    }

    pub fn typos(&self) -> Typos {
        self.typos
    }

    pub(super) fn occurrences(&self, text: &str) -> (Spelling, Vec<Range<usize>>) {
        let mut ranges: Vec<_> = self.literal.ranges(text).collect();
        let whole = |r: &Range<usize>| {
            !text[..r.start].ends_with(char::is_alphanumeric) && !text[r.end..].starts_with(char::is_alphanumeric)
        };
        if !self.whole && !ranges.is_empty() && !ranges.iter().any(whole) {
            return (Spelling::Partial, ranges);
        }
        ranges.retain(whole);
        if ranges.is_empty() {
            (Spelling::Corrected, self.corrections(text).collect())
        } else {
            (Spelling::Whole, ranges)
        }
    }

    pub(super) fn corrections<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        let mut word = Vec::new();
        let separator = |c: char| !c.is_alphanumeric();
        let mut offset = 0;
        let text = if self.typos == Typos::Literal { "" } else { text };
        text.split_inclusive(separator).filter_map(move |chunk| {
            let start = offset;
            offset += chunk.len();
            let part = chunk.trim_end_matches(separator);
            if part.is_empty() || (part.is_ascii() && part.len().abs_diff(self.folded().len()) > 1) {
                return None;
            }
            word.clear();
            word.extend(part.chars().flat_map(char::to_lowercase).take(self.folded().len() + 2));
            one_edit(self.folded(), &word, self.typos).then_some(start..start + part.len())
        })
    }
}

/// After the first difference, the rest must agree exactly once the edit is undone.
fn one_edit(query: &[char], word: &[char], typos: Typos) -> bool {
    if query.len().abs_diff(word.len()) > 1 {
        return false;
    }
    let prefix = query.iter().zip(word).take_while(|(a, b)| a == b).count();
    let (a, b) = (&query[prefix..], &word[prefix..]);
    if let ([x, y, rest_a @ ..], [u, v, rest_b @ ..]) = (a, b)
        && x == v
        && y == u
        && rest_a == rest_b
    {
        return true;
    }
    match a.len().cmp(&b.len()) {
        std::cmp::Ordering::Less => matches!(typos, Typos::SwapOrMissingLetter | Typos::OneEdit) && a == &b[1..],
        std::cmp::Ordering::Greater => typos == Typos::OneEdit && &a[1..] == b,
        std::cmp::Ordering::Equal => typos == Typos::OneEdit && !a.is_empty() && a[1..] == b[1..],
    }
}
