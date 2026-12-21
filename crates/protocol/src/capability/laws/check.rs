use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use super::links::Links;
use super::needs;
use crate::capability::Capabilities;
use crate::event::{EventBody, SessionEvent};
use crate::model::{ApprovalId, RunId, Seq, SubagentId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Law {
    /// A prompt, or a compaction asked for, is taken or dropped only after it was recorded.
    PromptSettlesOnce,
    /// A request for approval is resolved only after it was made.
    ApprovalResolvesOnce,
    /// A run's turn ends with none of its requests for approval open, a cancelled turn's resolved as cancelled.
    NoRequestOpenAtTurnEnd,
    /// A call ID occurs once in the session.
    UniqueCall,
    /// A result answers one earlier call in the same conversation, at most once.
    ResultFollowsCall,
    /// A child has one launch. A later start can name the launch again or a reported follow-up.
    SubagentLaunch,
    /// A subagent ends only after it started, once at most by each side each time it starts, since one given more work
    /// starts again.
    SubagentEndsOnce,
    /// Nothing is recorded of a run after it exited but its launch's start, which can come after a quick exit.
    NothingAfterExit,
    /// What the agent records needs only capabilities its run claims.
    OnlyWhatsClaimed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Breach {
    pub law: Law,
    pub seq: Seq,
}

/// Each breach of a law in `log`, in the log's order.
pub fn check<'c>(log: &[SessionEvent], claims: impl Fn(RunId) -> &'c Capabilities) -> Vec<Breach> {
    let mut ledger = Ledger::default();
    let mut breaches = Vec::new();
    for event in log {
        let broken = ledger.read(event, &claims);
        breaches.extend(broken.into_iter().map(|law| Breach { law, seq: event.seq }));
    }
    breaches
}

#[derive(Default)]
struct Ledger<'a> {
    prompts: Settled<Seq>,
    requests: Settled<ApprovalId>,
    asked_by: HashMap<ApprovalId, Option<RunId>>,
    subagents: Settled<SubagentId>,
    links: Links<'a>,
    exited: HashSet<RunId>,
}

impl<'a> Ledger<'a> {
    fn read<'c>(&mut self, event: &'a SessionEvent, claims: &impl Fn(RunId) -> &'c Capabilities) -> Vec<Law> {
        let mut broken = Vec::new();
        let body = &event.body;
        let by_agent = event.run.is_some();
        if let Some(run) = event.run {
            if self.exited.contains(&run) && !matches!(body, EventBody::AgentStarted { .. }) {
                broken.push(Law::NothingAfterExit);
            }
            if !claims(run).has_all(needs(body)) {
                broken.push(Law::OnlyWhatsClaimed);
            }
        }
        if let EventBody::UserPrompt { .. } | EventBody::CompactionAsked { .. } = body {
            self.prompts.record(event.seq);
        }
        if let EventBody::PromptTaken { prompt } | EventBody::PromptDropped { prompt } = body
            && !self.prompts.settle(prompt, by_agent)
        {
            broken.push(Law::PromptSettlesOnce);
        }
        if let EventBody::ApprovalRequested { approval_id, .. } = body {
            self.requests.record(approval_id.clone());
            self.asked_by.insert(approval_id.clone(), event.run);
        }
        if let EventBody::ApprovalResolved { approval_id, .. } = body
            && !self.requests.settle(approval_id, by_agent)
        {
            broken.push(Law::ApprovalResolvesOnce);
        }
        if let EventBody::TurnEnded { .. } = body
            && self.requests.open().any(|request| self.asked_by.get(request) == Some(&event.run))
        {
            broken.push(Law::NoRequestOpenAtTurnEnd);
        }
        self.links.read(event, &mut broken);
        if let Some(subagent) = body.subagent_started() {
            self.subagents.record_again(subagent);
        }
        if let EventBody::SubagentEnded { subagent, .. } = body
            && !self.subagents.settle(subagent, by_agent)
        {
            broken.push(Law::SubagentEndsOnce);
        }
        if let (EventBody::AgentExited { .. }, Some(run)) = (body, event.run) {
            self.exited.insert(run);
        }
        broken
    }
}

/// Things of one kind that are each recorded, then settled: by the hub once at most and before the agent, and by the
/// agent once at most.
struct Settled<K> {
    recorded: HashSet<K>,
    by_hub: HashSet<K>,
    by_agent: HashSet<K>,
}

impl<K> Default for Settled<K> {
    fn default() -> Self {
        Settled { recorded: HashSet::new(), by_hub: HashSet::new(), by_agent: HashSet::new() }
    }
}

impl<K: Clone + Eq + Hash> Settled<K> {
    fn record(&mut self, key: K) {
        self.recorded.insert(key);
    }

    /// `key` may have been settled before, and can be settled once more by each.
    fn record_again(&mut self, key: K) {
        self.by_hub.remove(&key);
        self.by_agent.remove(&key);
        self.recorded.insert(key);
    }

    fn open(&self) -> impl Iterator<Item = &K> {
        self.recorded.iter().filter(|key| !self.by_hub.contains(key) && !self.by_agent.contains(key))
    }

    fn settle(&mut self, key: &K, by_agent: bool) -> bool {
        if !self.recorded.contains(key) {
            return false;
        }
        if by_agent {
            return self.by_agent.insert(key.clone());
        }
        !self.by_agent.contains(key) && self.by_hub.insert(key.clone())
    }
}
