use std::ops::Range;

use protocol::find::Needle;
use protocol::find::transcript::TranscriptQuery;

/// Find counts literal matches across the chat. A palette jump already knows its
/// message and marks the parts of the query visible in each rendered block.
pub(crate) trait Pattern {
    fn highlights(&self, text: &str) -> Vec<Range<usize>>;
    fn count(&self, text: &str) -> usize;
    fn may_be_in_markdown(&self, source: &str) -> bool;
}

impl Pattern for Needle {
    fn highlights(&self, text: &str) -> Vec<Range<usize>> {
        self.ranges(text).collect()
    }

    fn count(&self, text: &str) -> usize {
        self.ranges(text).count()
    }

    fn may_be_in_markdown(&self, source: &str) -> bool {
        self.may_be_in_markdown(source)
    }
}

impl Pattern for TranscriptQuery {
    fn highlights(&self, text: &str) -> Vec<Range<usize>> {
        self.highlights(text)
    }

    fn count(&self, text: &str) -> usize {
        self.highlights(text).len()
    }

    fn may_be_in_markdown(&self, _: &str) -> bool {
        true
    }
}
