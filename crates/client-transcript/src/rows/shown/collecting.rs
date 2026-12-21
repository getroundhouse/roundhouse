#[cfg(any(test, feature = "testing"))]
use client_core::session_log::SessionLog;
#[cfg(any(test, feature = "testing"))]
use protocol::client::reader::Delivery;
use protocol::client::reader::{Body, Item};
use protocol::event::ContentBlock;
#[cfg(any(test, feature = "testing"))]
use protocol::find::Needle;
use protocol::model::Proposal;

use crate::find::{self, TextId};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::key_of;
use crate::transcript::Model;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) id: TextId,
    pub(crate) matches: usize,
    /// Outermost first.
    pub(crate) opens: Vec<(ItemKey, Fold)>,
}

impl Model {
    pub(crate) fn proposal_answered_by(&self, item: &Item) -> Option<&Proposal> {
        let Body::UserPrompt { from, .. } = &item.body else { return None };
        self.proposals_by_id.get(from.responds_to()?).map(AsRef::as_ref)
    }
}

/// The palette can also point to a prompt still waiting at the end of the chat.
pub(crate) fn in_message(item: &Item, m: &Model, needle: &dyn find::Pattern) -> Vec<Found> {
    if let Some(ContentBlock::Call { id, .. }) = item.block()
        && m.proposals.contains_key(id)
    {
        return Vec::new();
    }
    let title = m.proposal_answered_by(item).map(|p| p.current.proposed.title.as_str());
    let key = key_of(item);
    let structured = m.folds.is_open(&key, Fold::Structured);
    let mut found = Vec::new();
    ::transcript::visit(item, title, m.matched_output(item), structured, &mut |part, folds, text, markdown| {
        let matches = if markdown { find::markdown::count(needle, text) } else { needle.count(text) };
        if matches == 0 {
            return;
        }
        let mut opens = Vec::new();
        if let Some(member) = m.groups.member(&key) {
            opens.push((member.key().clone(), Fold::Calls));
        }
        opens.extend(folds.iter().map(|fold| (key.clone(), *fold)));
        found.push(Found { id: (key.clone(), part), matches, opens });
    });
    found
}

#[cfg(any(test, feature = "testing"))]
pub(crate) fn of_row(log: &SessionLog, m: &Model, needle: &Needle, ix: usize) -> Vec<Found> {
    log.items_at(ix)
        .iter()
        .filter(|item| item.delivery != Delivery::Waiting)
        .flat_map(|item| in_message(item, m, needle))
        .collect()
}

#[cfg(test)]
pub(super) fn count(log: &SessionLog, needle: &str, ix: usize) -> usize {
    let needle = Needle::new(needle).unwrap();
    of_row(log, &Model::default(), &needle, ix).iter().map(|found| found.matches).sum()
}
