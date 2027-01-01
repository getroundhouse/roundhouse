//! The kit gives each inline object one [`ATOM`]. Find expands it to the link label and maps a match
//! back to the whole chip. Copy uses the chip's own words, which may include a fallback address.

use std::borrow::Cow;
use std::ops::Range;

use ::transcript::markdown::Label;
use gpui_kit::base::text::editor_host::LinkMark;

use super::markdown::ATOM;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Leaf {
    shows: String,
    /// One for each [`ATOM`] in `shows`. One the text itself has says itself.
    atoms: Box<[Atom]>,
    /// By the words in `shows` each is.
    pub(super) links: Box<[(Range<usize>, LinkMark)]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Atom {
    pub(super) words: Box<str>,
    pub(super) label: Option<Label>,
    pub(super) code_follows: bool,
}

impl Atom {
    fn search(&self, trim: bool) -> &str {
        self.label.as_ref().map_or(&self.words, |label| label.text(trim))
    }

    pub(super) fn plain(words: Box<str>) -> Self {
        Self { words, label: None, code_follows: false }
    }
}

impl Leaf {
    /// An [`ATOM`] past the end of `atoms` says itself.
    pub(crate) fn new(shows: String, atoms: impl IntoIterator<Item = Box<str>>) -> Self {
        Self::with_atoms(shows, atoms.into_iter().map(Atom::plain))
    }

    pub(super) fn with_atoms(shows: String, atoms: impl IntoIterator<Item = Atom>) -> Self {
        let mut atoms = atoms.into_iter();
        let atoms = shows.matches(ATOM).map(|atom| atoms.next().unwrap_or_else(|| Atom::plain(atom.into()))).collect();
        Self { shows, atoms, links: Box::default() }
    }

    pub(super) fn with_links(self, links: Vec<(Range<usize>, LinkMark)>) -> Self {
        Self { links: links.into(), ..self }
    }

    /// An [`ATOM`] in it is one its text has, which says itself.
    pub(crate) fn text(shows: String) -> Self {
        Self::new(shows, [])
    }

    pub(crate) fn shows(&self) -> &str {
        &self.shows
    }

    pub(crate) fn says(&self, range: Range<usize>) -> Option<Cow<'_, str>> {
        let shown = self.shows.get(range.clone())?;
        if !shown.contains(ATOM) {
            return Some(Cow::Borrowed(shown));
        }
        let mut atoms = self.atoms[self.shows[..range.start].matches(ATOM).count()..].iter();
        let mut says = String::with_capacity(shown.len());
        for (ix, piece) in shown.split(ATOM).enumerate() {
            if ix > 0 {
                says.push_str(atoms.next().map_or("", |atom| &*atom.words));
            }
            says.push_str(piece);
        }
        Some(Cow::Owned(says))
    }

    pub(crate) fn said(&self) -> Cow<'_, str> {
        if self.atoms.is_empty() {
            return Cow::Borrowed(&self.shows);
        }
        let mut said = String::with_capacity(self.shows.len());
        let mut from = 0;
        for (range, label) in self.labels() {
            said.push_str(&self.shows[from..range.start]);
            said.push_str(label);
            from = range.end;
        }
        said.push_str(&self.shows[from..]);
        Cow::Owned(said)
    }

    /// The kit keeps spaces on both sides of a chip. When the label is empty or ends in whitespace,
    /// the following space can fold away in the link's text. Include it in the bytes Find skips.
    fn labels(&self) -> impl Iterator<Item = (Range<usize>, &str)> {
        let mut trim = true;
        let mut from = 0;
        self.shows.match_indices(ATOM).zip(&self.atoms).map(move |((start, _), atom)| {
            let before = &self.shows[from..start];
            if !before.is_empty() {
                trim = before.ends_with([' ', '\t', '\n']);
            }
            let label = atom.search(trim);
            if !label.is_empty() {
                trim = label.ends_with([' ', '\t', '\n']);
            }
            from = start + ATOM.len_utf8();
            if trim && !atom.code_follows && self.shows[from..].starts_with(' ') {
                from += 1;
            }
            (start..from, label)
        })
    }

    /// What `find` finds in what it says, as the ranges of what it shows that [`Leaf::shown`] has.
    pub(crate) fn found(&self, find: impl FnOnce(&str) -> Vec<Range<usize>>) -> Vec<Range<usize>> {
        find(&self.said()).into_iter().map(|range| self.shown(range)).collect()
    }

    /// A range that starts or ends inside what an [`ATOM`] says takes in all of it.
    pub(crate) fn shown(&self, range: Range<usize>) -> Range<usize> {
        if self.atoms.is_empty() {
            return range;
        }
        self.shown_at(range.start, false)..self.shown_at(range.end, true)
    }

    /// Where `said` falls in what it shows, as the start of a range, or its end if `end`.
    fn shown_at(&self, said: usize, end: bool) -> usize {
        let (mut shown_from, mut said_from) = (0, 0);
        for (range, label) in self.labels() {
            let shown_at = range.start;
            let said_at = said_from + (shown_at - shown_from);
            let said_end = said_at + label.len();
            let inside = if end { said_at < said && said <= said_end } else { said_at <= said && said < said_end };
            if inside {
                return if end { shown_at + ATOM.len_utf8() } else { shown_at };
            }
            if said < said_at || (end && said == said_at) {
                break;
            }
            (shown_from, said_from) = (range.end, said_end);
        }
        shown_from + (said - said_from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf() -> Leaf {
        Leaf::new(format!("Fixed in {ATOM} and {ATOM}{ATOM}."), ["#12".into(), "".into(), "o/r#7".into()])
    }

    #[test]
    fn what_a_leaf_says_has_each_atom_as_what_it_says() {
        let leaf = leaf();
        assert_eq!(leaf.said(), "Fixed in #12 and o/r#7.");
        let second = leaf.shows().find(" and").unwrap();
        assert_eq!(leaf.says(second..leaf.shows().len()).unwrap(), " and o/r#7.", "counting the atoms before it");
        assert_eq!(Leaf::text(format!("a {ATOM} b")).said(), format!("a {ATOM} b"), "one the text has says itself");
    }

    #[test]
    fn what_a_leaf_says_is_where_it_shows_it_and_inside_an_atom_is_all_of_it() {
        let leaf = leaf();
        let shown = |said: &str| {
            let at = leaf.said().find(said).unwrap();
            let range = leaf.shown(at..at + said.len());
            leaf.shows()[range].to_string()
        };
        assert_eq!(shown("Fixed"), "Fixed");
        assert_eq!(shown("#12"), ATOM.to_string());
        assert_eq!(shown("in #1"), format!("in {ATOM}"));
        assert_eq!(shown("2 and"), format!("{ATOM} and"));
        assert_eq!(shown(" and o"), format!(" and {ATOM}{ATOM}"), "and an atom that says nothing on the way");
        assert_eq!(shown("#7."), format!("{ATOM}."));
    }
}
