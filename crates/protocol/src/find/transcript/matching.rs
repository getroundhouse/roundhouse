use std::collections::BTreeSet;
use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::spelling::Spelling;
use super::{Term, Typos};
use crate::find::{Needle, NeedleError};

/// A preview and the chat use the same spelling rules as the result list.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptMode {
    AsTyped,
    AllowTypos,
    /// Goes at client protocol 8. Earlier clients and hubs search for a single literal phrase.
    #[default]
    #[serde(other)]
    Literal,
}

impl TranscriptMode {
    pub fn parse(self, text: &str) -> Result<TranscriptQuery, NeedleError> {
        match self {
            Self::Literal => Ok(TranscriptQuery::literal(Needle::new(text)?)),
            Self::AsTyped => Ok(TranscriptQuery::new(text)?.without_typos()),
            Self::AllowTypos => TranscriptQuery::new(text),
        }
    }
}

#[derive(Clone, Debug)]
pub struct TranscriptQuery {
    phrase: Needle,
    require_start: bool,
    require_end: bool,
    terms: Vec<Term>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank {
    corrections: usize,
    partial: usize,
    span: usize,
}

pub struct MessageMatch {
    pub rank: Rank,
    /// The shortest stretch holding all terms, in bytes of the original message.
    pub span: Range<usize>,
}

impl TranscriptQuery {
    pub fn new(query: &str) -> Result<Self, NeedleError> {
        let query = query.trim();
        if query.chars().count() > Needle::MOST_CHARS {
            return Err(NeedleError::TooLong);
        }
        let quoted = query.strip_prefix('"').and_then(|s| s.strip_suffix('"')).filter(|s| !s.is_empty());
        if let Some(text) = quoted {
            return Ok(Self::literal(Needle::new(text)?));
        }
        let phrase = Needle::new(query)?;
        let multiple = query.split_whitespace().nth(1).is_some();
        let mut seen = BTreeSet::new();
        let mut terms = Vec::new();
        let mut require_start = false;
        let mut require_end = false;
        for word in query.split_whitespace() {
            let literal = Needle::new(word)?;
            let whole = multiple && word.chars().count() <= 3 && word.chars().all(char::is_alphabetic);
            if terms.is_empty() {
                require_start = whole;
            }
            require_end = whole;
            if seen.insert(literal.folded.clone()) {
                terms.push(Term::new(literal, whole));
            }
        }
        Ok(Self { phrase, require_start, require_end, terms })
    }

    fn literal(phrase: Needle) -> Self {
        let terms = vec![Term::new(phrase.clone(), false)];
        Self { phrase, terms, require_start: false, require_end: false }.without_typos()
    }

    fn phrases<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        self.phrase.ranges(text).filter(|r| {
            (!self.require_start || !text[..r.start].ends_with(char::is_alphanumeric))
                && (!self.require_end || !text[r.end..].starts_with(char::is_alphanumeric))
        })
    }

    pub fn terms(&self) -> &[Term] {
        &self.terms
    }

    pub fn can_correct(&self) -> bool {
        self.terms.iter().any(|term| term.typos != Typos::Literal)
    }

    /// Require the spelling the person typed without changing how the words are grouped.
    #[must_use]
    pub fn without_typos(mut self) -> Self {
        for term in &mut self.terms {
            term.typos = Typos::Literal;
        }
        self
    }

    pub fn in_message(&self, text: &str) -> Option<MessageMatch> {
        if let Some(span) = self.phrases(text).next() {
            return Some(MessageMatch { rank: Rank::default(), span });
        }
        if let [term] = self.terms.as_slice()
            && term.literal.query() == self.phrase.query()
        {
            let span = term.corrections(text).next()?;
            return Some(MessageMatch { rank: Rank { corrections: 1, ..Rank::default() }, span });
        }
        let mut hits = Vec::new();
        let mut rank = Rank::default();
        for (i, term) in self.terms.iter().enumerate() {
            let (spelling, ranges) = term.occurrences(text);
            if ranges.is_empty() {
                return None;
            }
            rank.corrections += usize::from(spelling == Spelling::Corrected);
            rank.partial += usize::from(spelling == Spelling::Partial);
            hits.extend(ranges.into_iter().map(|range| (i, range)));
        }
        let span = closest(hits, self.terms.len());
        rank.span = span.len();
        Some(MessageMatch { rank, span })
    }

    /// One occurrence per term for a preview that has to omit text between them.
    pub fn anchors(&self, text: &str) -> Vec<Range<usize>> {
        let mut anchors: Vec<_> =
            self.terms.iter().filter_map(|term| term.occurrences(text).1.into_iter().next()).collect();
        anchors.sort_unstable_by_key(|r| r.start);
        anchors
    }

    /// A snippet or a rendered Markdown block can contain just some of the matching words.
    pub fn highlights(&self, text: &str) -> Vec<Range<usize>> {
        let mut ranges: Vec<_> = self.phrases(text).collect();
        if !ranges.is_empty() {
            return ranges;
        }
        for term in &self.terms {
            ranges.extend(term.occurrences(text).1);
        }
        ranges.sort_unstable_by_key(|r| r.start);
        ranges.dedup_by(|next, prev| {
            if next.start < prev.end {
                prev.end = prev.end.max(next.end);
                true
            } else {
                false
            }
        });
        ranges
    }
}

/// For each possible end, take the latest start of each term seen so far.
/// The earliest of those starts gives the shortest window ending here.
fn closest(mut hits: Vec<(usize, Range<usize>)>, terms: usize) -> Range<usize> {
    hits.sort_unstable_by_key(|(_, range)| range.end);
    let mut latest = vec![None; terms];
    let mut starts = BTreeSet::new();
    let mut best = 0..usize::MAX;
    for (term, range) in hits {
        if let Some(previous) = latest[term].replace(range.start) {
            starts.remove(&(previous, term));
        }
        starts.insert((range.start, term));
        if starts.len() == terms
            && let Some(&(start, _)) = starts.first()
            && range.end - start < best.len()
        {
            best = start..range.end;
        }
    }
    best
}
