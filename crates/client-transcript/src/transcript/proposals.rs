use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::Context;
use protocol::client::reader::{Body, Item};
use protocol::event::ContentBlock;
use protocol::model::{Proposal, ProposalId, RevisionSummary, ToolUseId};

use super::Transcript;
use super::model::{Did, ProposalCall};

impl Transcript {
    /// Measures again each row that draws one that changed: the call that made it, and the prompt that told the agent
    /// of its answer. A copy that's shared already is the one held.
    pub fn set_proposals(&mut self, proposals: &[Arc<Proposal>], cx: &mut Context<Self>) {
        let changed: Vec<ProposalId> = {
            let m = self.model.borrow();
            let held = |proposal: &Arc<Proposal>| {
                m.proposals_by_id.get(&proposal.id).is_some_and(|held| Arc::ptr_eq(held, proposal))
            };
            proposals.iter().filter(|proposal| !held(proposal)).map(|proposal| proposal.id.clone()).collect()
        };
        if changed.is_empty() {
            return;
        }
        let by_call: HashMap<ToolUseId, ProposalCall> = proposals.iter().flat_map(calls_on).collect();
        let by_id: HashMap<ProposalId, Arc<Proposal>> =
            proposals.iter().map(|proposal| (proposal.id.clone(), Arc::clone(proposal))).collect();
        let draws = |item: &Item| {
            if let Body::UserPrompt { from, .. } = &item.body {
                return from.responds_to().is_some_and(|answers| changed.contains(answers));
            }
            item.block().is_some_and(|block| makes(block, &by_call, &changed))
        };
        // Found among what's loaded, since a proposal is made rarely, and a row is measured only once it's loaded.
        let rows: Vec<_> = self.log.items().iter().filter(|item| draws(item)).map(|item| item.order.id.seq).collect();
        {
            let mut m = self.model.borrow_mut();
            m.proposals = by_call;
            m.proposals_by_id = by_id;
            m.regroup(&self.log, 0, &self.list);
        }
        self.find_changed();
        for seq in rows {
            self.remeasure(seq, cx);
        }
        cx.notify();
    }
}

fn calls_on(proposal: &Arc<Proposal>) -> Vec<(ToolUseId, ProposalCall)> {
    let did = |did| ProposalCall { proposal: Arc::clone(proposal), did };
    let wrote = |revision: &RevisionSummary| Some((revision.call.clone()?, did(Did::Wrote(revision.number))));
    let wrote: Vec<_> = proposal.revisions.iter().filter_map(wrote).collect();
    let withdrew =
        proposal.withdrawn.as_ref().and_then(|withdrawal| Some((withdrawal.call.clone()?, did(Did::Withdrew))));
    wrote.into_iter().chain(withdrew).collect()
}

fn makes(block: &ContentBlock, by_call: &HashMap<ToolUseId, ProposalCall>, changed: &[ProposalId]) -> bool {
    match block {
        ContentBlock::Call { id, .. } => by_call.get(id).is_some_and(|call| changed.contains(&call.proposal.id)),
        ContentBlock::Text { .. }
        | ContentBlock::Thinking { .. }
        | ContentBlock::CallResult { .. }
        | ContentBlock::Image { .. }
        | ContentBlock::Unknown => false,
    }
}
