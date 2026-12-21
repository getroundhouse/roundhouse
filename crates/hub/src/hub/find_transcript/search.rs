use std::num::NonZeroU32;

use protocol::client::proposals::PageLimit;
use protocol::client::reader::{Body, Document, Hit, Item, Matches, Partial, Passage, Span};
use protocol::find::Needle;

use super::output;
use crate::store::{FindView, ReaderError, Scan, Store};

const PAGE: PageLimit = PageLimit { items: NonZeroU32::new(256).unwrap(), bytes: NonZeroU32::new(2 << 20).unwrap() };

impl Store {
    pub(crate) fn find_transcript(
        &self,
        document: &Document,
        query: &str,
        scan: &Scan,
        budget: usize,
    ) -> Result<Matches, ReaderError> {
        let needle = match Needle::new(query) {
            Ok(needle) => needle,
            Err(error) => return Ok(Matches::Invalid(error)),
        };
        self.scan_transcript(document, scan, |view| {
            let mut search = Search::new(needle, scan, budget)?;
            let mut after = None;
            loop {
                if !scan.active() {
                    return Err(ReaderError::Incomplete);
                }
                let page = view.page(after, PAGE)?;
                search.count(view, &page)?;
                if page.complete {
                    return Ok(Matches::Found { through: page.through, hits: search.hits });
                }
                after = Some(*page.visible.last().ok_or(ReaderError::Incomplete)?);
            }
        })
    }
}

pub(super) struct Search<'a> {
    needle: Needle,
    scan: &'a Scan,
    pub(super) hits: Vec<Hit>,
    room: usize,
}

impl<'a> Search<'a> {
    pub(super) fn new(needle: Needle, scan: &'a Scan, budget: usize) -> Result<Self, ReaderError> {
        // Reserve space for the variant, sequence and array header.
        Ok(Self { needle, scan, hits: Vec::new(), room: budget.checked_sub(32).ok_or(ReaderError::Limit)? })
    }

    fn add(&mut self, hit: Hit) -> Result<(), ReaderError> {
        if hit.count > 0 {
            let size = rrpc::encode(hit).map_err(|_| ReaderError::Limit)?.len();
            self.room = self.room.checked_sub(size).ok_or(ReaderError::Limit)?;
            self.hits.push(hit);
        }
        Ok(())
    }

    pub(super) fn count(&mut self, view: &FindView<'_>, page: &crate::store::Loaded) -> Result<(), ReaderError> {
        for item in &page.items {
            if !self.scan.active() {
                return Err(ReaderError::Incomplete);
            }
            if item.paired.is_some() || page.proposal_calls.contains(&item.order.id) {
                continue;
            }
            let proposal = if let Body::UserPrompt { from, .. } = &item.body
                && let Some(id) = from.responds_to()
            {
                view.title(id)?
            } else {
                None
            };
            let title = proposal.as_ref().map(|(_, title)| title.as_str());
            let transcript::Count { inline, output } = transcript::count(item, title, &self.needle);
            let title = proposal.map(|(revision, _)| revision);
            self.add(Hit { order: item.order, count: inline as u64, title, output: None })?;
            if let Some(partial) = output {
                self.output(view, item, partial)?;
            }
        }
        Ok(())
    }

    fn output(&mut self, view: &FindView<'_>, item: &Item, partial: &Partial) -> Result<(), ReaderError> {
        let order = item.order;
        let source = item.reply.as_ref().map_or(order.id, |reply| reply.source);
        let version = partial.version;
        if !item.command_output() || version != source.seq {
            return Err(ReaderError::Invalid);
        }
        let mut byte = 0;
        while byte < partial.bytes {
            if !self.scan.active() {
                return Err(ReaderError::Incomplete);
            }
            let range = Span { start: byte, end: (byte + output::BYTES).min(partial.bytes) };
            let text = view.output(source, partial.bytes, range)?;
            let (count, used) = output::scan(&self.needle, &text, range.end == partial.bytes);
            if used == 0 {
                return Err(ReaderError::Incomplete);
            }
            let range = Span { start: byte, end: byte + used as u64 };
            let output = Some(Passage { version, range });
            self.add(Hit { order, count, title: None, output })?;
            byte = range.end;
        }
        Ok(())
    }
}
