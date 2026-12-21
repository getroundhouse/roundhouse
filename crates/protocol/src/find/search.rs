use std::ops::Range;

/// A character matches one that's the same once both are in lower case, so `É` finds `é`. One whose lower case is more
/// than one character, such as `İ`, matches only all of them, so a match always starts and ends between characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Needle {
    pub(super) query: String,
    pub(super) folded: Vec<char>,
    /// Which byte of an ASCII query is rarest in English, so a scan for it stops least often.
    rarest: usize,
}

/// Commonest first. Any other byte counts as rarer than all of them.
const BY_FREQUENCY: &[u8] = b" etaoinshrdlcumwfgypbvkjxqz";

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NeedleError {
    #[error("there's nothing to look for")]
    #[n(1)]
    Empty,
    #[error("that's longer than can be looked for")]
    #[n(2)]
    TooLong,
}

impl Needle {
    /// Far longer than anything typed in a find bar, and short enough that a hub isn't asked to compare a pasted page
    /// against every event in a chat.
    pub const MOST_CHARS: usize = 1000;

    pub fn new(query: &str) -> Result<Self, NeedleError> {
        if query.is_empty() {
            return Err(NeedleError::Empty);
        }
        if query.chars().count() > Self::MOST_CHARS {
            return Err(NeedleError::TooLong);
        }
        let folded = query.chars().flat_map(char::to_lowercase).collect();
        let rarity = |byte: u8| BY_FREQUENCY.iter().position(|b| *b == byte.to_ascii_lowercase());
        let rarest = query.bytes().enumerate().max_by_key(|(_, byte)| rarity(*byte).unwrap_or(BY_FREQUENCY.len()));
        Ok(Self { query: query.to_string(), folded, rarest: rarest.map_or(0, |(at, _)| at) })
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// The byte ranges where the needle is in `text`. Matches don't overlap, as a find bar steps through them.
    pub fn ranges<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        let ascii = text.is_ascii() && self.query.is_ascii();
        let mut from = 0;
        std::iter::from_fn(move || {
            let found = if ascii { self.next_ascii(text.as_bytes(), from) } else { self.next(text, from) }?;
            from = found.end;
            Some(found)
        })
    }

    pub fn is_in(&self, text: &str) -> bool {
        self.ranges(text).next().is_some()
    }

    pub(super) fn next_ascii(&self, text: &[u8], from: usize) -> Option<Range<usize>> {
        let query = self.query.as_bytes();
        let last = text.len().checked_sub(query.len())?;
        // Each place the rarest byte could sit in a match that starts at or after `from`.
        let byte = *query.get(self.rarest)?;
        let window = text.get(from + self.rarest..=last + self.rarest)?;
        let whole = |at: usize| {
            let range = from + at..from + at + query.len();
            text[range.clone()].eq_ignore_ascii_case(query).then_some(range)
        };
        if byte.is_ascii_alphabetic() {
            memchr::memchr2_iter(byte.to_ascii_lowercase(), byte.to_ascii_uppercase(), window).find_map(whole)
        } else {
            memchr::memchr_iter(byte, window).find_map(whole)
        }
    }

    /// `from` is between characters.
    pub(super) fn next(&self, text: &str, from: usize) -> Option<Range<usize>> {
        text[from..].char_indices().find_map(|(at, _)| {
            let start = from + at;
            self.matches_at(&text[start..]).map(|len| start..start + len)
        })
    }

    pub(super) fn matches_at(&self, text: &str) -> Option<usize> {
        let mut wanted = self.folded.iter();
        for (at, c) in text.char_indices() {
            if !c.to_lowercase().all(|lower| wanted.next() == Some(&lower)) {
                return None;
            }
            if wanted.as_slice().is_empty() {
                return Some(at + c.len_utf8());
            }
        }
        None
    }
}
